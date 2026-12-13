-- Задания обучения живут отдельно от заявок инженера.
-- Заявка по-прежнему не запускает обучение сама.
CREATE TABLE IF NOT EXISTS vision.training_datasets (
    id text PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9-]{0,63}$'),
    owner_key_id bigint NOT NULL,
    target text NOT NULL CHECK (target IN ('detector', 'recovery')),
    label text NOT NULL CHECK (length(label) BETWEEN 1 AND 160),
    root_rel text NOT NULL CHECK (length(root_rel) BETWEEN 1 AND 240),
    example_count integer NOT NULL CHECK (example_count >= 0),
    rejected jsonb NOT NULL DEFAULT '[]'::jsonb,
    content_sha256 text NOT NULL CHECK (content_sha256 ~ '^[0-9a-f]{64}$'),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS vision.training_jobs (
    id bigserial PRIMARY KEY,
    owner_key_id bigint NOT NULL,
    retrain_request_id bigint REFERENCES vision.retrain_requests (id),
    target text NOT NULL CHECK (target IN ('detector', 'recovery')),
    mode text NOT NULL CHECK (mode IN ('scratch', 'finetune')),
    state text NOT NULL CHECK (state IN (
        'queued', 'training', 'validating', 'exporting', 'inference', 'ready',
        'failed', 'cancelled', 'interrupted'
    )),
    dataset_id text NOT NULL REFERENCES vision.training_datasets (id),
    params jsonb NOT NULL,
    epoch integer CHECK (epoch IS NULL OR epoch >= 0),
    epochs integer NOT NULL CHECK (epochs BETWEEN 1 AND 200),
    metrics jsonb NOT NULL DEFAULT '{}'::jsonb,
    log_text text NOT NULL DEFAULT '',
    artifact_rel text,
    onnx_sha256 text,
    error_message text,
    cancel_requested boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    started_at timestamptz,
    finished_at timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS training_jobs_open_idx
    ON vision.training_jobs (state, id)
    WHERE state IN ('queued', 'training', 'validating', 'exporting', 'inference');
