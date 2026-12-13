-- Preserve access for previously issued unscoped keys. Existing camera links
-- remain restrictions. New restricted keys explicitly set all_cameras=false.
ALTER TABLE api_keys ADD COLUMN all_cameras BOOLEAN NOT NULL DEFAULT TRUE;
UPDATE api_keys SET all_cameras = FALSE
WHERE EXISTS (SELECT 1 FROM camera_keys WHERE key_id = api_keys.id);
