//! Rock: tiles of mineral grain, one family per kind of stone, with crusts of lichen.

use arbrume_core::math::DetMath;
use arbrume_core::rng::mix64;
use arbrume_texture::noise::{fbm, smoothstep, tiled, unit, worley};
use glam::{Vec2, Vec3};

use super::{Paint, STONE_TILE, Texel, tile};
use crate::rock::Stone;

const SIDE: u32 = 1024;

/// Crystals of `cells` per tile: feldspar, quartz and black mica.
fn granite(uv: Vec2) -> Texel {
    let warp = 0.5 * Vec2::new(fbm(uv, [230, 230], 2, 1), fbm(uv, [230, 230], 2, 2));
    let grain = worley(uv * 250.0 + warp, [250, 250], 0.95, Vec2::ONE, 11);
    let (kind, tone) = (unit(grain.id), unit(mix64(grain.id)));
    let small = worley(uv * 390.0, [390, 390], 0.95, Vec2::ONE, 12);
    let mica = unit(small.id) < 0.17 + 0.16 * fbm(uv, [22, 22], 3, 13);
    let (mut color, mut height) = if kind < 0.6 {
        (
            Vec3::new(0.262, 0.240, 0.215) * (0.84 + 0.32 * tone),
            0.0003,
        )
    } else {
        (
            Vec3::new(0.190, 0.186, 0.178) * (0.78 + 0.44 * tone),
            0.0005,
        )
    };
    if mica {
        color = Vec3::new(0.095, 0.090, 0.083) * (0.75 + 0.5 * tone);
        height = -0.0004;
    }
    let weather = fbm(uv, [5, 5], 5, 14);
    let pits = smoothstep(0.28, 0.5, fbm(uv, [34, 34], 3, 15));
    let edge = smoothstep(0.0, 0.1, grain.border);
    Texel {
        color: color * (0.86 + 0.14 * edge) * (1.0 + 0.55 * weather) * (1.0 - 0.35 * pits),
        height: height + 0.0025 * fbm(uv, [26, 26], 5, 16) - 0.0022 * pits,
        rough: 0.85 + 0.1 * tone,
    }
}

/// Fine sand in films, pitted, stained by iron.
fn sandstone(uv: Vec2) -> Texel {
    let sand = fbm(uv, [220, 220], 2, 21);
    let film = fbm(uv, [6, 6], 5, 22);
    let pits = smoothstep(0.22, 0.42, fbm(uv, [42, 42], 3, 23));
    let rust = smoothstep(0.05, 0.6, fbm(uv, [4, 4], 5, 24));
    let base = Vec3::new(0.335, 0.265, 0.18).lerp(Vec3::new(0.27, 0.15, 0.075), 0.6 * rust);
    let speck = unit(worley(uv * 260.0, [260, 260], 0.9, Vec2::ONE, 25).id);
    Texel {
        color: base
            * (1.0 + 0.22 * sand + 0.35 * film)
            * (1.0 - 0.45 * pits)
            * (0.85 + 0.3 * speck),
        height: 0.0008 * sand + 0.005 * film - 0.004 * pits,
        rough: 0.95,
    }
}

/// Dark, split in thin scales, with threads of quartz.
fn schist(uv: Vec2) -> Texel {
    let warp = Vec2::new(fbm(uv, [6, 6], 4, 31), fbm(uv, [6, 6], 4, 32));
    let scale = |cells: i32, seed: u64| {
        let p = uv * cells as f32 + 1.6 * warp;
        worley(p, [cells, cells], 0.95, Vec2::ONE, seed)
    };
    let (large, small) = (scale(13, 33), scale(37, 34));
    let step = 0.6 * unit(large.id) + 0.4 * unit(small.id);
    let slope = 0.25 * (large.offset.x * (unit(large.id << 11) - 0.5));
    let grain = fbm(uv, [130, 130], 3, 35);
    let line = tiled(uv + 0.05 * warp, [5, 7], 36).abs() + 0.05 * fbm(uv, [40, 40], 2, 37);
    let gate = smoothstep(0.1, 0.4, fbm(uv, [4, 4], 2, 38));
    let vein = (1.0 - smoothstep(0.006, 0.02, line)) * gate;
    let rust = smoothstep(0.15, 0.6, fbm(uv, [7, 7], 4, 39));
    let base = Vec3::new(0.135, 0.14, 0.142).lerp(Vec3::new(0.17, 0.115, 0.07), 0.55 * rust);
    let shine = 0.85 + 0.35 * step;
    Texel {
        color: (base * shine * (1.0 + 0.4 * grain)).lerp(Vec3::splat(0.42), 0.8 * vein),
        height: 0.0045 * (step + slope) + 0.0008 * grain + 0.001 * vein,
        rough: 0.7 + 0.2 * grain,
    }
}

