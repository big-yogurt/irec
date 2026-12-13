-- A transactional counter serializes revision allocation through commit.
-- A sequence alone would allow an earlier number to become visible later.
CREATE TABLE vision.event_clock (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    revision bigint NOT NULL CHECK (revision >= 0)
);
ALTER TABLE vision.scan_events ADD COLUMN revision bigint;
WITH ranked AS (
    SELECT id, row_number() OVER (ORDER BY created_at, id) AS revision
    FROM vision.scan_events
)
UPDATE vision.scan_events e SET revision = r.revision FROM ranked r WHERE e.id = r.id;
INSERT INTO vision.event_clock (revision) SELECT count(*) FROM vision.scan_events;
ALTER TABLE vision.scan_events ALTER COLUMN revision SET NOT NULL;
CREATE UNIQUE INDEX scan_events_revision ON vision.scan_events (revision);

CREATE FUNCTION vision.advance_event_clock() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE vision.event_clock SET revision = revision + 1 RETURNING revision INTO STRICT NEW.revision;
    RETURN NEW;
END;
$$;
CREATE TRIGGER advance_event_clock BEFORE INSERT OR UPDATE ON vision.scan_events
FOR EACH ROW EXECUTE FUNCTION vision.advance_event_clock();
