//! Mip chains of alpha-masked textures: coverage kept per level, frames apart, colour
//! bled into empty texels, and the KTX2 layout.

use arbrume_core::math::DetMath;
use arbrume_texture::Image;
use arbrume_texture::mips::{BLEED_PASSES, MipAlpha, MipLevel, ktx2, mip_chain};
use ruzstd::decoding::StreamingDecoder;
use std::io::Read;

/// An RGBA image of `side` texels from a function of the texel.
fn image(side: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let mut data = Vec::new();
    for y in 0..side {
        for x in 0..side {
            data.extend(texel(x, y));
        }
    }
    Image {
        width: side,
        height: side,
        channels: 4,
        srgb: true,
        data,
    }
}

/// A hash of `(x, y)` in `[0, 1)`.
fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Small soft leaves: alpha falls from 1 to 0 over a radius of 3 texels around points
/// on a jittered grid of 8 texels, colour green.
fn leaves(side: u32) -> Image {
    image(side, |x, y| {
        let (cx, cy) = (x / 8, y / 8);
        let px = cx as f32 * 8.0 + 2.0 + 4.0 * hash(cx, cy);
        let py = cy as f32 * 8.0 + 2.0 + 4.0 * hash(cy, cx + 7);
        let d = ((x as f32 + 0.5 - px).det_powi(2) + (y as f32 + 0.5 - py).det_powi(2)).sqrt();
        let a = (1.0 - d / 3.0).clamp(0.0, 1.0);
        [40, 120, 30, (a * 255.0).round() as u8]
    })
}

/// The texels of `level`.
fn texels(level: &MipLevel) -> &[[u8; 4]] {
    level.rgba.as_chunks::<4>().0
}

/// Share of texels of `level` whose alpha passes `cutoff`.
fn passing(level: &MipLevel, cutoff: f32) -> f32 {
    let alphas = texels(level).iter().map(|px| px[3]);
    alphas
        .clone()
        .filter(|&a| f32::from(a) / 255.0 >= cutoff)
        .count() as f32
        / alphas.count() as f32
}

/// Mean alpha of the square `(x0, y0, side)` of `level`, in `[0, 1]`.
fn mean_alpha(level: &MipLevel, (x0, y0, side): (u32, u32, u32)) -> f32 {
    let mut sum = 0.0;
    for y in y0..y0 + side {
        for x in x0..x0 + side {
            sum += f32::from(level.rgba[(4 * (y * level.width + x) + 3) as usize]);
        }
    }
    sum / 255.0 / (side * side) as f32
}

#[test]
fn coverage_mode_keeps_the_share_of_passing_texels_per_level() {
    let source = leaves(256);
    let chain = mip_chain(&source, MipAlpha::Coverage, 0.5).unwrap();
    assert_eq!(chain.len(), 9);
    let target = passing(&chain[0], 0.5);
    assert!(target > 0.1, "{target}");
    // While a texel is smaller than a leaf (6 texels across); below, all texels look alike.
    for level in chain.iter().filter(|l| l.width >= 64) {
        let share = passing(level, 0.5);
        // Texels sharing an alpha code pass or fail together.
        assert!(
            (share - target).abs() < 0.02,
            "{} texels: {share} against {target}",
            level.width
        );
    }
}

#[test]
fn dither_mode_keeps_the_mean_coverage_of_each_frame() {
    let (frames, size) = (4, 64);
    let side = frames * size;
    let source = image(side, |x, y| {
        let (fx, fy) = (x % size, y % size);
        let coverage =
            ((x / size + frames * (y / size)) as f32 + 1.0) / (frames * frames + 1) as f32;
        let inside = (fx as f32 - 31.5).det_hypot(fy as f32 - 31.5) < 28.0;
        let opaque = inside && coverage > hash(x, y);
        [200, 90, 40, if opaque { 255 } else { 0 }]
    });
    let chain = mip_chain(&source, MipAlpha::Dither { tile: size }, 0.5).unwrap();
    for (k, level) in chain.iter().enumerate() {
        let tile = size >> k;
        if tile < 8 {
            break;
        }
        for f in 0..frames * frames {
            let (fx, fy) = (f % frames, f / frames);
            let source_mean = mean_alpha(&chain[0], (fx * size, fy * size, size));
            let mean = mean_alpha(level, (fx * tile, fy * tile, tile));
            // Interleaved gradient noise over a frame of tile^2 texels.
            assert!(
                (mean - source_mean).abs() < 2.0 / tile as f32,
                "level {k} frame {f}: {mean} against {source_mean}"
            );
            assert!(texels(level).iter().all(|px| px[3] == 0 || px[3] == 255));
        }
    }
}

/// Fails if the alpha of the first frame of `level` reached another frame or, with
/// `single` false (frames bleed apart), if red left the first frame or green entered it.
fn check_frames(level: &MipLevel, tile: u32, single: bool, k: usize) {
    for (at, px) in texels(level).iter().enumerate() {
        let (x, y) = (at as u32 % level.width, at as u32 / level.width);
        let frame = (x / tile, y / tile);
        if frame != (0, 0) {
            assert_eq!(px[3], 0, "alpha in frame {frame:?} at level {k}");
            assert!(single || px[0] == 0, "red in frame {frame:?} at level {k}");
        } else if !single {
            assert_eq!(px[1], 0, "green in the first frame at level {k}");
        }
    }
}

