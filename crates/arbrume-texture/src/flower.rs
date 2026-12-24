//! Flower texture: the four cells of [`FlowerCell`], one texture per species.
//!
//! **Cells.** The *petal* has veins that fan out from its base and a few folds along it, with
//! the contrast `flower.veins`. The *grain* is made of rounded cells, one per floret of a disc
//! or scale of a spike, darker between them. The *wisp* is a bundle of fine strands that
//! spread from its base. The *hair* cell is a midrib with hairs that leave it towards its tip
//! and thin out at their ends; the alpha cuts out these two, and is 1 everywhere in the
//! others.
//!
//! **Colour.** Every cell is a grey scaled to the same mean, so the vertex colours give each
//! part of a flower its own colour. Everything here is chosen by eye.

use crate::image::Image;
use crate::noise;
use crate::surface::height_normals;
use arbrume_core::species::{Flower, FlowerCell};
use glam::{Vec2, Vec3};

/// Mean linear value of every cell.
const MEAN: f32 = 0.8;
/// Hairs along each side of the midrib of the hair cell.
const HAIRS: u32 = 24;
/// Strands of the wisp cell.
const STRANDS: u32 = 46;
/// How far along the midrib a hair goes while it crosses the half-width of the cell.
const SLANT: f32 = 0.55;

/// The maps of the flowers of a species.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowerMaps {
    /// sRGB RGBA albedo; the alpha cuts out the hairs.
    pub albedo: Image,
    /// Tangent-space normals.
    pub normal: Image,
    /// Mean linear colour of the albedo.
    pub mean: [f32; 3],
}

/// One texel: brightness, height and coverage.
struct Texel {
    value: f32,
    height: f32,
    alpha: f32,
}

fn petal(uv: Vec2, veins: f32, seed: u64) -> Texel {
    let side = uv.x - 0.5;
    let fan = side / (0.35 + 0.9 * uv.y).min(1.0);
    let wander = 0.02 * noise::tiled(uv, [3, 5], seed);
    let phase = (fan + wander) * 15.0;
    let distance = (phase - phase.round()).abs();
    let fade = 1.0 - noise::smoothstep(0.6, 1.0, uv.y);
    let vein = (1.0 - noise::smoothstep(0.05, 0.3, distance)) * fade;
    let fold = noise::fbm(Vec2::new(uv.x, 0.25 * uv.y), [9, 2], 3, seed ^ 1);
    let mottle = noise::fbm(uv, [6, 6], 3, seed ^ 2);
    Texel {
        value: 1.0 - 0.45 * veins * vein + 0.12 * fold + 0.05 * mottle,
        height: 0.5 * fold - 0.35 * veins * vein,
        alpha: 1.0,
    }
}

fn grain(uv: Vec2, seed: u64) -> Texel {
    let cell = noise::worley(uv * 11.0, [11, 11], 0.7, Vec2::ONE, seed);
    let bump = noise::smoothstep(0.0, 0.45, cell.border);
    let own = noise::unit(cell.id) - 0.5;
    Texel {
        value: 0.55 + 0.5 * bump + 0.25 * own,
        height: bump,
        alpha: 1.0,
    }
}

/// `texel` is the size of a texel in the unit square of the cell.
fn wisp(uv: Vec2, texel: f32, seed: u64) -> Texel {
    let (mut cover, mut shade) = (0.0_f32, 0.95);
    for strand in 0..STRANDS {
        let draw = |salt| noise::random(seed, strand, 0, salt);
        let side = 2.0 * (strand as f32 + draw(1)) / STRANDS as f32 - 1.0;
        let length = 1.0 - 0.45 * draw(2) * (0.4 + 0.6 * side.abs());
        if uv.y > length {
            continue;
        }
        let curl = 0.05 * (2.0 * draw(3) - 1.0) * uv.y * uv.y;
        let place = 0.5 + 0.46 * side * (0.12 + 0.88 * uv.y * (1.3 - 0.3 * uv.y)) + curl;
        let width = (0.009 * (1.0 - 0.6 * uv.y / length)).max(0.55 * texel);
        let inside = 1.0 - noise::smoothstep(width, width + texel, (uv.x - place).abs());
        if inside > cover {
            cover = inside;
            shade = 0.85 + 0.3 * draw(4);
        }
    }
    Texel {
        value: shade,
        height: 0.0,
        alpha: cover,
    }
}

