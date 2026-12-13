CREATE TABLE vision.camera_thresholds (
    camera_id BIGINT PRIMARY KEY REFERENCES vision.cameras(id),
    confidence REAL NOT NULL CHECK (confidence BETWEEN 0 AND 1),
    sharpness REAL NOT NULL CHECK (sharpness >= 0 AND sharpness < 'Infinity'::real),
    version INTEGER NOT NULL CHECK (version >= 1)
);
