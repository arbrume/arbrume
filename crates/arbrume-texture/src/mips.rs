//! Mipmap chains of alpha-masked base colour textures, written as KTX2.
//!
//! A renderer that builds the mipmaps of an alpha-tested texture itself averages the
//! alpha of small leaves under the cutoff, and a far crown thins out; it also averages
//! in the colour of empty texels. [`mip_chain`] builds the whole chain once, at export
//! time, and [`ktx2`] stores it so that a viewer only uploads it:
//!
//! * **Colour** is averaged in linear light, weighted by alpha; a block with no
//!   coverage takes the plain mean of its colours.
//! * **Bleeding.** Each empty texel (alpha 0) takes the mean colour of its filled
//!   neighbours, [`BLEED_PASSES`] times outwards, so bilinear filtering does not pull
//!   the colour of empty texels into the edges. Level 0 keeps the bytes of the source
//!   texels it does not fill.
//! * **Alpha** ([`MipAlpha`]): [`MipAlpha::Coverage`] scales the alpha of each level so
//!   that the share of texels passing the cutoff stays that of level 0 (Castaño 2010,
//!   "mip maps preserve coverage" in engines). [`MipAlpha::Dither`] makes each texel
//!   opaque where the mean coverage of its block exceeds a threshold of interleaved
//!   gradient noise (Jimenez 2014), empty elsewhere, as the impostor bake does for level
//!   0: every texel passes with probability equal to its coverage, whatever its colour,
//!   so the alpha-weighted colour is kept.
//! * **Tiles.** A level halves aligned blocks of two by two texels, and bleeding stays
//!   inside square tiles of `tile >> level` texels, so the frames of an impostor atlas
//!   (power-of-two frames) stay apart down to the level where a frame is one texel.
//!
//! Each level is computed from the unquantized level above it. With
//! [`MipAlpha::Coverage`] that level carries its alpha scale, as in NVTT, so that blocks
//! too small to hold a leaf still reach the cutoff; with [`MipAlpha::Dither`] it does not,
//! and the alpha of a level is the mean coverage of its block in level 0. When no scale
//! reaches the share of level 0 exactly (all texels of a small level alike), the smallest
//! scale above it is used. Everything is sequential: the bytes depend only on the input.

use crate::asset::srgb_to_linear;
use crate::image::{Image, srgb_code};
use arbrume_core::species::MAX_TEXTURE_RESOLUTION;
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

/// Passes of colour bleeding into empty texels, per level.
pub const BLEED_PASSES: usize = 4;

/// How the alpha of the levels below level 0 is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MipAlpha {
    /// Alpha scaled per level so that the share of texels at or above the cutoff stays
    /// that of level 0 (alpha-tested leaf cards).
    Coverage,
    /// Alpha 0 or 1 against interleaved gradient noise; `tile` is the side, in texels
    /// of level 0, of the square frames that must not bleed into each other.
    Dither {
        /// Side of a frame in texels of level 0 (a power of two).
        tile: u32,
    },
}

/// One level of a chain: RGBA, colour in sRGB, row-major from the top row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MipLevel {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// `4 * width * height` bytes.
    pub rgba: Vec<u8>,
}

/// A level in linear floating point: colour and alpha.
struct Linear {
    width: usize,
    height: usize,
    /// Side of the tiles bleeding stays inside, in texels of this level.
    tile: usize,
    color: Vec<[f32; 3]>,
    alpha: Vec<f32>,
}

impl Linear {
    /// Level 0 from an RGBA image whose colour is sRGB-encoded.
    fn of(image: &Image, tile: usize) -> Self {
        let (rgba, _) = image.data.as_chunks::<4>();
        Self {
            width: image.width as usize,
            height: image.height as usize,
            tile,
            color: rgba
                .iter()
                .map(|px| [0, 1, 2].map(|c| srgb_to_linear(px[c])))
                .collect(),
            alpha: rgba.iter().map(|px| f32::from(px[3]) / 255.0).collect(),
        }
    }

