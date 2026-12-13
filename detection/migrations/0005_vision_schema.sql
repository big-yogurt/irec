-- Move the existing tables with their IDs, sequences, indexes and constraints.
CREATE SCHEMA IF NOT EXISTS vision;
ALTER TABLE public.cameras SET SCHEMA vision;
ALTER TABLE public.scan_events SET SCHEMA vision;
ALTER TABLE public.decode_attempts SET SCHEMA vision;
ALTER TABLE public.camera_health SET SCHEMA vision;
ALTER TABLE public.settings_audit SET SCHEMA vision;
ALTER TABLE public.api_keys SET SCHEMA vision;
ALTER TABLE public.camera_keys SET SCHEMA vision;
ALTER TABLE public.model_versions SET SCHEMA vision;
ALTER TABLE public.diagnostic_files SET SCHEMA vision;
ALTER TABLE public.retrain_requests SET SCHEMA vision;
ALTER TABLE public.detection_thresholds SET SCHEMA vision;
