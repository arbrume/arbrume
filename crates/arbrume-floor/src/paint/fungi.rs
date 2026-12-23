//! Mushrooms: one image per kind, with the cap at the upper left, its underside at the
//! upper right and the stem over the lower half. Colours are chosen by eye.

use arbrume_core::math::DetMath;
use arbrume_core::rng::mix64;
use arbrume_texture::noise::{fbm, smoothstep, tiled, unit, worley};
use glam::{Vec2, Vec3};

use super::{Paint, Texel, tile};
use crate::fungi::Fungus;

/// Radius of the discs of the cap and of its underside in the image.
const DISC: f32 = 0.235;

/// Texture coordinates of the cap at relative radius `r` and `angle`.
pub fn cap_uv(r: f32, angle: f32) -> Vec2 {
    let (sin, cos) = angle.det_sin_cos();
    Vec2::splat(0.25) + Vec2::new(cos, sin) * (DISC * r)
}

/// Texture coordinates of the underside of the cap.
pub fn under_uv(r: f32, angle: f32) -> Vec2 {
    cap_uv(r, angle) + Vec2::new(0.5, 0.0)
}

/// Texture coordinates of the stem: `turn` around it, `t` from the cap to the foot.
pub fn stem_uv(turn: f32, t: f32) -> Vec2 {
    Vec2::new(turn, 0.51 + 0.48 * t)
}

/// A place of the image.
struct Spot {
    uv: Vec2,
    /// Relative radius on a disc, or the way down the stem.
    r: f32,
    /// Turns around the axis.
    turn: f32,
}

fn matte(color: Vec3, height: f32, rough: f32) -> Texel {
    Texel {
        color: color.max(Vec3::ZERO),
        height,
        rough,
    }
}

/// Blades around an axis: `count` whole ones and as many short ones between them. Gives
/// 1 on the edge of a blade and 0 between two.
fn blades(spot: &Spot, count: f32) -> f32 {
    let bent = spot.turn + 0.004 * fbm(spot.uv, [9, 9], 2, 0x31);
    let wave = |shift: f32| 0.5 + 0.5 * ((bent * count + shift) * std::f32::consts::TAU).det_cos();
    let long = wave(0.0).det_powf(1.6);
    let short = wave(0.5).det_powf(1.6) * smoothstep(0.55, 0.66, spot.r);
    long.max(short)
}

/// Small holes: 1 in a hole, 0 on the walls.
fn pores(uv: Vec2, along: i32) -> f32 {
    let cell = worley(uv * along as f32, [along, along], 0.8, Vec2::ONE, 0x32);
    1.0 - smoothstep(0.25, 0.42, cell.f1)
}

fn cap(kind: Fungus, spot: &Spot) -> Texel {
    let Spot { uv, r, turn } = *spot;
    let cloud = fbm(uv, [6, 6], 4, 0x41);
    let fine = fbm(uv, [60, 60], 3, 0x42);
    let rays = tiled(Vec2::new(turn, r * 0.4), [90, 3], 0x43);
    match kind {
        Fungus::Bolete => {
            let base = Vec3::new(0.175, 0.078, 0.030);
            let edge = Vec3::new(0.330, 0.175, 0.080);
            let color = base.lerp(edge, smoothstep(0.55, 1.0, r + 0.2 * cloud));
            let pale = smoothstep(0.965, 0.985, r);
            let color = color.lerp(Vec3::new(0.55, 0.43, 0.27), 0.8 * pale);
            let height = 0.0009 * cloud + 0.00015 * fine;
            matte(color * (1.0 + 0.5 * cloud + 0.12 * fine), height, 0.55)
        }
        Fungus::FlyAgaric => {
            let red = Vec3::new(0.50, 0.026, 0.010);
            let edge = Vec3::new(0.60, 0.085, 0.014);
            let color = red.lerp(edge, smoothstep(0.6, 1.0, r + 0.3 * cloud));
            let warp = 0.35 * Vec2::new(fbm(uv, [50, 50], 2, 0x44), fbm(uv, [50, 50], 2, 0x45));
            let wart = worley(uv * 26.0 + warp, [26, 26], 0.9, Vec2::ONE, 0x46);
            let lot = unit(mix64(wart.id));
            let size = (0.16 + 0.30 * lot) * (1.0 - 0.35 * r);
            let on = if unit(wart.id) < 0.78 {
                1.0 - smoothstep(size - 0.05, size + 0.02, wart.f1)
            } else {
                0.0
            };
            let on = on * (1.0 - smoothstep(0.93, 0.97, r));
            let white = Vec3::new(0.78, 0.72, 0.60) * (0.92 + 0.35 * fine);
            // The rim is finely grooved.
            let groove = smoothstep(0.86, 1.0, r) * (turn * 85.0 * std::f32::consts::TAU).det_cos();
            let color = color * (1.0 + 0.25 * cloud - 0.10 * groove);
            let rough = 0.28 + 0.6 * on;
            let height = 0.0016 * on * (1.0 + 0.5 * fine) + 0.0001 * groove;
            matte(color.lerp(white, on), height, rough)
        }
        Fungus::Chanterelle => {
            let yolk = Vec3::new(0.62, 0.275, 0.026);
            let pale = Vec3::new(0.70, 0.40, 0.085);
            let color = yolk.lerp(pale, smoothstep(0.7, 1.0, r + 0.4 * cloud));
            let height = 0.0009 * cloud + 0.0002 * rays;
            matte(color * (1.0 + 0.28 * cloud + 0.10 * rays), height, 0.75)
        }
        Fungus::Honey => {
            let heart = Vec3::new(0.150, 0.070, 0.022);
            let honey = Vec3::new(0.430, 0.235, 0.080);
            let mut color = heart.lerp(honey, smoothstep(0.05, 0.55, r + 0.12 * cloud));
            color = color.lerp(Vec3::new(0.52, 0.36, 0.18), smoothstep(0.86, 1.0, r));
            let scale = worley(uv * 46.0, [46, 46], 0.9, Vec2::new(1.0, 1.0), 0x47);
            let on = (1.0 - smoothstep(0.16, 0.34, scale.f1)) * (1.0 - smoothstep(0.35, 0.85, r));
            let groove = smoothstep(0.80, 1.0, r) * (turn * 60.0 * std::f32::consts::TAU).det_cos();
            color *= (1.0 - 0.62 * on) * (1.0 + 0.2 * cloud + 0.1 * rays - 0.10 * groove);
            matte(color, 0.0004 * on + 0.0001 * groove, 0.5)
        }
        Fungus::Bonnet => {
            let heart = Vec3::new(0.115, 0.078, 0.052);
            let edge = Vec3::new(0.410, 0.330, 0.250);
            let color = heart.lerp(edge, smoothstep(0.1, 1.0, r));
            // The gills show through as stripes.
            let stripe = (turn * 34.0 * std::f32::consts::TAU).det_cos() * smoothstep(0.25, 0.6, r);
            matte(
                color * (1.0 + 0.24 * stripe + 0.1 * cloud),
                0.0001 * stripe,
                0.5,
            )
        }
        Fungus::Tinder => tinder(spot, cloud, fine),
        Fungus::TurkeyTail => turkey_tail(spot, cloud, rays),
    }
}

