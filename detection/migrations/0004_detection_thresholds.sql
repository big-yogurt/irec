CREATE TABLE detection_thresholds (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    confidence REAL NOT NULL CHECK (confidence BETWEEN 0 AND 1),
    sharpness REAL NOT NULL CHECK (sharpness >= 0 AND sharpness < 'Infinity'::real),
    version INTEGER NOT NULL CHECK (version >= 1)
);
