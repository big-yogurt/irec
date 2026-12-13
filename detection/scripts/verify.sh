#!/usr/bin/env bash
# Full local verification. Never connects to a developer's existing database.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
work=$(mktemp -d)
container=
cleanup() {
    if [[ -n "$container" ]]; then docker rm -f "$container" >/dev/null || true; fi
    rm -rf -- "$work"
}
trap cleanup EXIT
export TEST_MODEL_DIR="${TEST_MODEL_DIR:-$PWD/runs/demo-ecc200}"
for model_file in best.onnx control.png; do
    test -s "$TEST_MODEL_DIR/$model_file" || { echo "missing $TEST_MODEL_DIR/$model_file" >&2; exit 1; }
done
password=$(openssl rand -hex 24)
container=$(docker run --rm -d -e POSTGRES_PASSWORD="$password" -p 127.0.0.1::5432 postgres:17-alpine)
address=$(docker port "$container" 5432 | awk 'NR==1 {
  gsub("0.0.0.0", "127.0.0.1");
  gsub("\\[::\\]", "127.0.0.1");
  print
}')
export TEST_DATABASE_URL="postgres://postgres:$password@$address/postgres"
for ((i=0;i<60;i++)); do
    if pg_isready -q -d "$TEST_DATABASE_URL"; then break; fi
    sleep 0.5
done
# Upgrade an installation with a non-empty event table, then verify idempotence.
sql() { psql -Xq -v ON_ERROR_STOP=1 "$TEST_DATABASE_URL" "$@"; }
for migration in migrations/000*.sql; do sql -f "$migration"; done
sql <<'SQL'
INSERT INTO vision.cameras(external_id,kind) VALUES ('migration-check','rtsp');
INSERT INTO vision.scan_events(id,camera_id,frame_index,captured_at,state)
SELECT -1901,id,1,now(),'unreadable' FROM vision.cameras WHERE external_id='migration-check';
SQL
for pass in 1 2; do ./scripts/init-db.sh "$TEST_DATABASE_URL" --migrate-only; done
[[ $(sql -Atc 'SELECT revision FROM vision.scan_events WHERE id=-1901') == 1 ]]
sql -f ../cmd/irec/migrations/001_restoration.sql
./scripts/test-backup.sh
mkdir "$work/data"
archive=$(./scripts/backup-db.sh "$TEST_DATABASE_URL" "$work" config.example.json "$work/data")
tar -C "$work" -xzf "$archive" ./vision.dump
sql -c 'CREATE DATABASE restored'
restored="postgres://postgres:$password@$address/restored"
pg_restore --exit-on-error --dbname="$restored" "$work/vision.dump"
./scripts/init-db.sh "$restored" --migrate-only
[[ $(psql -XAtq "$restored" -c "UPDATE vision.scan_events SET state='error' WHERE id=-1901 RETURNING revision") == 2 ]]
cmp proto/restore.proto ../cmd/irec/src/irec.proto
cargo fmt --all --check
cargo test --release --locked -- --include-ignored
cargo clippy --release --locked --all-targets -- -D warnings
cmake -S client -B "$work/qt"
cmake --build "$work/qt" --parallel 4
ctest --test-dir "$work/qt" --output-on-failure
uv venv --python 3.12 "$work/venv"
python="$work/venv/bin/python"
uv pip install --python "$python" -r ../cmd/irec/requirements.txt
uv pip check --python "$python"
"$python" scripts/test_evaluate_photos.py
mkdir "$work/recovery"
cp -r ../cmd/irec/{src,tests,tools} "$work/recovery/"
cd "$work/recovery"
"$python" -m grpc_tools.protoc -I. --python_out=. --grpc_python_out=. src/irec.proto
TEST_RESTORATION_URL="$TEST_DATABASE_URL" "$python" -m unittest discover -s tests -v