/// Yearly ridges, grey with age, the last ones cinnamon and cream.
fn tinder(spot: &Spot, cloud: f32, fine: f32) -> Texel {
    let r = spot.r + 0.03 * cloud;
    let years = r * 7.5;
    let ridge = 0.5 - 0.5 * (years * std::f32::consts::TAU).det_cos();
    let band = unit(mix64(years.floor() as u64 + 7));
    let grey = Vec3::splat(0.17 + 0.13 * band) * Vec3::new(1.05, 1.0, 0.94);
    let mut color = grey.lerp(Vec3::new(0.24, 0.125, 0.055), smoothstep(0.62, 0.86, r));
    color = color.lerp(Vec3::new(0.52, 0.40, 0.25), smoothstep(0.90, 0.97, r));
    let crack = 1.0 - smoothstep(0.0, 0.05, tiled(spot.uv, [40, 40], 0x48).abs());
    color *= (1.0 + 0.4 * fine + 0.25 * cloud) * (0.62 + 0.38 * ridge) * (1.0 - 0.3 * crack);
    matte(color, 0.0030 * ridge + 0.0006 * fine, 0.85)
}

/// Velvet bands of brown, ochre and slate, with a cream edge.
fn turkey_tail(spot: &Spot, cloud: f32, rays: f32) -> Texel {
    let bands = [
        Vec3::new(0.120, 0.070, 0.042),
        Vec3::new(0.260, 0.160, 0.085),
        Vec3::new(0.085, 0.080, 0.085),
        Vec3::new(0.330, 0.215, 0.115),
        Vec3::new(0.150, 0.085, 0.050),
        Vec3::new(0.200, 0.190, 0.175),
        Vec3::new(0.105, 0.060, 0.038),
        Vec3::new(0.380, 0.265, 0.150),
    ];
    let r = (spot.r + 0.025 * cloud).max(0.0);
    let place = r * 11.0;
    let (own, next) = (place.floor() as usize, place.floor() as usize + 1);
    let part = smoothstep(0.72, 1.0, place.rem_euclid(1.0));
    let mut color = bands[own % 8].lerp(bands[next % 8], part);
    color = color.lerp(Vec3::new(0.66, 0.56, 0.41), smoothstep(0.90, 0.955, r));
    let ridge = (place * std::f32::consts::TAU).det_cos();
    matte(
        color * (1.0 + 0.30 * rays + 0.15 * cloud),
        0.0002 * ridge,
        0.8,
    )
}

