//! Moss: a tile of shoots seen from above, and shoots seen from the side on cards.

use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_texture::noise::{fbm, hash, smoothstep, unit};
use glam::{Vec2, Vec3};

use super::canvas::Stroke;
use super::{Canvas, MOSS_TILE, Paint, Texel, tile};

/// Shoots along a side of the tile: one every 6 mm or so.
const SHOOTS: i32 = 62;
/// Shoots seen from the side, in the two upper rows of four cells of the image of the cards.
pub const TUFT_CELLS: u32 = 8;

/// Colour of moss: `fresh` goes from old brown to the green of new tips.
fn green(fresh: f32) -> Vec3 {
    let old = Vec3::new(0.055, 0.050, 0.014);
    let deep = Vec3::new(0.050, 0.082, 0.014);
    let tip = Vec3::new(0.155, 0.190, 0.036);
    if fresh < 0.4 {
        old.lerp(deep, fresh / 0.4)
    } else {
        deep.lerp(tip, (fresh - 0.4) / 0.6)
    }
}

/// Height of the highest leaflet at `p` among the shoots around, and its shoot.
fn shoot(p: Vec2) -> (f32, u64) {
    let base = p.floor();
    let mut best = (0.0, 0);
    for step in 0..25 {
        let cell = base + Vec2::new((step % 5 - 2) as f32, (step / 5 - 2) as f32);
        let (x, y) = (cell.x as i32, cell.y as i32);
        let id = hash(71, x.rem_euclid(SHOOTS), y.rem_euclid(SHOOTS));
        let more = mix64(id);
        let center = cell + 0.5 + 0.9 * (Vec2::new(unit(id), unit(id << 20)) - 0.5);
        let away = p - center;
        let distance = away.length();
        let reach = 0.75 + 0.6 * unit(more);
        if distance > reach {
            continue;
        }
        let angle = away.y.det_atan2(away.x) + 0.5 * distance;
        let leaves = 5.0 + (unit(more << 20) * 3.0).floor();
        let turn = unit(more << 9) * std::f32::consts::TAU;
        let blade = 0.5 + 0.5 * (angle * leaves + turn).det_cos();
        // Two whorls, the inner one between the leaflets of the outer one.
        let inner = 0.5 - 0.5 * (angle * leaves + turn).det_cos();
        let r = distance / reach;
        let outer = blade * (1.0 - smoothstep(0.7, 1.0, r / (0.45 + 0.55 * blade)));
        let inner = inner * (1.0 - smoothstep(0.4, 0.62, r)) * 1.15;
        let height = (0.45 + 0.55 * unit(more << 31)) * (1.0 - 0.55 * r) * outer.max(inner);
        if height > best.0 {
            best = (height, more);
        }
    }
    best
}

/// The tile of the cushion.
pub fn cushion() -> Paint {
    tile("moss", 1024, MOSS_TILE, |uv| {
        let bend = 0.35 * Vec2::new(fbm(uv, [24, 24], 2, 5), fbm(uv, [24, 24], 2, 6));
        let (height, id) = shoot(uv * SHOOTS as f32 + bend);
        let patches = fbm(uv, [4, 4], 4, 81);
        let own = unit(id << 13) - 0.5;
        let fresh = (0.12 + 0.85 * height + 0.45 * patches + 0.28 * own).clamp(0.0, 1.0);
        let depth = smoothstep(0.02, 0.55, height);
        let swell = fbm(uv, [9, 9], 3, 82);
        Texel {
            color: green(fresh) * (0.22 + 0.78 * depth) * (1.0 + 0.25 * swell),
            height: 0.0042 * height + 0.004 * swell,
            rough: 1.0 - 0.15 * height,
        }
    })
}

/// Paints one shoot, a stem with leaflets pressed upwards, from `foot`.
fn paint(canvas: &mut Canvas, rng: &mut Rng, foot: Vec2, tall: f32, scale: f32) {
    let lean = rng.range(-0.45, 0.45);
    let fresh = rng.range(0.35, 0.8);
    let steps = 13;
    let mut at = foot;
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let heading = lean * (0.3 + t) + rng.range(-0.06, 0.06);
        let along = Vec2::new(heading.det_sin(), -heading.det_cos());
        let next = at + along * (tall / steps as f32);
        let stem = green(0.15 + 0.3 * t);
        canvas.stroke(&Stroke {
            from: at,
            to: next,
            width: [0.010 * scale, 0.008 * scale],
            color: [stem, stem],
        });
        for side in [-1.0, 1.0] {
            let open = side * (0.95 - 0.55 * t) + heading + rng.range(-0.15, 0.15);
            let long = scale * (0.13 - 0.05 * t) * rng.range(0.8, 1.2);
            let tip = at + long * Vec2::new(open.det_sin(), -open.det_cos());
            let tone = green((fresh * (0.45 + 0.7 * t) + rng.range(-0.1, 0.1)).clamp(0.0, 1.0));
            canvas.stroke(&Stroke {
                from: at,
                to: tip,
                width: [0.017 * scale, 0.004 * scale],
                color: [tone * 0.6, tone * 1.15],
            });
        }
        at = next;
    }
}

