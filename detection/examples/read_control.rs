//! Same byte comparison and RXing settings for all recovery protocol stages.
use rdm_vision::config::RecognitionConfig;
use rdm_vision::data::{Frame, PixelFormat};
use rdm_vision::decoder::Reader;
use rdm_vision::geometry::Cropper;
use rdm_vision::repository::CodeEncoding;
use std::io::{BufRead, stdin};

fn main() -> anyhow::Result<()> {
    let reader = Reader::new(&RecognitionConfig::default(), 500);
    let cropper = Cropper::new();
    for line in stdin().lock().lines() {
        let gray = image::open(line?)?.into_luma8();
        let frame = Frame {
            width: gray.width(),
            height: gray.height(),
            format: PixelFormat::Gray8,
            camera_id: "protocol".into(),
            captured_at: std::time::UNIX_EPOCH,
            data: gray.into_raw(),
        };
        let result = reader.read_roi(&cropper.quiet_zone(&frame));
        anyhow::ensure!(!result.attempts.is_empty(), "No decoding attempts");
        let bytes: Option<String> = match (result.text, result.encoding) {
            (None, None) => None,
            (Some(value), Some(CodeEncoding::Hex)) => Some(value),
            (Some(value), Some(CodeEncoding::Utf8)) => {
                Some(value.bytes().map(|b| format!("{b:02x}")).collect())
            }
            _ => anyhow::bail!("Unsupported payload encoding"),
        };
        println!("{}", serde_json::to_string(&bytes)?);
    }
    Ok(())
}
