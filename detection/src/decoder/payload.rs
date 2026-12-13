use rxing::{
    BarcodeFormat, DecodeHints, RXingResult, RXingResultMetadataType, RXingResultMetadataValue,
};

use crate::repository::CodeEncoding;

/// Текст для журнала и точные байты. NUL не попадает в текстовую колонку.
pub(super) fn present(bytes: &[u8]) -> (String, CodeEncoding) {
    if !bytes.contains(&0)
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        (text.to_owned(), CodeEncoding::Utf8)
    } else {
        (hex_of(bytes), CodeEncoding::Hex)
    }
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn latin1(text: &str) -> Option<Vec<u8>> {
    text.chars()
        .map(|ch| u8::try_from(u32::from(ch)).ok())
        .collect()
}

/// Сырые байты символа. Сегменты Base256 важнее текстового представления RXing.
fn raw_bytes(result: &RXingResult) -> Vec<u8> {
    let text = result.getText();
    let segments = result
        .getRXingResultMetadata()
        .get(&RXingResultMetadataType::BYTE_SEGMENTS)
        .and_then(|value| match value {
            RXingResultMetadataValue::ByteSegments(segments) => Some(segments),
            _ => None,
        });
    if let Some(segments) = segments {
        let useful: Vec<&Vec<u8>> = segments
            .iter()
            .filter(|segment| !segment.is_empty())
            .collect();
        if !useful.is_empty()
            && let Some(bytes) = latin1(text)
            && useful.iter().all(|segment| {
                bytes
                    .windows(segment.len())
                    .any(|window| window == **segment)
            })
        {
            return bytes;
        }
        if !useful.is_empty() {
            return useful.into_iter().flatten().copied().collect();
        }
    }
    latin1(text).unwrap_or_else(|| text.as_bytes().to_vec())
}

pub(super) fn decode_multi(
    luma: Vec<u8>,
    width: u32,
    height: u32,
    hints: &mut DecodeHints,
) -> Vec<String> {
    match rxing::helpers::detect_multiple_in_luma_with_hints(luma, width, height, hints) {
        Ok(results) => results
            .into_iter()
            .map(|result| present(&raw_bytes(&result)).0)
            .filter(|text| !text.is_empty())
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub(super) fn decode_single(
    luma: Vec<u8>,
    width: u32,
    height: u32,
    hints: &mut DecodeHints,
) -> Result<(String, CodeEncoding, Vec<u8>), String> {
    let result = rxing::helpers::detect_in_luma_with_hints(
        luma,
        width,
        height,
        Some(BarcodeFormat::DATA_MATRIX),
        hints,
    )
    .map_err(|error| error.to_string())?;
    let bytes = raw_bytes(&result);
    if bytes.is_empty() {
        return Err("пустая полезная нагрузка".into());
    }
    let (text, encoding) = present(&bytes);
    Ok((text, encoding, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_and_invalid_utf8_stay_hex() {
        assert_eq!(present(&[0x00]).1, CodeEncoding::Hex);
        assert_eq!(present(&[0xff, 0xfe]).0, "fffe");
        let (text, encoding) = present(b"ok\n");
        assert_eq!(encoding, CodeEncoding::Utf8);
        assert_eq!(text, "ok\n");
        assert_eq!(present(b"  x  ").0, "  x  ");
        let all: Vec<u8> = (0u16..=255).map(|v| v as u8).collect();
        let (hex, encoding) = present(&all);
        assert_eq!(encoding, CodeEncoding::Hex);
        assert_eq!(hex.len(), 512);
        assert!(hex.starts_with("00") && hex.ends_with("ff"));
    }

    #[test]
    fn binary_symbol_round_trip() {
        use rxing::{BarcodeFormat, Writer, datamatrix::DataMatrixWriter};
        let samples: &[&[u8]] = &[
            &[0x00],
            &[0xff],
            &[0x80],
            &[0x09, 0x0d, 0x0a],
            &[0x1d],
            b"  edge  ",
            &[b'A', 0xff, b'B'],
            "Привет".as_bytes(),
        ];
        for sample in samples {
            let text: String = sample.iter().copied().map(char::from).collect();
            let matrix = DataMatrixWriter
                .encode(&text, &BarcodeFormat::DATA_MATRIX, 0, 0)
                .unwrap_or_else(|error| panic!("кодер не принял {sample:?}: {error}"));
            let width = matrix.getWidth();
            let height = matrix.getHeight();
            let mut luma = Vec::with_capacity((width * height) as usize);
            for y in 0..height {
                for x in 0..width {
                    luma.push(if matrix.get(x, y) { 0 } else { 255 });
                }
            }
            let mut decode_hints = DecodeHints::default();
            let (_text, _encoding, bytes) = decode_single(luma, width, height, &mut decode_hints)
                .unwrap_or_else(|error| panic!("декодер не прочитал {sample:?}: {error}"));
            assert_eq!(bytes.as_slice(), *sample, "байты разошлись для {sample:?}");
        }
    }
}
