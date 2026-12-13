ALTER TABLE vision.diagnostic_files
    ADD COLUMN event_id BIGINT UNIQUE REFERENCES vision.scan_events(id);