/// `texel` is the size of a texel in the unit square of the cell.
fn hair(uv: Vec2, texel: f32, seed: u64) -> Texel {
    let side = (uv.x - 0.5) * 2.0;
    let out = side.abs();
    let half = u64::from(side > 0.0);
    let mut cover = 1.0 - noise::smoothstep(0.02, 0.02 + 2.0 * texel, 0.5 * out);
    cover *= 1.0 - noise::smoothstep(0.9, 1.0, uv.y);
    let mut shade = 0.9;
    let along = uv.y - SLANT * out * (1.0 - 0.3 * out);
    let nearest = (along * HAIRS as f32).floor() as i32;
    for index in nearest - 1..=nearest + 1 {
        if index < 0 {
            continue;
        }
        let draw = |salt| noise::random(seed ^ half, index as u32, 0, salt);
        let root = (index as f32 + 0.1 + 0.8 * draw(1)) / HAIRS as f32;
        let length = (0.55 + 0.45 * draw(2)).min(1.25 * (1.0 - root));
        let width = (0.011 * (1.0 - 0.5 * out / length.max(1e-3))).max(0.7 * texel);
        let inside = 1.0 - noise::smoothstep(width, width + texel, (along - root).abs());
        let reach = 1.0 - noise::smoothstep(length - 0.08, length, out);
        if inside * reach > cover {
            cover = inside * reach;
            shade = 0.88 + 0.24 * draw(3);
        }
    }
    Texel {
        value: shade,
        height: 0.0,
        alpha: cover,
    }
}

/// Synthesizes the texture of `flower`, `resolution` texels square, from `seed`.
#[must_use]
pub fn flower_maps(flower: &Flower, resolution: u32, seed: u64) -> FlowerMaps {
    let side = resolution as usize;
    let half = side / 2;
    let mut colors = vec![Vec3::ZERO; side * side];
    let mut normals = vec![Vec3::Z; side * side];
    let mut alpha = vec![1.0_f32; side * side];
    let inner = 1.0 - 2.0 * FlowerCell::PADDING;
    for (index, cell) in FlowerCell::ALL.into_iter().enumerate() {
        let texels: Vec<Texel> = (0..half * half)
            .map(|at| {
                let place = Vec2::new((at % half) as f32 + 0.5, (at / half) as f32 + 0.5);
                let uv = (place / half as f32 - FlowerCell::PADDING) / inner;
                let uv = uv.clamp(Vec2::ZERO, Vec2::ONE);
                let seed = seed ^ (index as u64) << 8;
                match cell {
                    FlowerCell::Petal => petal(uv, flower.veins, seed),
                    FlowerCell::Grain => grain(uv, seed),
                    FlowerCell::Wisp => wisp(uv, 1.0 / (inner * half as f32), seed),
                    FlowerCell::Hair => hair(uv, 1.0 / (inner * half as f32), seed),
                }
            })
            .collect();
        let weight: f32 = texels.iter().map(|t| t.alpha).sum();
        let sum: f32 = texels.iter().map(|t| t.alpha * t.value).sum();
        let scale = MEAN * weight.max(1e-6) / sum.max(1e-6);
        let heights: Vec<f32> = texels.iter().map(|t| t.height).collect();
        let spacing = [1.0 / half as f32; 2];
        let bumps = height_normals(&heights, half, spacing, 0.03, false);
        let corner = (index / 2) * half * side + (index % 2) * half;
        for (at, (texel, normal)) in texels.iter().zip(bumps).enumerate() {
            let to = corner + (at / half) * side + at % half;
            colors[to] = Vec3::splat((texel.value * scale).clamp(0.0, 1.0));
            normals[to] = normal;
            alpha[to] = texel.alpha;
        }
    }
    let covered: f32 = alpha.iter().sum();
    let total: f32 = colors.iter().zip(&alpha).map(|(c, a)| c.x * a).sum();
    FlowerMaps {
        albedo: Image::albedo(resolution, &colors, Some(&alpha)),
        normal: Image::normals(resolution, &normals),
        mean: [total / covered.max(1e-6); 3],
    }
}

#[cfg(test)]
mod tests {
    use super::{MEAN, flower_maps};
    use arbrume_core::math::DetMath;
    use arbrume_core::species::Flower;

    #[test]
    fn cells_share_one_mean_and_only_the_hairs_are_cut_out() {
        let maps = flower_maps(&Flower::default(), 128, 5);
        assert_eq!(maps, flower_maps(&Flower::default(), 128, 5));
        assert!((maps.mean[0] - MEAN).abs() < 0.03, "{:?}", maps.mean);
        let mut covered = [0.0_f32; 4];
        let mut value = [0.0_f32; 4];
        for y in 0..128 {
            for x in 0..128 {
                let texel = maps.albedo.texel(x, y);
                let cell = (y / 64 * 2 + x / 64) as usize;
                covered[cell] += texel.w;
                value[cell] += texel.w * texel.x.det_powf(2.2);
            }
        }
        for cell in 0..4 {
            let mean = value[cell] / covered[cell];
            assert!((mean - MEAN).abs() < 0.03, "cell {cell}: {mean}");
        }
        let share = covered.map(|c| c / (64.0 * 64.0));
        assert!(share[..2].iter().all(|&s| s > 0.999), "{share:?}");
        assert!(
            share[2..].iter().all(|s| (0.15..0.75).contains(s)),
            "{share:?}"
        );
    }
}
