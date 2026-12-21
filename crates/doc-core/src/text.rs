use std::borrow::Cow;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{DocError, DocResult};

/// Maximum editable text buffer size (32 MiB) to protect WebView2 and IPC memory.
pub const MAX_EDITABLE_TEXT_BYTES: u64 = 32 * 1024 * 1024;

/// Soft threshold (2 MiB) above which UI disables live split preview and heavy syntax linting.
pub const LARGE_TEXT_WARNING_BYTES: u64 = 2 * 1024 * 1024;

/// Supported on-disk text encodings preserved cleanly across Edit Mode saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1256,
}

impl TextEncoding {
    #[must_use]
    pub const fn has_bom(self) -> bool {
        matches!(self, Self::Utf8Bom | Self::Utf16Le | Self::Utf16Be)
    }

    #[must_use]
    pub const fn is_utf16(self) -> bool {
        matches!(self, Self::Utf16Le | Self::Utf16Be)
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "utf8",
            Self::Utf8Bom => "utf8Bom",
            Self::Utf16Le => "utf16Le",
            Self::Utf16Be => "utf16Be",
            Self::Windows1256 => "windows1256",
        }
    }
}

/// Line ending style detected on disk and preserved when writing back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    Lf,
    Crlf,
}

/// Decoded text payload normalized to `\n` for editor consumption alongside original metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodedTextDocument {
    pub content: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub had_bom: bool,
}

/// Detect dominant line ending style (`\r\n` vs `\n`) in decoded text.
#[must_use]
pub fn detect_line_ending(raw: &str) -> LineEnding {
    let bytes = raw.as_bytes();
    let mut crlf_count: usize = 0;
    let mut lone_lf_count: usize = 0;

    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            if idx > 0 && bytes[idx - 1] == b'\r' {
                crlf_count = crlf_count.saturating_add(1);
            } else {
                lone_lf_count = lone_lf_count.saturating_add(1);
            }
        }
    }

    if crlf_count > 0 && (lone_lf_count == 0 || crlf_count >= lone_lf_count) {
        LineEnding::Crlf
    } else {
        LineEnding::Lf
    }
}

/// Decode raw file bytes strictly without silent lossy replacement (`\u{FFFD}`).
pub fn decode_text_bytes(
    bytes: &[u8],
    encoding_override: Option<TextEncoding>,
) -> DocResult<DecodedTextDocument> {
    let (encoding, had_bom, payload) = resolve_encoding_and_payload(bytes, encoding_override);

    if !encoding.is_utf16() && payload.contains(&0x00) {
        return Err(DocError::UnsupportedFormat {
            extension: "BINARY_FILE: binary NUL byte detected".to_owned(),
        });
    }

    let raw_text = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => {
            let s = std::str::from_utf8(payload).map_err(|_| DocError::EncodingLoss {
                encoding: "utf8".to_owned(),
            })?;
            Cow::Borrowed(s)
        }
        TextEncoding::Utf16Le => decode_utf16(payload, true)?,
        TextEncoding::Utf16Be => decode_utf16(payload, false)?,
        TextEncoding::Windows1256 => {
            let (cow, had_errors) = encoding_rs::WINDOWS_1256.decode_without_bom_handling(payload);
            if had_errors {
                return Err(DocError::EncodingLoss {
                    encoding: "windows1256".to_owned(),
                });
            }
            cow
        }
    };

    let line_ending = detect_line_ending(&raw_text);
    let content = raw_text.replace("\r\n", "\n");

    Ok(DecodedTextDocument {
        content,
        encoding,
        line_ending,
        had_bom,
    })
}

