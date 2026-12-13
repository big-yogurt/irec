#!/usr/bin/env bash
# Create a protected archive for the database, a redacted config and selected files.
set -euo pipefail
umask 077

database_url="${1:-${DATABASE_URL:?provide DATABASE_URL or pass a database URL}}"
backup_dir="${2:?provide an output directory}"
config="${3:?provide the configuration JSON}"
data_dir="${4:?provide the data directory}"
mkdir -p "$backup_dir"
staging=$(mktemp -d "$backup_dir/.vision-backup.XXXXXXXX")
trap 'rm -rf -- "$staging"' EXIT

# Pin the journal inode before pg_dump. A flush replaces it only after commit.
# Replay is idempotent when both the dump and journal contain the same entry.
mkdir -p "$staging/diagnostics"
python3 - "$data_dir" "$staging" <<'PYTHON'
import json
import os
from pathlib import Path
import re
import shutil
import sys

data, staging = map(Path, sys.argv[1:])
try:
    journal = (data / "journal.jsonl").open("rb")
except FileNotFoundError:
    sys.exit(0)
with journal, (staging / "journal.jsonl").open("wb") as target:
    remaining = os.fstat(journal.fileno()).st_size
    while remaining:
        line = journal.readline(remaining)
        if not line.endswith(b"\n"):
            break
        remaining -= len(line)
        target.write(line)
        path = json.loads(line).get("image_path")
        if path and re.fullmatch(r"diagnostics/-?[0-9]+[.]png", path):
            source = data / path
            if source.is_file() and not source.is_symlink():
                shutil.copyfile(source, staging / path)
PYTHON

pg_dump --schema=vision --format=custom --file="$staging/vision.dump" "$database_url"
python3 - "$config" "$staging/config.json" <<'PY'
import json
from pathlib import Path
import sys

source, target = map(Path, sys.argv[1:])
config = json.loads(source.read_text())
for camera in config.get("cameras", []):
    if camera.get("type") == "rtsp":
        camera["url"] = "rtsp://camera.local:554/"
if "database" in config:
    config["database"]["url"] = "postgres://postgres@localhost:5432/vision"
if "restore_service" in config:
    recovery = config["restore_service"]
    scheme = "https" if recovery.get("tls") is not None else "http"
    recovery["endpoint"] = f"{scheme}://127.0.0.1:50051"
target.write_text(json.dumps(config, ensure_ascii=False, indent=2) + "\n")
PY

# Save only DB-referenced diagnostics with service-generated filenames.
psql "$database_url" -XAt -v ON_ERROR_STOP=1 -c     "SELECT DISTINCT image_path FROM vision.scan_events WHERE image_path ~ '^diagnostics/-?[0-9]+[.]png$'" |
while IFS= read -r item; do
    if [[ -f "$data_dir/$item" && ! -L "$data_dir/$item" ]]; then
        cp -- "$data_dir/$item" "$staging/$item"
    fi
done

if [[ -n "${VISION_BACKUP_JOB_ID:-}" ]]; then
    [[ "$VISION_BACKUP_JOB_ID" =~ ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ ]] || exit 2
    name="vision_${VISION_BACKUP_JOB_ID}.tar.gz"
else
    name="vision_$(date -u +%Y%m%dT%H%M%SZ)_${staging##*.}.tar.gz"
fi
mkdir "$staging/archive"
tar -C "$staging" --exclude=./archive -czf "$staging/archive/output.tar.gz" .
python3 - "$staging/archive/output.tar.gz" "$backup_dir/$name" <<'PYTHON'
import os
from pathlib import Path
import sys

source, destination = map(Path, sys.argv[1:])
with source.open("rb") as archive:
    os.fsync(archive.fileno())
# A completed name is published without replacing an earlier result.
os.link(source, destination)
directory = os.open(destination.parent, os.O_RDONLY)
try:
    os.fsync(directory)
finally:
    os.close(directory)
PYTHON
printf '%s\n' "$backup_dir/$name"
