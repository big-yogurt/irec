-- Only addresses without authorization data. Credentialed profiles stay in local config.
CREATE TABLE vision.camera_sources (
    camera_id bigint PRIMARY KEY REFERENCES vision.cameras(id),
    address text NOT NULL CHECK (length(address) BETWEEN 1 AND 2048)
);
