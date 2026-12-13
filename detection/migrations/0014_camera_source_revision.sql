-- Ревизия источника: смена адреса и темпа без нового идентификатора камеры.
ALTER TABLE vision.camera_sources
    ADD COLUMN IF NOT EXISTS revision integer NOT NULL DEFAULT 1 CHECK (revision > 0);
ALTER TABLE vision.camera_sources
    ADD COLUMN IF NOT EXISTS process_fps double precision
        CHECK (process_fps IS NULL OR (process_fps >= 0.2 AND process_fps <= 60));
ALTER TABLE vision.camera_sources
    ADD COLUMN IF NOT EXISTS stream_fps double precision
        CHECK (stream_fps IS NULL OR (stream_fps >= 0.2 AND stream_fps <= 120));
