#!/usr/bin/env bash
# PostgreSQL entrypoint hook for a new, dedicated restoration database.
set -euo pipefail
: "${RESTORATION_WRITER_PASSWORD:?missing writer password}"
psql --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" -Xq -v ON_ERROR_STOP=1 <<'SQL'
\getenv writer_password RESTORATION_WRITER_PASSWORD
CREATE ROLE irec_service LOGIN PASSWORD :'writer_password' IN ROLE restoration_writer;
SQL
