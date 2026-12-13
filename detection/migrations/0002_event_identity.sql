-- A frame may contain several candidates with the same final state.
-- The event ID alone identifies a retransmission.
ALTER TABLE scan_events DROP CONSTRAINT scan_events_camera_id_frame_index_state_key;