/// Encode editor `\n`-normalized text back into target encoding and line endings.
pub fn encode_text_document(
    content: &str,
    encoding: TextEncoding,
    line_ending: LineEnding,
) -> DocResult<Vec<u8>> {
    // Strip existing `\r\n` first so converting to CRLF can never emit `\r\r\n`.
    let lf_clean = content.replace("\r\n", "\n");
    let normalized: Cow<'_, str> = match line_ending {
        LineEnding::Lf => Cow::Borrowed(lf_clean.as_str()),
        LineEnding::Crlf => Cow::Owned(lf_clean.replace('\n', "\r\n")),
    };

    match encoding {
        TextEncoding::Utf8 => Ok(normalized.as_bytes().to_vec()),
        TextEncoding::Utf8Bom => {
            let mut out = Vec::with_capacity(normalized.len().saturating_add(3));
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(normalized.as_bytes());
            Ok(out)
        }
        TextEncoding::Utf16Le => {
            let mut out = Vec::with_capacity(normalized.len().saturating_mul(2).saturating_add(2));
            out.extend_from_slice(&[0xFF, 0xFE]);
            for unit in normalized.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            Ok(out)
        }
        TextEncoding::Utf16Be => {
            let mut out = Vec::with_capacity(normalized.len().saturating_mul(2).saturating_add(2));
            out.extend_from_slice(&[0xFE, 0xFF]);
            for unit in normalized.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            Ok(out)
        }
        TextEncoding::Windows1256 => {
            let (cow, _actual, had_errors) =
                encoding_rs::WINDOWS_1256.encode(normalized.as_ref());
            if had_errors {
                return Err(DocError::EncodingLoss {
                    encoding: "windows1256".to_owned(),
                });
            }
            Ok(cow.into_owned())
        }
    }
}

/// Deterministic hex hash used for isolated working-copy recovery draft filenames.
#[must_use]
pub fn canonical_path_draft_key(canonical_path: &Path) -> String {
    blake3::hash(canonical_path.to_string_lossy().as_bytes())
        .to_hex()
        .to_string()
}

fn resolve_encoding_and_payload(
    bytes: &[u8],
    encoding_override: Option<TextEncoding>,
) -> (TextEncoding, bool, &[u8]) {
    if let Some(enc) = encoding_override {
        return match enc {
            TextEncoding::Utf8 => {
                let payload = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
                (TextEncoding::Utf8, false, payload)
            }
            TextEncoding::Utf8Bom => {
                if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
                    (TextEncoding::Utf8Bom, true, rest)
                } else {
                    (TextEncoding::Utf8Bom, false, bytes)
                }
            }
            TextEncoding::Utf16Le => {
                if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
                    (TextEncoding::Utf16Le, true, rest)
                } else {
                    (TextEncoding::Utf16Le, false, bytes)
                }
            }
            TextEncoding::Utf16Be => {
                if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
                    (TextEncoding::Utf16Be, true, rest)
                } else {
                    (TextEncoding::Utf16Be, false, bytes)
                }
            }
            TextEncoding::Windows1256 => (TextEncoding::Windows1256, false, bytes),
        };
    }

    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (TextEncoding::Utf8Bom, true, rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (TextEncoding::Utf16Le, true, rest)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (TextEncoding::Utf16Be, true, rest)
    } else {
        (TextEncoding::Utf8, false, bytes)
    }
}

