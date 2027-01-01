//! Moss lying on a surface: a cushion with its own thickness that dives under the
//! surface where it ends, and cards of shoots standing on it.

use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_texture::noise::smoothstep;
use glam::Vec3;

use crate::levels::{COARSE, Card, Carpet, Layer, Mapping, Model, Veil};
use crate::paint::{MOSS_TILE, Skin, Skins, TUFT_CELLS};
use crate::shell::Shell;
use arbrume_core::noise3::{cells3, fbm3};

const TUFTS: Stream = Stream::custom(0x61);

/// How moss settles on a surface.
#[derive(Debug, Clone, Copy)]
pub struct Bed {
    /// Share of the places that suit it that it covers, in `[0, 1]`.
    pub amount: f32,
    /// Thickness of a full cushion, in meters.
    pub thickness: f32,
    /// Horizontal direction of the damp, shaded side.
    pub damp: Vec3,
    /// Most cards.
    pub tufts: usize,
    pub seed: u64,
}

impl Bed {
    /// A bed for a thing of `size` meters: moss of `amount`, its damp side drawn by lot.
    pub fn new(amount: f32, size: f32, seed: u64) -> Self {
        let mut rng = Rng::new(seed, 0, TUFTS);
        let side = rng.unit_sphere();
        Self {
            amount,
            thickness: (0.030 * size.max(0.05).sqrt()).clamp(0.006, 0.045),
            damp: Vec3::new(side.x, 0.0, side.z).normalize_or(Vec3::X),
            tufts: 750,
            seed,
        }
    }
}

/// Thickness of the moss at each vertex of `host`, negative where there is none.
fn thickness(host: &Shell, bed: &Bed) -> Vec<f32> {
    let relief = host.blur(host.relief(), 2);
    let spread = relief.iter().map(|r| r.abs()).sum::<f32>() / relief.len().max(1) as f32;
    let raw = |v: usize| {
        let (p, n) = (host.pos[v], host.normal[v]);
        let up = smoothstep(-0.35, 0.85, n.y);
        let hollow = (-relief[v] / (3.0 * spread.max(1e-6))).clamp(-1.0, 1.0);
        let damp = n.dot(bed.damp);
        let low = 1.0 - smoothstep(0.02, 0.35, p.y);
        let patch = fbm3(p * 2.6 + 40.0, 4, bed.seed);
        let ragged = fbm3(p * 17.0, 3, bed.seed ^ 5);
        let wish =
            0.62 * up + 0.16 * hollow + 0.17 * damp + 0.14 * low + 0.55 * patch + 0.08 * ragged;
        let cover = wish - (1.02 - 1.0 * bed.amount);
        if cover <= 0.0 {
            return (cover * 0.12).max(-0.35 * bed.thickness);
        }
        let cushion = cells3(p / (2.2 * bed.thickness) + 0.4 * ragged, bed.seed ^ 9);
        let dome = 1.0 - {
            let d = (cushion.near * 1.15).min(1.0);
            d * d
        };
        let full = smoothstep(-0.10, 0.22, cover);
        bed.thickness * full * (0.35 + 0.65 * dome) * (0.8 + 0.4 * patch)
    };
    (0..host.pos.len())
        .map(|v| raw(host.weld[v] as usize))
        .collect()
}

/// The cushion on `host`, the thickness at each of its vertices, and the share of green
/// at each vertex of the host.
fn cushion(host: &Shell, bed: &Bed) -> (Shell, Vec<f32>, Vec<f32>) {
    let height = thickness(host, bed);
    let share = host
        .blur(height.clone(), 6)
        .iter()
        .map(|h| smoothstep(-0.1, 0.5, h / bed.thickness))
        .collect();
    let mut shell = host.clone();
    for v in 0..shell.pos.len() {
        let h = height[v];
        shell.pos[v] += host.normal[v] * h;
        let thick = (h / bed.thickness).clamp(0.0, 1.2);
        let hue = fbm3(host.pos[v] * 5.0, 3, bed.seed ^ 0x21);
        // Thin moss at the edge is younger and drier than the middle of the cushion.
        let edge = 1.0 - smoothstep(0.0, 0.45, thick);
        let tint = Vec3::new(
            1.0 + 0.32 * hue + 0.15 * edge,
            1.0 + 0.10 * hue,
            1.0 - 0.1 * hue,
        );
        shell.tint[v] = tint * (0.52 + 0.40 * thick);
    }
    // The height rides along in the tint while the vertices are renumbered.
    let tints = std::mem::replace(
        &mut shell.tint,
        height.iter().map(|h| Vec3::splat(*h)).collect(),
    );
    let mut tinted = shell.clone();
    tinted.tint = tints;
    let keep = |t: [u32; 3]| t.iter().any(|v| height[*v as usize] > 0.0);
    shell.retain(keep);
    tinted.retain(keep);
    tinted.shade();
    let height = shell.tint.iter().map(|t| t.x).collect();
    (tinted, height, share)
}

