#!/usr/bin/env bash
# Run only against the isolated PostgreSQL fixture from the integration suite.
set -euo pipefail
: "${TEST_DATABASE_URL:?isolated database required}"
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/data/diagnostics" "$work/unpacked" "$work/bin"
printf '%s\n' '{"restore_service":{"enabled":true,"endpoint":"https://private.invalid","tls":{"ca_file":"ca.crt"}},"cameras":[{"type":"rtsp","url":"rtsp://user:secret@camera"}]}' > "$work/config.json"
printf '%s\n' '{"id":-13,"image_path":"diagnostics/-13.png"}' > "$work/complete"
cp "$work/complete" "$work/data/journal.jsonl"
printf '{"id":' >> "$work/data/journal.jsonl"
printf 'fixture' > "$work/data/diagnostics/-13.png"
export REAL_DUMP=$(command -v pg_dump)
export JOURNAL="$work/data/journal.jsonl"
cat > "$work/bin/pg_dump" <<'DUMP'
#!/usr/bin/env bash
set -eu
# Simulate a flush replacing the active inode after the dump took its snapshot.
"$REAL_DUMP" "$@"
touch "$JOURNAL.tmp"
mv "$JOURNAL.tmp" "$JOURNAL"
DUMP
chmod +x "$work/bin/pg_dump"
archive=$(PATH="$work/bin:$PATH" "$root/scripts/backup-db.sh" "$TEST_DATABASE_URL" "$work/backups" "$work/config.json" "$work/data")
tar -xzf "$archive" -C "$work/unpacked"
cd "$work/unpacked"
pg_restore --list vision.dump >/dev/null
cmp journal.jsonl "$work/complete"
cmp diagnostics/-13.png "$work/data/diagnostics/-13.png"
python3 - <<'PY'
import json
from pathlib import Path
text = Path("config.json").read_text()
assert "secret" not in text and "private.invalid" not in text
config = json.loads(text)
assert config["restore_service"]["endpoint"].startswith("https://")
assert config["restore_service"]["tls"]["ca_file"] == "ca.crt"
PY