    /// The level below: each texel the alpha-weighted mean of a block of two by two.
    fn half(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut color = Vec::with_capacity(width * height);
        let mut alpha = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let (c, a) = self.block(x, y);
                color.push(c);
                alpha.push(a);
            }
        }
        Self {
            width,
            height,
            tile: (self.tile / 2).max(1),
            color,
            alpha,
        }
    }

    /// Mean colour and alpha of the block under texel `(x, y)` of the level below.
    fn block(&self, x: usize, y: usize) -> ([f32; 3], f32) {
        let (mut weighted, mut plain, mut sum) = ([0.0f32; 3], [0.0f32; 3], 0.0f32);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let sx = (2 * x + dx).min(self.width - 1);
            let sy = (2 * y + dy).min(self.height - 1);
            let at = sy * self.width + sx;
            let a = self.alpha[at];
            for c in 0..3 {
                weighted[c] += self.color[at][c] * a;
                plain[c] += self.color[at][c];
            }
            sum += a;
        }
        let color = if sum > 0.0 {
            weighted.map(|w| w / sum)
        } else {
            plain.map(|p| p / 4.0)
        };
        (color, sum / 4.0)
    }

    /// Gives each empty texel the mean colour of its filled neighbours in its tile,
    /// [`BLEED_PASSES`] times; returns which texels were filled so.
    fn bleed(&mut self) -> Vec<bool> {
        let mut filled: Vec<bool> = self.alpha.iter().map(|&a| a > 0.0).collect();
        let mut bled = vec![false; filled.len()];
        for _ in 0..BLEED_PASSES {
            let before = filled.clone();
            for at in 0..before.len() {
                if before[at] {
                    continue;
                }
                if let Some(color) = self.neighbour_mean(&before, at) {
                    self.color[at] = color;
                    filled[at] = true;
                    bled[at] = true;
                }
            }
        }
        bled
    }

    /// Mean colour of the `filled` four-neighbours of texel `at` in its tile.
    fn neighbour_mean(&self, filled: &[bool], at: usize) -> Option<[f32; 3]> {
        let (x, y) = (at % self.width, at / self.width);
        let tile = (x / self.tile, y / self.tile);
        let (mut sum, mut count) = ([0.0f32; 3], 0.0f32);
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx >= self.width || ny >= self.height || (nx / self.tile, ny / self.tile) != tile {
                continue;
            }
            let n = ny * self.width + nx;
            if filled[n] {
                for c in 0..3 {
                    sum[c] += self.color[n][c];
                }
                count += 1.0;
            }
        }
        (count > 0.0).then(|| sum.map(|s| s / count))
    }

    /// The 8-bit level, alpha made by `alpha` from the share `target` of level 0.
    /// With [`MipAlpha::Coverage`] the scale is also applied to the alpha of this level,
    /// which the next level averages.
    fn encode(&mut self, alpha: MipAlpha, cutoff: f32, target: f32) -> MipLevel {
        let codes: Vec<u8> = self.alpha.iter().map(|&a| code(a)).collect();
        let alphas: Vec<u8> = match alpha {
            MipAlpha::Coverage => {
                let scale = coverage_scale(&codes, cutoff, target);
                for a in &mut self.alpha {
                    *a = (*a * scale).min(1.0);
                }
                codes.iter().map(|&a| scaled(a, scale)).collect()
            }
            MipAlpha::Dither { .. } => (0..self.alpha.len())
                .map(|at| {
                    let (x, y) = (at % self.width, at / self.width);
                    if self.alpha[at] > threshold(x as u32, y as u32) {
                        255
                    } else {
                        0
                    }
                })
                .collect(),
        };
        let mut rgba = Vec::with_capacity(4 * alphas.len());
        for (color, a) in self.color.iter().zip(alphas) {
            rgba.extend(color.map(srgb_code));
            rgba.push(a);
        }
        MipLevel {
            width: self.width as u32,
            height: self.height as u32,
            rgba,
        }
    }
}

