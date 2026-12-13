-- Точные байты полезной нагрузки. Текст журнала не хранит NUL.
ALTER TABLE vision.scan_events
    ADD COLUMN IF NOT EXISTS code_bytes bytea;

UPDATE vision.scan_events
SET code_bytes = decode(code, 'hex')
WHERE code_encoding = 'hex'
  AND code ~ '^[0-9a-fA-F]+$'
  AND length(code) % 2 = 0
  AND code_bytes IS NULL;