fn decode_utf16(payload: &[u8], little_endian: bool) -> DocResult<Cow<'_, str>> {
    let enc_name = if little_endian { "utf16Le" } else { "utf16Be" };
    if !payload.len().is_multiple_of(2) {
        return Err(DocError::EncodingLoss {
            encoding: enc_name.to_owned(),
        });
    }
    let decoder = if little_endian {
        encoding_rs::UTF_16LE
    } else {
        encoding_rs::UTF_16BE
    };
    let (cow, had_errors) = decoder.decode_without_bom_handling(payload);
    if had_errors {
        return Err(DocError::EncodingLoss {
            encoding: enc_name.to_owned(),
        });
    }
    Ok(cow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_utf8_and_utf8_bom_preserving_line_endings() -> DocResult<()> {
        let lf_bytes = b"# Title\nLine two\n";
        let dec_lf = decode_text_bytes(lf_bytes, None)?;
        assert_eq!(dec_lf.encoding, TextEncoding::Utf8);
        assert_eq!(dec_lf.line_ending, LineEnding::Lf);
        assert!(!dec_lf.had_bom);
        assert_eq!(dec_lf.content, "# Title\nLine two\n");
        assert_eq!(
            encode_text_document(&dec_lf.content, dec_lf.encoding, dec_lf.line_ending)?,
            lf_bytes
        );

        let mut bom_crlf = vec![0xEF, 0xBB, 0xBF];
        bom_crlf.extend_from_slice("مرحبا\r\nPinPane\r\n".as_bytes());
        let dec_bom = decode_text_bytes(&bom_crlf, None)?;
        assert_eq!(dec_bom.encoding, TextEncoding::Utf8Bom);
        assert_eq!(dec_bom.line_ending, LineEnding::Crlf);
        assert!(dec_bom.had_bom);
        assert_eq!(dec_bom.content, "مرحبا\nPinPane\n");
        assert_eq!(
            encode_text_document(&dec_bom.content, dec_bom.encoding, dec_bom.line_ending)?,
            bom_crlf
        );
        Ok(())
    }

    #[test]
    fn round_trips_utf16_le_and_be() -> DocResult<()> {
        let sample = "Hello مرحبا\nWorld";
        let le_bytes = encode_text_document(sample, TextEncoding::Utf16Le, LineEnding::Crlf)?;
        assert!(le_bytes.starts_with(&[0xFF, 0xFE]));
        let dec_le = decode_text_bytes(&le_bytes, None)?;
        assert_eq!(dec_le.encoding, TextEncoding::Utf16Le);
        assert_eq!(dec_le.line_ending, LineEnding::Crlf);
        assert!(dec_le.had_bom);
        assert_eq!(dec_le.content, sample);

        let be_bytes = encode_text_document(sample, TextEncoding::Utf16Be, LineEnding::Lf)?;
        assert!(be_bytes.starts_with(&[0xFE, 0xFF]));
        let dec_be = decode_text_bytes(&be_bytes, None)?;
        assert_eq!(dec_be.encoding, TextEncoding::Utf16Be);
        assert_eq!(dec_be.line_ending, LineEnding::Lf);
        assert!(dec_be.had_bom);
        assert_eq!(dec_be.content, sample);
        Ok(())
    }

    #[test]
    fn decodes_windows_1256_arabic_and_rejects_unmappable_emoji_on_encode() -> DocResult<()> {
        // "مرحبا" in Windows-1256: 0xE3, 0xD1, 0xCD, 0xC8, 0xC7
        let raw = [0xE3u8, 0xD1, 0xCD, 0xC8, 0xC7, b'\r', b'\n', b'1'];
        assert!(matches!(
            decode_text_bytes(&raw, None),
            Err(DocError::EncodingLoss { ref encoding }) if encoding == "utf8"
        ));

        let dec = decode_text_bytes(&raw, Some(TextEncoding::Windows1256))?;
        assert_eq!(dec.encoding, TextEncoding::Windows1256);
        assert_eq!(dec.line_ending, LineEnding::Crlf);
        assert!(!dec.had_bom);
        assert_eq!(dec.content, "مرحبا\n1");

        let encoded = encode_text_document(&dec.content, dec.encoding, dec.line_ending)?;
        assert_eq!(encoded, raw);

        let loss = encode_text_document("مرحبا 😀", TextEncoding::Windows1256, LineEnding::Lf);
        assert!(matches!(
            loss,
            Err(DocError::EncodingLoss { ref encoding }) if encoding == "windows1256"
        ));
        Ok(())
    }

    #[test]
    fn rejects_binary_nul_bytes_and_invalid_utf8() {
        let binary = [0x89u8, 0x50, 0x4E, 0x47, 0x00, 0x0A];
        assert!(matches!(
            decode_text_bytes(&binary, None),
            Err(DocError::UnsupportedFormat { .. })
        ));
        assert!(matches!(
            decode_text_bytes(&binary, Some(TextEncoding::Windows1256)),
            Err(DocError::UnsupportedFormat { .. })
        ));

        let bad_utf8 = [0xFFu8, 0xFE, 0xFD];
        // FF FE looks like UTF-16LE BOM with odd trailing byte -> EncodingLoss
        assert!(matches!(
            decode_text_bytes(&bad_utf8, None),
            Err(DocError::EncodingLoss { .. })
        ));

        let bad_utf8_no_bom = [0xC3u8, 0x28];
        assert!(matches!(
            decode_text_bytes(&bad_utf8_no_bom, None),
            Err(DocError::EncodingLoss { ref encoding }) if encoding == "utf8"
        ));
    }

    #[test]
    fn avoids_double_cr_when_encoding_mixed_crlf_input() -> DocResult<()> {
        let mixed = "a\r\nb\nc\r\n";
        let out = encode_text_document(mixed, TextEncoding::Utf8, LineEnding::Crlf)?;
        assert_eq!(out, b"a\r\nb\r\nc\r\n");
        Ok(())
    }
}