/// Shoots standing on the cushion, in an order drawn by lot.
fn tufts(shell: &Shell, height: &[f32], bed: &Bed) -> Vec<Card> {
    let area = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|v| shell.pos[v as usize]);
        let own = 0.5 * (b - a).cross(c - a).length();
        let least = t
            .map(|v| height[v as usize])
            .into_iter()
            .fold(f32::MAX, f32::min);
        let above = t.iter().all(|v| shell.pos[*v as usize].y > 0.0);
        if least <= 0.0 || !above {
            return 0.0;
        }
        own * if least < 0.4 * bed.thickness {
            4.0
        } else {
            1.0
        }
    };
    let total: f32 = shell.tris.iter().map(area).sum();
    // At most one card per 4 square centimeters.
    let wanted = (total / 4e-4).min(bed.tufts as f32);
    let mut out: Vec<(u64, Card)> = Vec::new();
    for (index, t) in shell.tris.iter().enumerate() {
        let mut rng = Rng::new(bed.seed, index as u32, TUFTS);
        let count = (area(t) / total.max(1e-9) * wanted + rng.f32()).floor();
        for _ in 0..count as u32 {
            out.push((rng.next_u64(), card(shell, *t, &mut rng, bed)));
        }
    }
    out.sort_by_key(|(key, _)| *key);
    out.into_iter().map(|(_, card)| card).collect()
}

fn card(shell: &Shell, tri: [u32; 3], rng: &mut Rng, bed: &Bed) -> Card {
    let (mut first, mut second) = (rng.f32(), rng.f32());
    if first + second > 1.0 {
        (first, second) = (1.0 - first, 1.0 - second);
    }
    let mix = |values: &[Vec3]| {
        let [a, b, c] = tri.map(|i| values[i as usize]);
        a + (b - a) * first + (c - a) * second
    };
    let normal = mix(&shell.normal).normalize_or(Vec3::Y);
    let up = (normal + 0.5 * Vec3::Y + 0.35 * rng.unit_sphere()).normalize_or(Vec3::Y);
    let side = up
        .cross(rng.unit_sphere())
        .try_normalize()
        .unwrap_or_else(|| up.any_orthonormal_vector());
    let tall = (0.5 * bed.thickness).clamp(0.007, 0.015) * rng.range(0.8, 1.5);
    let pick = rng.below(TUFT_CELLS);
    let (cell, pad) = (0.25, 0.004);
    let (left, top) = ((pick % 4) as f32 * cell, (pick / 4) as f32 * cell);
    Card {
        foot: mix(&shell.pos) - up * (0.12 * tall),
        normal,
        side: side * (0.55 * tall),
        up: up * tall,
        cell: [left + pad, top + pad, left + cell - pad, top + cell - pad],
        tint: mix(&shell.tint).clamp(Vec3::splat(0.3), Vec3::ONE),
    }
}

/// Adds the moss of `bed` lying on `host`, which has the vertices of the layers `on` of
/// `model`: those wear its paint in the levels without a surface of moss.
pub fn cover(model: &mut Model, host: &Shell, on: &[usize], bed: &Bed, skins: &Skins) {
    if bed.amount <= 0.0 {
        return;
    }
    let bed = Bed {
        seed: mix64(bed.seed ^ 0x3055),
        ..*bed
    };
    let (shell, height, share) = cushion(host, &bed);
    let moss = skins.get(Skin::Moss);
    for index in on {
        let layer = &mut model.layers[*index];
        let green = moss.mean / layer.paint.mean.max(Vec3::splat(0.01));
        let green = green.min(Vec3::ONE);
        layer.veil = Some(Veil {
            paint: moss.clone(),
            tile: MOSS_TILE,
            share: share.clone(),
            tint: green,
        });
    }
    if shell.tris.is_empty() {
        return;
    }
    let cards = tufts(&shell, &height, &bed);
    let mut layer = Layer::new(
        shell,
        moss,
        Mapping::Relaxed {
            tile: [MOSS_TILE; 2],
        },
    );
    layer.cover = height.iter().map(|h| h / bed.thickness).collect();
    layer.weight = 1.6;
    layer.least = COARSE;
    model.layers.push(layer);
    if cards.is_empty() {
        return;
    }
    let carpet = model.carpet.get_or_insert_with(|| Carpet {
        fringe: (0.75 * bed.thickness).clamp(0.010, 0.026),
        shoots: Vec::new(),
        paint: skins.get(Skin::Tufts),
    });
    // Interleaved, so that a coarser level keeps some of every bed.
    let known = std::mem::take(&mut carpet.shoots);
    let (mut old, mut new) = (known.into_iter(), cards.into_iter());
    loop {
        let next = [old.next(), new.next()];
        if next.iter().all(Option::is_none) {
            break;
        }
        carpet.shoots.extend(next.into_iter().flatten());
    }
}
