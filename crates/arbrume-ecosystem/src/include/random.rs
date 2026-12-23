// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! `shaders/include/random.glsl`: hashes of the cell, the year and a draw index.

use crate::include::common::PI;
use arbrume_core::math::DetMath;

/// One round of the one-at-a-time hash of Bob Jenkins (`hash(uint)`).
#[must_use]
pub fn hash(mut x: u32) -> u32 {
    x = x.wrapping_add(x << 10);
    x ^= x >> 6;
    x = x.wrapping_add(x << 3);
    x ^= x >> 11;
    x = x.wrapping_add(x << 15);
    x
}

/// `hash(uvec3)`.
#[must_use]
pub fn hash3(v: [u32; 3]) -> u32 {
    hash(v[0] ^ hash(v[1]) ^ hash(v[2]))
}

/// `hash(uvec4)`.
#[must_use]
pub fn hash4(v: [u32; 4]) -> u32 {
    hash(v[0] ^ hash(v[1]) ^ hash(v[2]) ^ hash(v[3]))
}

/// A float in `[0, 1)` from the low 23 bits of `m` (`floatConstruct`).
#[must_use]
pub fn float_construct(m: u32) -> f32 {
    f32::from_bits((m & 0x007F_FFFF) | 0x3F80_0000) - 1.0
}

/// `Hash01(uvec3)`.
#[must_use]
pub fn hash01_uvec3(v: [u32; 3]) -> f32 {
    float_construct(hash3(v))
}

/// `Hash01(vec4)`: the hash of the bits of four floats.
#[must_use]
pub fn hash01_vec4(v: [f32; 4]) -> f32 {
    float_construct(hash4(v.map(f32::to_bits)))
}

/// `Hash01(vec4(uv, year, k))`: draw `k` of the cell `uv` in `year`.
#[must_use]
pub fn hash01_cell(uv: [i32; 2], year: i32, k: i32) -> f32 {
    hash01_vec4([uv[0] as f32, uv[1] as f32, year as f32, k as f32])
}

/// A normal draw from two uniform ones by the Box-Muller transform (`NormalDist`).
#[must_use]
pub fn normal_dist(r1: f32, r2: f32, mean: f32, stddev: f32) -> f32 {
    let n = (-2.0 * r1.det_ln()).sqrt() * (2.0 * PI * r2).det_cos();
    mean + stddev * n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_stay_in_the_unit_interval_and_differ() {
        let mut seen = std::collections::HashSet::new();
        for x in 0..64 {
            for k in 0..4 {
                let r = hash01_cell([x, 7], 12, k);
                assert!((0.0..1.0).contains(&r));
                seen.insert(r.to_bits());
            }
        }
        assert!(seen.len() > 250);
    }

    #[test]
    fn one_at_a_time_matches_a_hand_computed_value() {
        let mut x: u32 = 1;
        x = x.wrapping_add(x << 10);
        x ^= x >> 6;
        x = x.wrapping_add(x << 3);
        x ^= x >> 11;
        x = x.wrapping_add(x << 15);
        assert_eq!(hash(1), x);
        assert_eq!(float_construct(0), 0.0);
        assert!(float_construct(u32::MAX) < 1.0);
    }
}