/// Pale, dissolved in cups and runnels, with fine cracks.
fn limestone(uv: Vec2) -> Texel {
    let cups = worley(
        uv * 24.0 + 0.8 * Vec2::new(fbm(uv, [12, 12], 3, 41), fbm(uv, [12, 12], 3, 42)),
        [24, 24],
        0.95,
        Vec2::ONE,
        43,
    );
    let cup = smoothstep(0.0, 0.55, cups.f1) * unit(cups.id);
    let cracks = 1.0 - smoothstep(0.004, 0.022, tiled(uv, [6, 5], 44).abs());
    let cracks = cracks * smoothstep(0.0, 0.3, fbm(uv, [5, 5], 2, 45));
    let fine = fbm(uv, [90, 90], 4, 46);
    let grey = fbm(uv, [5, 5], 5, 47);
    let base = Vec3::new(0.30, 0.29, 0.255)
        .lerp(Vec3::new(0.15, 0.15, 0.142), smoothstep(-0.2, 0.55, grey));
    Texel {
        color: base * (0.82 + 0.22 * cup) * (1.0 + 0.25 * fine) * (1.0 - 0.6 * cracks),
        height: 0.004 * cup + 0.0012 * fine - 0.003 * cracks,
        rough: 0.9,
    }
}

/// Close-grained and rolled smooth, with a few white threads and bruises.
fn quartzite(uv: Vec2) -> Texel {
    let grain = fbm(uv, [180, 180], 3, 51);
    let cloud = fbm(uv, [6, 6], 5, 52);
    let line = tiled(uv, [4, 6], 53).abs() + 0.02 * fbm(uv, [50, 50], 2, 54);
    let vein = 1.0 - smoothstep(0.003, 0.016, line);
    let vein = vein * smoothstep(0.0, 0.3, fbm(uv, [3, 3], 2, 55));
    let bruise = worley(uv * 60.0, [60, 60], 0.9, Vec2::ONE, 56);
    let bruised = unit(bruise.id) < 0.22;
    let mark = if bruised {
        1.0 - smoothstep(0.12, 0.26, bruise.f1)
    } else {
        0.0
    };
    let base = Vec3::new(0.27, 0.255, 0.24).lerp(Vec3::new(0.20, 0.155, 0.125), 0.5 + 0.7 * cloud);
    Texel {
        color: (base * (1.0 + 0.25 * grain + 0.1 * mark)).lerp(Vec3::splat(0.45), 0.75 * vein),
        height: 0.0006 * grain - 0.0007 * mark + 0.0003 * vein + 0.0012 * cloud,
        rough: 0.7,
    }
}

/// A crust of lichen: how much of it covers a point, and what it looks like there.
fn crust(uv: Vec2, cells: i32, share: f32, seed: u64) -> Option<(f32, Vec3, f32)> {
    let bend = 0.55 * Vec2::new(fbm(uv, [30, 30], 4, seed), fbm(uv, [30, 30], 4, seed + 1));
    let p = uv * cells as f32 + bend * cells as f32 / 14.0;
    let cell = worley(p, [cells, cells], 0.8, Vec2::ONE, seed + 2);
    let gate = 0.5 + 0.9 * fbm(uv, [3, 3], 2, seed + 3);
    let own = mix64(cell.id);
    if unit(cell.id) > share * gate * 1.6 {
        return None;
    }
    let ragged = 0.10 * fbm(uv, [90, 90], 3, seed + 4);
    let radius = 0.18 + 0.30 * unit(own);
    let r = (cell.f1 + ragged) / radius;
    let cover = 1.0 - smoothstep(0.88, 1.0, r);
    let kind = unit(own << 17);
    let color = if kind < 0.62 {
        Vec3::new(0.27, 0.30, 0.235)
    } else if kind < 0.82 {
        Vec3::new(0.40, 0.41, 0.35)
    } else if kind < 0.93 {
        Vec3::new(0.30, 0.215, 0.06)
    } else {
        Vec3::new(0.045, 0.045, 0.04)
    };
    // Cracked into scales, paler towards the growing rim.
    let scale = worley(uv * 250.0, [250, 250], 0.9, Vec2::ONE, seed + 5);
    let crack = smoothstep(0.02, 0.14, scale.border);
    let rim = 0.72 + 0.4 * r.det_powi(3);
    Some((cover, color * rim * (0.6 + 0.4 * crack), crack))
}

/// The tile of `stone` under `lichen` in `[0, 1]`.
pub fn material(stone: Stone, lichen: f32) -> Paint {
    let (name, rock): (_, fn(Vec2) -> Texel) = match stone {
        Stone::Granite => ("granite", granite),
        Stone::Sandstone => ("sandstone", sandstone),
        Stone::Schist => ("schist", schist),
        Stone::Limestone => ("limestone", limestone),
        Stone::Quartzite => ("quartzite", quartzite),
    };
    tile(name, SIDE, STONE_TILE, |uv| {
        let mut texel = rock(uv);
        for (cells, seed) in [(9, 100), (22, 200)] {
            if let Some((cover, color, crack)) = crust(uv, cells, 0.75 * lichen, seed) {
                let cover = cover * 0.88;
                texel.color = texel.color.lerp(color, cover);
                texel.height += cover * (0.0004 + 0.0006 * crack);
                texel.rough += (1.0 - texel.rough) * cover;
            }
        }
        texel.color = texel.color.clamp(Vec3::splat(0.01), Vec3::splat(0.85));
        texel
    })
}
