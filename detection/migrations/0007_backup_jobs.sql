CREATE TABLE vision.backup_jobs (
    id UUID PRIMARY KEY,
    owner_key_id BIGINT NOT NULL REFERENCES vision.api_keys(id),
    state TEXT NOT NULL CHECK (state IN ('running', 'succeeded', 'failed', 'interrupted')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    artifact TEXT
);
