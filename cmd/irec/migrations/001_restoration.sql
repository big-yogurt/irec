BEGIN;
CREATE SCHEMA IF NOT EXISTS restoration;
REVOKE ALL ON SCHEMA restoration FROM PUBLIC;
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='restoration_writer') THEN
        CREATE ROLE restoration_writer NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='restoration_engineer') THEN
        CREATE ROLE restoration_engineer NOLOGIN;
    END IF;
END $$;
CREATE TABLE IF NOT EXISTS restoration.model_versions (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    backend text NOT NULL,
    model_name text NOT NULL,
    version text NOT NULL,
    UNIQUE(backend,model_name,version)
);
CREATE TABLE IF NOT EXISTS restoration.recovery_calls (
    id uuid PRIMARY KEY,
    request_id text NOT NULL,
    event_id bigint NOT NULL,
    model_id bigint NOT NULL REFERENCES restoration.model_versions(id),
    started_at timestamptz NOT NULL,
    duration_ms double precision NOT NULL CHECK(duration_ms >= 0),
    outcome text NOT NULL
);
CREATE INDEX IF NOT EXISTS recovery_request_idx ON restoration.recovery_calls(request_id);
CREATE TABLE IF NOT EXISTS restoration.stage_runs (
    call_id uuid REFERENCES restoration.recovery_calls(id),
    stage text NOT NULL,
    duration_ms double precision NOT NULL CHECK(duration_ms >= 0),
    succeeded boolean NOT NULL,
    PRIMARY KEY(call_id,stage)
);
CREATE TABLE IF NOT EXISTS restoration.artifacts (
    call_id uuid REFERENCES restoration.recovery_calls(id),
    path text NOT NULL,
    sha256 text NOT NULL CHECK(length(sha256)=64),
    PRIMARY KEY(call_id,path)
);
GRANT USAGE ON SCHEMA restoration TO restoration_writer, restoration_engineer;
GRANT SELECT ON ALL TABLES IN SCHEMA restoration TO restoration_engineer;
GRANT INSERT ON ALL TABLES IN SCHEMA restoration TO restoration_writer;
GRANT SELECT ON restoration.model_versions TO restoration_writer;
COMMIT;
