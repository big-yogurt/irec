#!/usr/bin/env bash
# Инициализация БД detection-service: миграции и начальный ключ администратора.
#
# Использование:
#   ./scripts/init-db.sh [DATABASE_URL]
#
# По умолчанию подключается к postgres://postgres:postgres@localhost:5432/vision.
# Генерирует API-ключ роли admin и печатает его один раз.

set -euo pipefail
export PGOPTIONS="${PGOPTIONS:-} -c search_path=vision,public"

DATABASE_URL="${1:-postgres://postgres:postgres@localhost:5432/vision}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DETECTION_DIR="$(dirname "$SCRIPT_DIR")"

# Hold one database lock across the entire migration transaction. A database
# initialized by the previous installer or PostgreSQL's entrypoint can be adopted.
{
    cat <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(1894421335);
CREATE TABLE IF NOT EXISTS public.detection_schema_migrations (version TEXT PRIMARY KEY);
INSERT INTO public.detection_schema_migrations (version)
SELECT '0001_init.sql' WHERE to_regclass('scan_events') IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0002_event_identity.sql' WHERE to_regclass('scan_events') IS NOT NULL
AND NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conrelid = to_regclass('scan_events')
    AND conname = 'scan_events_camera_id_frame_index_state_key'
)
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0003_key_scope.sql' WHERE EXISTS (
    SELECT 1 FROM pg_attribute WHERE attrelid = to_regclass('api_keys')
    AND attname = 'all_cameras' AND NOT attisdropped
)
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0004_detection_thresholds.sql' WHERE to_regclass('detection_thresholds') IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0005_vision_schema.sql' WHERE to_regclass('vision.scan_events') IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0006_event_cursor.sql' WHERE to_regclass('vision.idx_scan_events_cursor') IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0007_backup_jobs.sql' WHERE to_regclass('vision.backup_jobs') IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0008_diagnostics.sql' WHERE EXISTS (
    SELECT 1 FROM pg_attribute WHERE attrelid=to_regclass('vision.diagnostic_files')
    AND attname='event_id' AND NOT attisdropped
)
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version)
SELECT '0009_camera_thresholds.sql' WHERE to_regclass('vision.camera_thresholds') IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0010_event_revision.sql' WHERE to_regclass('vision.event_clock') IS NOT NULL ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0011_camera_sources.sql' WHERE to_regclass('vision.camera_sources') IS NOT NULL ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0012_usb_camera.sql' WHERE EXISTS (
    SELECT 1 FROM pg_constraint WHERE conrelid = to_regclass('vision.cameras')
    AND conname = 'cameras_kind_check' AND pg_get_constraintdef(oid) LIKE '%usb%'
) ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0013_demo_camera.sql' WHERE EXISTS (
    SELECT 1 FROM pg_constraint WHERE conrelid = to_regclass('vision.cameras')
    AND conname = 'cameras_kind_check' AND pg_get_constraintdef(oid) LIKE '%demo%'
) ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0014_camera_source_revision.sql' WHERE EXISTS (
    SELECT 1 FROM pg_attribute WHERE attrelid = to_regclass('vision.camera_sources')
    AND attname = 'revision' AND NOT attisdropped
) ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0015_training_jobs.sql' WHERE to_regclass('vision.training_jobs') IS NOT NULL ON CONFLICT DO NOTHING;
INSERT INTO public.detection_schema_migrations (version) SELECT '0016_code_bytes.sql' WHERE EXISTS (
    SELECT 1 FROM pg_attribute WHERE attrelid = to_regclass('vision.scan_events')
    AND attname = 'code_bytes' AND NOT attisdropped
) ON CONFLICT DO NOTHING;
SQL
    for migration in "$DETECTION_DIR"/migrations/*.sql; do
        version=$(basename "$migration")
        printf "SELECT NOT EXISTS (SELECT 1 FROM public.detection_schema_migrations WHERE version = '%s') AS pending \\gset\n" "$version"
        printf '\\if :pending\n'
        cat "$migration"
        printf "\nINSERT INTO public.detection_schema_migrations VALUES ('%s');\n" "$version"
        printf '\\endif\n'
    done
    printf 'COMMIT;\n'
} | psql "$DATABASE_URL" -X -v ON_ERROR_STOP=1 -q

if [[ "${2:-}" == "--migrate-only" ]]; then
    exit 0
fi

RAW_KEY=$(openssl rand -hex 32)
PREFIX="${RAW_KEY:0:8}"
HASH=$(printf '%s' "$RAW_KEY" | sha256sum | awk '{print $1}')
CREATED=$(psql "$DATABASE_URL" -X -v ON_ERROR_STOP=1 -Atq <<SQL
BEGIN;
SELECT pg_advisory_xact_lock(1894421335);
INSERT INTO api_keys (key_prefix, key_hash, role, owner_label)
SELECT '${PREFIX}', '${HASH}', 'admin', 'bootstrap'
WHERE NOT EXISTS (SELECT 1 FROM api_keys WHERE role = 'admin' AND revoked_at IS NULL
                  AND (expires_at IS NULL OR expires_at > now()))
RETURNING key_prefix;
COMMIT;
SQL
)
if [[ "$CREATED" == *"$PREFIX" ]]; then
    printf 'Ключ администратора (показывается один раз): %s\n' "$RAW_KEY"
else
    printf 'Активный ключ администратора уже существует.\n'
fi