fn under(kind: Fungus, spot: &Spot) -> Texel {
    let cloud = fbm(spot.uv, [6, 6], 3, 0x51);
    let gills = |count: f32, pale: Vec3, deep: Vec3| {
        let blade = blades(spot, count);
        matte(
            deep.lerp(pale, blade) * (1.0 + 0.2 * cloud),
            0.0012 * blade,
            0.85,
        )
    };
    let holes = |along: i32, pale: Vec3, deep: Vec3| {
        let hole = pores(spot.uv, along);
        matte(
            pale.lerp(deep, hole) * (1.0 + 0.2 * cloud),
            -0.0005 * hole,
            0.9,
        )
    };
    match kind {
        Fungus::Bolete => holes(
            110,
            Vec3::new(0.46, 0.40, 0.17),
            Vec3::new(0.20, 0.17, 0.05),
        ),
        Fungus::FlyAgaric => gills(
            62.0,
            Vec3::new(0.72, 0.67, 0.56),
            Vec3::new(0.34, 0.29, 0.21),
        ),
        Fungus::Chanterelle => gills(
            26.0,
            Vec3::new(0.68, 0.35, 0.05),
            Vec3::new(0.38, 0.15, 0.012),
        ),
        Fungus::Honey => gills(
            46.0,
            Vec3::new(0.56, 0.43, 0.27),
            Vec3::new(0.25, 0.16, 0.08),
        ),
        Fungus::Bonnet => gills(
            24.0,
            Vec3::new(0.52, 0.47, 0.40),
            Vec3::new(0.20, 0.17, 0.14),
        ),
        Fungus::Tinder => holes(
            120,
            Vec3::new(0.34, 0.24, 0.14),
            Vec3::new(0.13, 0.075, 0.035),
        ),
        Fungus::TurkeyTail => holes(
            130,
            Vec3::new(0.62, 0.55, 0.42),
            Vec3::new(0.32, 0.26, 0.17),
        ),
    }
}

fn stem(kind: Fungus, spot: &Spot) -> Texel {
    let Spot { uv, r: t, .. } = *spot;
    let fibre = fbm(uv, [70, 6], 3, 0x61);
    let cloud = fbm(uv, [5, 8], 3, 0x62);
    match kind {
        Fungus::Bolete => {
            // A pale net over the upper stem.
            let cell = worley(uv * Vec2::new(26.0, 30.0), [26, 30], 0.9, Vec2::ONE, 0x63);
            let net = 1.0 - smoothstep(0.02, 0.09, cell.border);
            let net = net * (1.0 - smoothstep(0.3, 0.8, t));
            let base = Vec3::new(0.46, 0.33, 0.19).lerp(Vec3::new(0.56, 0.46, 0.31), t);
            let color = base.lerp(Vec3::new(0.68, 0.60, 0.46), net);
            matte(color * (1.0 + 0.15 * cloud), 0.0005 * net, 0.8)
        }
        Fungus::FlyAgaric => {
            // Rows of scales around the bulb.
            let rows = t * 26.0 + 0.5 * cloud;
            let scale = smoothstep(0.4, 0.9, rows.rem_euclid(1.0)) * smoothstep(0.66, 0.8, t);
            let color = Vec3::new(0.72, 0.67, 0.55) * (1.0 + 0.16 * fibre - 0.35 * scale);
            matte(color, 0.0009 * scale + 0.0002 * fibre, 0.85)
        }
        Fungus::Chanterelle => {
            let color = Vec3::new(0.62, 0.31, 0.045).lerp(Vec3::new(0.66, 0.45, 0.15), t);
            matte(
                color * (1.0 + 0.2 * cloud + 0.1 * fibre),
                0.0003 * fibre,
                0.8,
            )
        }
        Fungus::Honey => {
            let color = Vec3::new(0.52, 0.38, 0.22).lerp(Vec3::new(0.130, 0.072, 0.035), t);
            matte(color * (1.0 + 0.5 * fibre), 0.0003 * fibre, 0.8)
        }
        _ => {
            let color = Vec3::new(0.36, 0.29, 0.22).lerp(Vec3::new(0.120, 0.055, 0.030), t);
            matte(color * (1.0 + 0.15 * fibre), 0.0001 * fibre, 0.45)
        }
    }
}

/// The paint of a kind.
pub fn paint(kind: Fungus) -> Paint {
    // Meters along a side of the image, for the slopes of the relief.
    let size = kind.radius() / DISC;
    tile(kind.name(), 512, size, |uv| {
        if uv.y >= 0.5 {
            let spot = Spot {
                uv,
                r: ((uv.y - 0.51) / 0.48).clamp(0.0, 1.0),
                turn: uv.x,
            };
            return stem(kind, &spot);
        }
        let left = uv.x < 0.5;
        let p = uv - Vec2::new(if left { 0.25 } else { 0.75 }, 0.25);
        let spot = Spot {
            uv,
            r: (p.length() / DISC).min(1.0),
            turn: p.y.det_atan2(p.x) / std::f32::consts::TAU + 0.5,
        };
        if left {
            cap(kind, &spot)
        } else {
            under(kind, &spot)
        }
    })
}
