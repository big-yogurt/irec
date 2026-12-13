ALTER TABLE vision.cameras
    DROP CONSTRAINT cameras_kind_check,
    ADD CONSTRAINT cameras_kind_check CHECK (kind IN ('rtsp', 'gige', 'usb', 'demo'));