/// Paints a capsule on its stalk.
fn capsule(canvas: &mut Canvas, rng: &mut Rng, foot: Vec2, scale: f32) {
    let lean = rng.range(-0.2, 0.2);
    let top = foot + scale * 0.8 * Vec2::new(lean.det_sin(), -lean.det_cos());
    let red = Vec3::new(0.16, 0.045, 0.015);
    canvas.stroke(&Stroke {
        from: foot,
        to: top,
        width: [0.007 * scale, 0.006 * scale],
        color: [red, red * 1.3],
    });
    let brown = Vec3::new(0.20, 0.13, 0.03);
    canvas.stroke(&Stroke {
        from: top,
        to: top + scale * Vec2::new(0.07 * lean.signum(), 0.03),
        width: [0.02 * scale, 0.028 * scale],
        color: [brown, brown * 0.7],
    });
}

/// Paints a rosette of leaflets seen from above.
fn rosette(canvas: &mut Canvas, rng: &mut Rng, at: Vec2, reach: f32, tone: f32) {
    for (scale, light) in [(1.0, 0.75), (0.6, 1.15)] {
        let (leaves, turn) = (6, rng.angle());
        for k in 0..leaves {
            let angle =
                turn + (k as f32 + 0.3 * rng.signed()) / leaves as f32 * std::f32::consts::TAU;
            let tip = at
                + reach
                    * scale
                    * rng.range(0.75, 1.1)
                    * Vec2::new(angle.det_cos(), angle.det_sin());
            let color = green((tone + 0.1 * rng.signed()).clamp(0.0, 1.0)) * light;
            canvas.stroke(&Stroke {
                from: at,
                to: tip,
                width: [0.16 * reach, 0.05 * reach],
                color: [color * 0.55, color],
            });
        }
    }
}

/// Paints a strip where a carpet thins out upwards.
fn fringe(canvas: &mut Canvas, rng: &mut Rng, corner: Vec2, size: Vec2) {
    let reach = 0.17 * size.y;
    for k in 0..190 {
        let depth = k as f32 / 190.0;
        // From the outer edge inwards, so that the dense side lies on top.
        let high = (1.0 - depth) * rng.f32().det_powf(0.6);
        let at = corner + Vec2::new(rng.f32() * size.x, size.y * (0.98 - 0.80 * high));
        let inside = at.y - corner.y > reach && corner.y + size.y - at.y > 0.0;
        if inside {
            let tone = 0.5 + 0.25 * rng.f32();
            let size = reach * rng.range(0.6, 1.0);
            rosette(canvas, rng, at, size, tone);
        }
    }
}

/// The cards: cells with a few shoots each, some with capsules, over two strips of the
/// edge of a carpet.
pub fn tufts() -> Paint {
    let side = 1024;
    let cell = side as f32 / 4.0;
    let mut canvas = Canvas::new(side, green(0.45));
    for index in 0..2 {
        let mut rng = Rng::new(18, index, Stream::custom(0x60));
        let corner = Vec2::new(0.0, (2 + index) as f32 * cell);
        fringe(&mut canvas, &mut rng, corner, Vec2::new(side as f32, cell));
    }
    for index in 0..TUFT_CELLS {
        let mut rng = Rng::new(17, index, Stream::custom(0x60));
        let corner = Vec2::new((index % 4) as f32, (index / 4) as f32) * cell;
        let foot = |x: f32| corner + Vec2::new(x, 0.985) * cell;
        if index % 3 == 2 {
            for _ in 0..2 {
                let at = foot(rng.range(0.3, 0.7));
                capsule(&mut canvas, &mut rng, at, cell);
            }
        }
        for k in 0..6 {
            let x = 0.2 + 0.6 * (k as f32 + rng.f32()) / 6.0;
            let tall = cell * rng.range(0.42, 0.78);
            paint(&mut canvas, &mut rng, foot(x), tall, cell);
        }
    }
    canvas.paint("moss_tufts")
}