#[test]
fn frames_do_not_bleed_into_each_other() {
    let size = 32;
    let source = image(2 * size, |x, y| {
        let inside = x < size && y < size && (x as f32 - 15.5).det_hypot(y as f32 - 15.5) < 12.0;
        if inside {
            [255, 0, 0, 255]
        } else if x >= size && y < size {
            [0, 255, 0, 0]
        } else {
            [0, 0, 0, 0]
        }
    });
    for alpha in [MipAlpha::Dither { tile: size }, MipAlpha::Coverage] {
        let chain = mip_chain(&source, alpha, 0.5).unwrap();
        for (k, level) in chain.iter().enumerate() {
            let tile = size >> k;
            if tile == 0 {
                break;
            }
            check_frames(level, tile, alpha == MipAlpha::Coverage, k);
        }
    }
}

#[test]
fn colour_bleeds_into_empty_texels() {
    let source = image(64, |x, y| {
        if (x, y) == (20, 20) {
            [10, 60, 220, 255]
        } else {
            [0, 0, 0, 0]
        }
    });
    let chain = mip_chain(&source, MipAlpha::Coverage, 0.5).unwrap();
    let level = &chain[0];
    for y in 0..64u32 {
        for x in 0..64u32 {
            let px = &level.rgba[(4 * (y * 64 + x)) as usize..][..4];
            let reached = x.abs_diff(20) + y.abs_diff(20) <= BLEED_PASSES as u32;
            let expected: &[u8] = if reached { &[10, 60, 220] } else { &[0, 0, 0] };
            assert_eq!(&px[..3], expected, "texel ({x}, {y})");
            assert_eq!(px[3], if (x, y) == (20, 20) { 255 } else { 0 });
        }
    }
    for (k, level) in chain.iter().enumerate().skip(1) {
        let at = (4 * ((20 >> k) * level.width + (20 >> k))) as usize;
        assert_eq!(&level.rgba[at..at + 3], &[10, 60, 220], "level {k}");
    }
    let empty = image(16, |_, _| [5, 5, 5, 0]);
    let chain = mip_chain(&empty, MipAlpha::Coverage, 0.5).unwrap();
    assert!(
        chain
            .iter()
            .all(|l| texels(l).iter().all(|px| *px == [5, 5, 5, 0]))
    );
}

#[test]
fn ktx2_holds_the_levels_smallest_first() {
    let chain = mip_chain(&leaves(64), MipAlpha::Coverage, 0.5).unwrap();
    let file = ktx2(&chain);
    let u32_at = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
    let u64_at = |at: usize| u64::from_le_bytes(file[at..at + 8].try_into().unwrap()) as usize;
    assert_eq!(&file[..12], b"\xABKTX 20\xBB\r\n\x1A\n");
    assert_eq!(
        [u32_at(12), u32_at(16), u32_at(20), u32_at(24)],
        [43, 1, 64, 64]
    );
    assert_eq!(
        [u32_at(28), u32_at(32), u32_at(36), u32_at(40), u32_at(44)],
        [0, 0, 1, 7, 2]
    );
    let (dfd_offset, dfd_length) = (u32_at(48) as usize, u32_at(52) as usize);
    assert_eq!(dfd_length, 92);
    assert_eq!(u32_at(dfd_offset), 92);
    let mut previous = file.len();
    for (k, level) in chain.iter().enumerate() {
        let (offset, length) = (u64_at(80 + 24 * k), u64_at(88 + 24 * k));
        assert_eq!(u64_at(96 + 24 * k), level.rgba.len());
        let mut decoded = Vec::new();
        StreamingDecoder::new(&file[offset..offset + length])
            .unwrap()
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, level.rgba, "level {k}");
        assert!(
            offset + length <= previous,
            "level {k} is stored after a larger one"
        );
        previous = offset;
    }
    assert_eq!(
        file,
        ktx2(&mip_chain(&leaves(64), MipAlpha::Coverage, 0.5).unwrap())
    );
}

#[test]
fn chains_need_square_power_of_two_images_and_tiles() {
    let flat = |width, height| Image {
        width,
        height,
        channels: 4,
        srgb: true,
        data: vec![255; (4 * width * height) as usize],
    };
    for (width, height) in [(48, 48), (64, 32), (65, 65)] {
        let error = mip_chain(&flat(width, height), MipAlpha::Coverage, 0.5).unwrap_err();
        assert!(error.contains("power-of-two side"), "{error}");
    }
    for tile in [0, 24, 128] {
        let error = mip_chain(&flat(64, 64), MipAlpha::Dither { tile }, 0.5).unwrap_err();
        assert!(error.contains("dither tile"), "{error}");
    }
    assert_eq!(
        mip_chain(&flat(64, 64), MipAlpha::Dither { tile: 16 }, 0.5)
            .unwrap()
            .len(),
        7
    );
}
