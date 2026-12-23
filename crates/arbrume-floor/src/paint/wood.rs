//! Wood without its bark: growth rings on a cut end, fibres on a torn or bare face, and
//! the soil held by an upturned root plate. Colours are light, for the vertex colours to
//! age them.

use arbrume_core::math::DetMath;
use arbrume_core::rng::mix64;
use arbrume_texture::noise::{fbm, random, smoothstep, tiled, unit, worley};
use glam::{Vec2, Vec3};

use super::{Paint, SOIL_TILE, Texel, WOOD_TILE, tile};

/// Rings from the pith to the bark.
const RINGS: f32 = 74.0;

/// Darkness of the drying cracks at a point of a cut end, at relative radius `r`.
fn checks(r: f32, angle: f32) -> f32 {
    let mut dark = 0.0_f32;
    for i in 0..15 {
        let own = |salt: u64| random(5, i, 0, salt);
        let wander = 0.05 * ((r * 9.0 + 7.0 * own(1)).det_sin() + 0.4 * (r * 31.0).det_sin());
        let at = own(2) * std::f32::consts::TAU + wander;
        let turn = (angle - at + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
        let away = (turn - std::f32::consts::PI).abs() * r;
        // Cracks open from the rim, or from the pith for a few long ones.
        let (from, to) = if i < 4 {
            (0.0, 0.35 + 0.5 * own(3))
        } else {
            (0.98 - 0.55 * own(3), 1.0)
        };
        let inside = smoothstep(from - 0.02, from + 0.1, r) * (1.0 - smoothstep(to - 0.15, to, r));
        let half = (0.002 + 0.007 * own(4)) * inside;
        dark = dark.max(smoothstep(0.0, 1.0, (half - away) / 0.003 + 0.5) * inside);
    }
    dark
}

/// A cut end: the image holds the disc, its rim at the middle of the sides.
pub fn rings() -> Paint {
    tile("cut_wood", 1024, 0.6, |uv| {
        let q = (uv - 0.5) * 2.0;
        // The pith is never in the middle.
        let pith = Vec2::new(0.09, -0.06) * (1.0 - q.length()).max(0.0);
        let p = q - pith;
        let angle = p.y.det_atan2(p.x);
        let wobble = 0.020 * fbm(uv, [5, 5], 3, 61) + 0.004 * fbm(uv, [40, 40], 2, 62);
        let r = p.length() + wobble * smoothstep(0.0, 0.3, p.length());
        // Good and bad years: the rings come closer and wider.
        let years = r * RINGS + 3.0 * (r * 11.0).det_sin() + 1.4 * (r * 29.0).det_sin();
        let late = years.rem_euclid(1.0);
        let line = smoothstep(0.35, 0.92, late) * (1.0 - smoothstep(0.94, 1.0, late));
        let heart = 1.0 - smoothstep(0.52, 0.60, r + 0.03 * fbm(uv, [7, 7], 2, 63));
        let crack = checks(r, angle);
        let rays = tiled(
            Vec2::new(angle / std::f32::consts::TAU + 0.5, r * 0.5),
            [220, 6],
            64,
        );
        let saw = fbm(Vec2::new(uv.x, uv.y + 0.03 * uv.x), [3, 150], 2, 65);
        let bark = smoothstep(0.945, 0.96, r);
        let sap = Vec3::new(0.62, 0.45, 0.265);
        let mut color = sap.lerp(Vec3::new(0.45, 0.265, 0.135), 0.75 * heart);
        color *= (1.0 - 0.42 * line) * (1.0 + 0.10 * rays + 0.10 * saw);
        color *= 1.0 + 0.25 * fbm(uv, [4, 4], 4, 66);
        color = color.lerp(Vec3::new(0.12, 0.075, 0.045), bark);
        Texel {
            color: color * (1.0 - 0.85 * crack),
            height: 0.0005 * line + 0.0007 * saw - 0.004 * crack - 0.002 * bark,
            rough: 0.85,
        }
    })
}

/// Fibres along `v`, split here and there.
pub fn grain() -> Paint {
    tile("bare_wood", 1024, WOOD_TILE, |uv| {
        let wander = 0.02 * fbm(uv, [2, 3], 3, 71) + 0.004 * fbm(uv, [9, 7], 2, 72);
        let p = Vec2::new((uv.x + wander).rem_euclid(1.0), uv.y);
        let fibre = fbm(p, [110, 5], 3, 73);
        let band = fbm(p, [24, 2], 3, 74);
        let split = tiled(p, [30, 3], 75).abs() + 0.08 * fbm(p, [90, 9], 2, 76);
        let gate = smoothstep(0.05, 0.35, fbm(p, [9, 3], 2, 77));
        let crack = (1.0 - smoothstep(0.02, 0.10, split)) * gate;
        // Galleries of beetle larvae, seen end on.
        let hole = worley(uv * 26.0, [26, 26], 0.9, Vec2::ONE, 78);
        let bored = if unit(hole.id) < 0.12 {
            1.0 - smoothstep(0.05, 0.075 + 0.05 * unit(mix64(hole.id)), hole.f1)
        } else {
            0.0
        };
        let base = Vec3::new(0.56, 0.405, 0.245);
        let warm = Vec3::new(0.42, 0.255, 0.13);
        let color = base.lerp(warm, (0.5 + band).clamp(0.0, 1.0));
        Texel {
            color: color * (1.0 + 0.5 * fibre) * (1.0 - 0.75 * crack) * (1.0 - 0.8 * bored),
            height: 0.0014 * fibre + 0.0018 * band - 0.0035 * crack - 0.002 * bored,
            rough: 0.9,
        }
    })
}

/// Crumbs of soil with small stones and rootlets.
pub fn soil() -> Paint {
    tile("soil", 1024, SOIL_TILE, |uv| {
        let bend = 0.6 * Vec2::new(fbm(uv, [20, 20], 3, 91), fbm(uv, [20, 20], 3, 92));
        let crumb = worley(uv * 70.0 + bend, [70, 70], 0.95, Vec2::ONE, 93);
        let lump = worley(uv * 18.0 + bend, [18, 18], 0.95, Vec2::ONE, 94);
        let fine = fbm(uv, [150, 150], 3, 95);
        let round = (1.0 - crumb.f1).max(0.0);
        let bulge = (1.0 - lump.f1).max(0.0);
        let stone = unit(lump.id) < 0.10;
        let cover = if stone {
            1.0 - smoothstep(0.26, 0.31, lump.f1)
        } else {
            0.0
        };
        let line = tiled(uv + 0.02 * bend, [7, 9], 96).abs();
        let rootlet =
            (1.0 - smoothstep(0.008, 0.024, line)) * smoothstep(0.0, 0.2, fbm(uv, [5, 5], 2, 97));
        let base = Vec3::new(0.130, 0.085, 0.052) * (0.65 + 0.7 * unit(crumb.id));
        let mut color = base * (0.45 + 0.75 * round) * (1.0 + 0.4 * fine);
        color = color.lerp(Vec3::new(0.24, 0.225, 0.20) * (1.0 + 0.3 * fine), cover);
        color = color.lerp(Vec3::new(0.21, 0.125, 0.065), 0.85 * rootlet);
        Texel {
            color,
            height: 0.004 * round * (1.0 - cover) + 0.008 * bulge + 0.003 * cover + 0.002 * rootlet,
            rough: 1.0,
        }
    })
}
