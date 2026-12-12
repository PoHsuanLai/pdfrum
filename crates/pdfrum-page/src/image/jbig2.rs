//! JBIG2 decoding, behind a thin entry point.
//!
//! The decoder crate never appears in a signature: everything crosses this
//! boundary as bytes in and a [`BitImage`] out, so replacing it with a
//! first-party port is a drop-in change.
//!
//! JBIG2 in PDF is always one bit and one component — the dictionary
//! validation forces that before we get here. `/JBIG2Globals` is fetched from
//! the decode parameters and **absent or unfetchable globals are silently
//! tolerated**: the decoder is simply called without them.

use super::BitImage;
use crate::error::Error;
use pdfrum_common::Limits;

/// The decoder's page, packed into the bitmap the dictionary asked for.
///
/// `rows` are the codestream's rows as `u32` words, first pixel in the most
/// significant bit and black as 1, `source_width` pixels across. The
/// codestream is free to disagree with the dictionary's `w` by `h`, and the
/// dictionary wins: rows past `h` are dropped, missing rows stay white, and
/// pixels past either width never reach the row's padding bits. A corpus
/// document (`image_ccitt_transfer`) declares 400x400 over a 3562x851 page.
///
/// `None` when `w` by `h` does not fit in memory at all.
fn pack<'a>(
    rows: impl IntoIterator<Item = &'a [u32]>,
    source_width: u32,
    w: u32,
    h: u32,
) -> Option<BitImage> {
    let row_bytes = usize::try_from(w.div_ceil(8)).ok()?;
    let mut bits = vec![0u8; row_bytes.checked_mul(usize::try_from(h).ok()?)?];
    let width = w.min(source_width);
    let whole = usize::try_from(width / 8).ok()?;
    // The last byte keeps only the pixels inside `width`; the rest is padding.
    let tail = u8::MAX.checked_shl(8 - width % 8).unwrap_or(0);
    if row_bytes > 0 {
        for (out, words) in bits.chunks_exact_mut(row_bytes).zip(rows) {
            let bytes = words.iter().flat_map(|word| word.to_be_bytes());
            for (i, (byte, word_byte)) in out.iter_mut().zip(bytes).enumerate() {
                *byte = match i.cmp(&whole) {
                    std::cmp::Ordering::Less => word_byte,
                    std::cmp::Ordering::Equal => word_byte & tail,
                    std::cmp::Ordering::Greater => 0,
                };
            }
        }
    }
    Some(BitImage {
        width: w,
        height: h,
        row_bytes,
        bits,
    })
}

/// Decode an embedded JBIG2 image.
///
/// `globals` is the `/JBIG2Globals` stream's decoded bytes when there is one;
/// `None` is normal and not an error. `w` and `h` are the dictionary's
/// dimensions, which the codestream may disagree with — the dictionary wins,
/// because the rest of the image path is already sized to it.
///
/// # Errors
///
/// [`Error::CodecRejected`] when the codestream cannot be decoded or would
/// hold more than `limits.max_decoded_stream_len` bytes while decoding, and
/// [`Error::ImageTooLarge`] when the requested bitmap exceeds that budget.
pub fn decode_jbig2(
    globals: Option<&[u8]>,
    data: &[u8],
    w: u32,
    h: u32,
    limits: &Limits,
) -> Result<BitImage, Error> {
    let requested = usize::try_from(w.div_ceil(8))
        .ok()
        .zip(usize::try_from(h).ok())
        .and_then(|(row_bytes, rows)| row_bytes.checked_mul(rows));
    if requested.is_none_or(|len| len > limits.max_decoded_stream_len) {
        return Err(Error::ImageTooLarge);
    }
    let rejected = |_| Error::CodecRejected { codec: "JBIG2" };
    let settings = hayro_jbig2::DecodeSettings {
        memory_limit: Some(limits.max_decoded_stream_len),
        ..hayro_jbig2::DecodeSettings::default()
    };
    let globals = globals
        .map(|bytes| hayro_jbig2::Globals::new(bytes, &settings))
        .transpose()
        .map_err(rejected)?;
    let page =
        hayro_jbig2::Page::new_embedded(data, globals.as_ref(), &settings).map_err(rejected)?;
    let bitmap = page.decode().map_err(rejected)?;
    pack(bitmap.rows(), bitmap.width(), w, h).ok_or(Error::ImageTooLarge)
}