/// 8-bit code of a value in `[0, 1]`.
fn code(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Alpha code `a` scaled by `scale`, clamped to 255.
fn scaled(a: u8, scale: f32) -> u8 {
    (f32::from(a) * scale).round().min(255.0) as u8
}

/// Whether alpha code `a` passes an alpha test at `cutoff`, as a renderer reads it.
fn passes(a: u8, cutoff: f32) -> bool {
    f32::from(a) / 255.0 >= cutoff
}

/// Share of the alpha `codes` that pass `cutoff` once scaled by `scale`.
fn coverage(histogram: &[u32; 256], total: f32, cutoff: f32, scale: f32) -> f32 {
    let passing: u32 = (0..=255u8)
        .filter(|&a| passes(scaled(a, scale), cutoff))
        .map(|a| histogram[usize::from(a)])
        .sum();
    passing as f32 / total
}

/// The smallest scale of the alpha `codes` whose share passing `cutoff` reaches `target`,
/// by bisection over `[0, 64]` (Castaño 2010).
fn coverage_scale(codes: &[u8], cutoff: f32, target: f32) -> f32 {
    let mut histogram = [0u32; 256];
    for &a in codes {
        histogram[usize::from(a)] += 1;
    }
    let total = codes.len() as f32;
    let (mut lo, mut hi) = (0.0f32, 64.0f32);
    for _ in 0..24 {
        let mid = f32::midpoint(lo, hi);
        if coverage(&histogram, total, cutoff, mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

/// Threshold in `[0, 1)` of texel `(x, y)`: interleaved gradient noise (Jimenez 2014),
/// the noise of the impostor bake.
fn threshold(x: u32, y: u32) -> f32 {
    let v = 0.067_110_56 * x as f32 + 0.005_837_15 * y as f32;
    (52.982_918 * v.fract()).fract()
}

/// The mipmap chain of an RGBA `image` whose colour is sRGB-encoded, from level 0 (the
/// image, with its empty texels bled) down to one texel; `cutoff` is the alpha test of
/// the material, used by [`MipAlpha::Coverage`].
///
/// # Errors
///
/// Returns why the image is not square with a power-of-two side, or why the tile of
/// [`MipAlpha::Dither`] is not a power of two at most that side.
///
/// # Panics
///
/// If `image` is not RGBA ([`crate::decode_image`] always gives RGBA).
pub fn mip_chain(image: &Image, alpha: MipAlpha, cutoff: f32) -> Result<Vec<MipLevel>, String> {
    assert_eq!(image.channels, 4, "mip_chain takes an RGBA image");
    let tile = check_shape(image.width, image.height, alpha)?;
    let mut level = Linear::of(image, tile as usize);
    let bled = level.bleed();
    let mut first = image.data.clone();
    for (at, _) in bled.iter().enumerate().filter(|(_, b)| **b) {
        let color = level.color[at].map(srgb_code);
        first[4 * at..4 * at + 3].copy_from_slice(&color);
    }
    let codes: Vec<u8> = image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| px[3])
        .collect();
    let target = codes.iter().filter(|&&a| passes(a, cutoff)).count() as f32 / codes.len() as f32;
    let mut chain = vec![MipLevel {
        width: image.width,
        height: image.height,
        rgba: first,
    }];
    while level.width > 1 || level.height > 1 {
        level = level.half();
        level.bleed();
        chain.push(level.encode(alpha, cutoff, target));
    }
    Ok(chain)
}

/// The tile side of a chain: the image side for [`MipAlpha::Coverage`]. Halving blocks
/// of two by two loses no texel only on square power-of-two images and tiles.
fn check_shape(width: u32, height: u32, alpha: MipAlpha) -> Result<u32, String> {
    if width != height || !width.is_power_of_two() {
        return Err(format!(
            "{width} x {height} texels: mipmaps need a square image with a power-of-two side"
        ));
    }
    match alpha {
        MipAlpha::Coverage => Ok(width),
        MipAlpha::Dither { tile } if tile.is_power_of_two() && tile <= width => Ok(tile),
        MipAlpha::Dither { tile } => Err(format!(
            "dither tile of {tile} texels: must be a power of two at most the side {width}"
        )),
    }
}

/// `VK_FORMAT_R8G8B8A8_SRGB`.
const VK_FORMAT_R8G8B8A8_SRGB: u32 = 43;
/// The file identifier of KTX 2.0.
const KTX2_IDENTIFIER: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];
/// Bytes of the header and index before the level index.
const KTX2_HEADER: usize = 80;

/// The basic data format descriptor of 8-bit RGBA with sRGB colour and linear alpha
/// (Khronos Data Format 1.3, section 5), its total size first.
fn rgba_srgb_descriptor() -> Vec<u8> {
    let mut dfd = Vec::with_capacity(92);
    let mut word = |w: u32| dfd.extend(w.to_le_bytes());
    word(92);
    word(0);
    word(2 | (88 << 16));
    word(1 | (1 << 8) | (2 << 16));
    word(0);
    word(4);
    word(0);
    for (channel, id) in [0u32, 1, 2, 0x1F].into_iter().enumerate() {
        word(((channel as u32) * 8) | (7 << 16) | (id << 24));
        word(0);
        word(0);
        word(255);
    }
    dfd
}

/// `supercompressionScheme` of Zstandard.
const KTX2_ZSTD: u32 = 2;

/// The chain as a KTX 2.0 file: `VK_FORMAT_R8G8B8A8_SRGB`, the levels of `chain` (level
/// 0 first, each half the size of the one above), each compressed on its own with
/// Zstandard (supercompression scheme 2, the fastest level of `ruzstd`). Level data is
/// stored smallest first, as the format asks.
#[must_use]
pub fn ktx2(chain: &[MipLevel]) -> Vec<u8> {
    let packed: Vec<Vec<u8>> = chain
        .iter()
        .map(|level| compress_to_vec(level.rgba.as_slice(), CompressionLevel::Fastest))
        .collect();
    let dfd = rgba_srgb_descriptor();
    let kvd: &[u8] = b"KTXwriter\0arbrume\0";
    let kvd_entry = (4 + kvd.len()).next_multiple_of(4);
    let dfd_offset = KTX2_HEADER + 24 * chain.len();
    let kvd_offset = dfd_offset + dfd.len();
    let data_offset = kvd_offset + kvd_entry;
    let mut offsets = vec![0usize; chain.len()];
    let mut at = data_offset;
    for (index, level) in packed.iter().enumerate().rev() {
        offsets[index] = at;
        at += level.len();
    }
    let mut out = Vec::with_capacity(at);
    out.extend(KTX2_IDENTIFIER);
    let (width, height) = chain.first().map_or((0, 0), |l| (l.width, l.height));
    for value in [VK_FORMAT_R8G8B8A8_SRGB, 1, width, height, 0, 0, 1] {
        out.extend(value.to_le_bytes());
    }
    out.extend((chain.len() as u32).to_le_bytes());
    out.extend(KTX2_ZSTD.to_le_bytes());
    for value in [dfd_offset, dfd.len(), kvd_offset, kvd_entry] {
        out.extend((value as u32).to_le_bytes());
    }
    out.extend([0u8; 16]);
    for ((level, data), offset) in chain.iter().zip(&packed).zip(&offsets) {
        out.extend((*offset as u64).to_le_bytes());
        out.extend((data.len() as u64).to_le_bytes());
        out.extend((level.rgba.len() as u64).to_le_bytes());
    }
    out.extend(&dfd);
    out.extend((kvd.len() as u32).to_le_bytes());
    out.extend(kvd);
    out.resize(data_offset, 0);
    for data in packed.iter().rev() {
        out.extend(data);
    }
    out
}

/// Fails for an image of more than [`MAX_TEXTURE_RESOLUTION`] texels on a side.
fn check_side(width: u32, height: u32) -> Result<(), String> {
    if width.max(height) <= MAX_TEXTURE_RESOLUTION {
        return Ok(());
    }
    Err(format!(
        "{width} x {height} texels: over {MAX_TEXTURE_RESOLUTION} on a side"
    ))
}

/// The KTX2 file of the mip chain of an encoded texture (PNG or JPEG bytes, square with
/// a power-of-two side up to [`MAX_TEXTURE_RESOLUTION`] texels).
///
/// # Errors
///
/// Returns why the bytes do not decode, are too large or are not of that shape, or why
/// the dither tile is not a power of two (see [`mip_chain`]).
pub fn base_color_ktx2(bytes: &[u8], alpha: MipAlpha, cutoff: f32) -> Result<Vec<u8>, String> {
    let image = crate::asset::decode_checked(bytes, check_side)?;
    Ok(ktx2(&mip_chain(&image, alpha, cutoff)?))
}
