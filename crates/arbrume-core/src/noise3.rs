//! Noise in space: gradient noise, its fractal sums and cellular noise of a point in
//! meters or any other unit, hashed with `mix64`, so the same on every platform.

use crate::rng::mix64;
use glam::Vec3;

/// Hash of a lattice point and a seed.
#[must_use]
pub fn hash3(seed: u64, cell: Vec3) -> u64 {
    let [x, y, z] = cell
        .to_array()
        .map(|c| u64::from((c as i32).cast_unsigned()));
    mix64(seed ^ mix64((x << 32 | y).wrapping_add(0x9E37_79B9_7F4A_7C15) ^ mix64(z ^ 0x51_7CC1)))
}

/// A number in `[0, 1)` from bits `shift..shift + 16` of `hash`.
#[must_use]
pub fn bits(hash: u64, shift: u32) -> f32 {
    ((hash >> shift) & 0xFFFF) as f32 / 65536.0
}

/// A vector of `[-1, 1)^3` from the low bits of `hash`.
#[must_use]
pub fn vector(hash: u64) -> Vec3 {
    Vec3::new(bits(hash, 0), bits(hash, 16), bits(hash, 32)) * 2.0 - 1.0
}

/// Gradient noise at `p`, about in `[-1, 1]`, one wave per unit.
#[must_use]
pub fn gradient3(p: Vec3, seed: u64) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let corner = |dx: f32, dy: f32, dz: f32| {
        let d = Vec3::new(dx, dy, dz);
        vector(hash3(seed, cell + d)).dot(f - d)
    };
    let row = |dy: f32, dz: f32| {
        let a = corner(0.0, dy, dz);
        a + (corner(1.0, dy, dz) - a) * w.x
    };
    let face = |dz: f32| {
        let a = row(0.0, dz);
        a + (row(1.0, dz) - a) * w.y
    };
    let a = face(0.0);
    1.5 * (a + (face(1.0) - a) * w.z)
}

/// Fractal sum of `octaves` octaves of [`gradient3`], about in `[-1, 1]`.
#[must_use]
pub fn fbm3(p: Vec3, octaves: u32, seed: u64) -> f32 {
    let (mut sum, mut amplitude, mut total, mut p) = (0.0, 1.0, 0.0, p);
    for octave in 0..octaves {
        sum += amplitude * gradient3(p, seed.wrapping_add(u64::from(octave)));
        total += amplitude;
        amplitude *= 0.5;
        p = p * 2.03 + Vec3::splat(17.3);
    }
    sum / f32::max(total, 1e-6)
}

/// The nearest feature point of a [`cells3`] noise.
#[derive(Debug, Clone, Copy)]
pub struct Cell3 {
    /// Distance to the nearest feature point.
    pub near: f32,
    /// Distance to the border with the next cell.
    pub border: f32,
    /// Hash of the nearest cell.
    pub id: u64,
    /// Offset from the feature point to `p`.
    pub offset: Vec3,
}

/// Cellular noise at `p`: one feature point per unit cell.
#[must_use]
pub fn cells3(p: Vec3, seed: u64) -> Cell3 {
    let base = p.floor();
    let mut nearest = (f32::MAX, 0, Vec3::ZERO);
    let mut found = [Vec3::ZERO; 27];
    for (i, slot) in found.iter_mut().enumerate() {
        let step = Vec3::new((i % 3) as f32, (i / 3 % 3) as f32, (i / 9) as f32) - 1.0;
        let id = hash3(seed, base + step);
        *slot = base + step + 0.5 + 0.42 * vector(id) - p;
        let distance = slot.length_squared();
        if distance < nearest.0 {
            nearest = (distance, id, *slot);
        }
    }
    let border = found
        .iter()
        .filter_map(|q| {
            let axis = (*q - nearest.2).try_normalize()?;
            Some((0.5 * (*q + nearest.2)).dot(axis))
        })
        .fold(f32::MAX, f32::min);
    Cell3 {
        near: nearest.0.sqrt(),
        border,
        id: nearest.1,
        offset: -nearest.2,
    }
}