#[cfg(test)]
mod tests {
    // Test fixtures quote the oracle's own vectors, compare floats exactly
    // where the behaviour being pinned is exact, and index arrays whose
    // length the fixture itself fixes.
    #![allow(
        clippy::unreadable_literal,
        clippy::float_cmp,
        clippy::indexing_slicing,
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "test fixtures quote oracle vectors verbatim and compare exactly"
    )]

    use super::{BitImage, decode_jbig2};
    use pdfrum_common::Limits;

    #[test]
    fn garbage_is_rejected_rather_than_panicked_on() {
        let limits = Limits::default();
        for data in [&b""[..], b"\x00", b"not jbig2 at all", &[0xFFu8; 64]] {
            let got = decode_jbig2(None, data, 8, 8, &limits);
            assert!(got.is_err(), "{data:?} should be rejected");
        }
    }

    #[test]
    fn an_oversized_request_is_refused_before_decoding() {
        let limits = Limits {
            max_decoded_stream_len: 16,
            ..Limits::default()
        };
        assert!(decode_jbig2(None, b"", 1000, 1000, &limits).is_err());
    }

    /// `pack` over rows written as one word each.
    fn packed(rows: &[u32], source_width: u32, w: u32, h: u32) -> Vec<u8> {
        super::pack(rows.chunks(1), source_width, w, h)
            .expect("fits")
            .bits
    }

    #[test]
    fn a_codestream_wider_than_the_dictionary_does_not_bleed_into_the_padding() {
        // The dictionary says four pixels wide, so `row_bytes` is 1 and the
        // byte's low four bits are padding. The codestream is eight wide, its
        // last four pixels black: they must be dropped, not kept as padding.
        assert_eq!(
            packed(&[0x0F00_0000, 0x0F00_0000], 8, 4, 2),
            vec![0, 0],
            "pixels past the declared width must be dropped"
        );
    }

    #[test]
    fn a_row_ending_mid_byte_keeps_its_pixels_and_clears_its_padding() {
        // Twelve pixels declared, so `row_bytes` is 2 and the second byte's
        // top four bits are the row while its bottom four are padding.
        assert_eq!(
            packed(&[0x00FF_FF00], 32, 12, 1),
            vec![0b0000_0000, 0b1111_0000]
        );
    }

    #[test]
    fn bits_past_a_narrower_codestream_are_white() {
        // The decoder leaves bits past its own width unspecified: set here.
        assert_eq!(packed(&[0xFFFF_FFFF], 4, 12, 1), vec![0b1111_0000, 0]);
    }

    #[test]
    fn rows_past_the_dictionary_are_dropped_and_missing_rows_stay_white() {
        assert_eq!(packed(&[0x8000_0000; 3], 8, 8, 1), vec![0x80]);
        assert_eq!(packed(&[0x8000_0000], 8, 8, 3), vec![0x80, 0, 0]);
    }

    #[test]
    fn an_empty_image_packs_to_nothing() {
        assert_eq!(packed(&[0xFFFF_FFFF], 32, 0, 4), Vec::<u8>::new());
    }

    #[test]
    fn pixel_access_is_msb_first_and_bounds_checked() {
        let img = BitImage {
            width: 12,
            height: 2,
            row_bytes: 2,
            bits: vec![0b1000_0001, 0b0100_0000, 0, 0],
        };
        assert!(img.pixel(0, 0));
        assert!(!img.pixel(1, 0));
        assert!(img.pixel(7, 0));
        assert!(img.pixel(9, 0));
        assert!(!img.pixel(0, 1));
        // Out of bounds reads as unset rather than panicking.
        assert!(!img.pixel(99, 0));
        assert!(!img.pixel(0, 99));
    }
}
