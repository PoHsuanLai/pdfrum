//! Inputs the fuzz ring found, replayed on every commit.
//!
//! Each is the file libFuzzer wrote, under `tests/fuzz_found/`, run the way
//! its target runs it. The fuzz targets bound a run at 25 seconds and 4 GiB;
//! these hold the same inputs to a budget a test run can afford.

use std::time::{Duration, Instant};

use pdfrum_common::{Diagnostics, Limits};
use pdfrum_page::{ColorSpace, MeshParams, MeshReader, ShadingKind, parse_content};

/// What `fuzz/src/lib.rs`'s `limits` sets: the defaults, with decoded streams
/// held to 1 MiB.
fn limits() -> Limits {
    Limits {
        max_decoded_stream_len: 1 << 20,
        ..Limits::default()
    }
}

fn timed(what: &str, run: impl FnOnce()) {
    let start = Instant::now();
    run();
    let took = start.elapsed();
    eprintln!("{what}: {took:?}");
    assert!(took < Duration::from_secs(2), "{what} took {took:?}");
}

#[test]
fn a_content_stream_of_unclosed_dictionaries_and_arrays_parses_quickly() {
    let data = include_bytes!("fuzz_found/parse_content_slow.bin");
    timed("parse_content", || {
        let _ = parse_content(data, &limits(), &mut Diagnostics::with_limit(64));
    });
}

#[test]
fn an_inline_image_of_unclosed_dictionaries_and_arrays_parses_quickly() {
    let data = include_bytes!("fuzz_found/inline_image_slow.bin");
    timed("inline image", || {
        let _ = parse_content(data, &limits(), &mut Diagnostics::with_limit(64));
        let prefixed = [b"BI ".as_slice(), data].concat();
        let _ = parse_content(&prefixed, &limits(), &mut Diagnostics::with_limit(64));
    });
}

#[test]
fn a_patch_mesh_with_zero_width_flags_ends_with_its_data() {
    // The fuzz target's header: 32-bit coordinates, 1-bit components,
    // 0-bit flags, five components; then four bytes of body.
    let data = include_bytes!("fuzz_found/mesh_without_flag_bits.bin");
    let body = data.get(6..).unwrap_or_default();
    let decode: Vec<f32> = (0..4 + 2 * 5)
        .map(|i| if i % 2 == 0 { 0.0 } else { 255.0 })
        .collect();
    let params = MeshParams::new(32, 1, 0, 5, &decode, ShadingKind::LatticeMesh)
        .expect("a lattice does not check its flag width");
    let space = ColorSpace::DeviceRgb;
    for kind in [ShadingKind::CoonsMesh, ShadingKind::TensorMesh] {
        let patches = MeshReader::new(body, &params, &space, &[]).read_patches(kind);
        // Every patch reads at least one bit, so the data bounds the count.
        assert!(
            patches.len() <= body.len() * 8,
            "{kind:?}: {} patches from {} bytes",
            patches.len(),
            body.len()
        );
    }
}
