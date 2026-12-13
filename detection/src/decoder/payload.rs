use rxing::{BarcodeFormat, DecodeHints, RXingResultMetadataType, RXingResultMetadataValue};

use crate::repository::CodeEncoding;

// Прочитать все валидные DataMatrix в кадре
pub(super) fn decode_multi(
    luma: Vec<u8>,
    width: u32,
    height: u32,
    hints: &mut DecodeHints,
) -> Vec<String> {
    match rxing::helpers::detect_multiple_in_luma_with_hints(luma, width, height, hints) {
        Ok(results) => results
            .into_iter()
            .map(|r| r.getText().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
        Err(_) => Vec::new(),
    }
}

// Прочитать ровно один DataMatrix из обрезанной области
pub(super) fn decode_single(
    luma: Vec<u8>,
    width: u32,
    height: u32,
    hints: &mut DecodeHints,
) -> Result<(String, CodeEncoding), String> {
    let result = rxing::helpers::detect_in_luma_with_hints(
        luma,
        width,
        height,
        Some(BarcodeFormat::DATA_MATRIX),
        hints,
    )
    .map_err(|error| error.to_string())?;
    let text = result.getText();
    if let Some(RXingResultMetadataValue::ByteSegments(segments)) = result
        .getRXingResultMetadata()
        .get(&RXingResultMetadataType::BYTE_SEGMENTS)
    {
        // RXing represents Base256 bytes as Latin-1 characters in its text result.
        // Match them against the byte-segment metadata before interpreting the payload.
        let latin1: Option<Vec<u8>> = text
            .chars()
            .map(|ch| u8::try_from(u32::from(ch)).ok())
            .collect();
        if let Some(bytes) = latin1
            && segments.iter().all(|segment| {
                !segment.is_empty() && bytes.windows(segment.len()).any(|window| window == segment)
            })
        {
            return Ok(match String::from_utf8(bytes) {
                Ok(text) => (text, CodeEncoding::Utf8),
                Err(error) => {
                    let hex = error
                        .into_bytes()
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect();
                    (hex, CodeEncoding::Hex)
                }
            });
        }
    }
    Ok((text.to_owned(), CodeEncoding::Utf8))
}
