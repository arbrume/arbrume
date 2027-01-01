//! Where the second colour of a leaf covers the first
//! ([`Variegation`](arbrume_core::species::Variegation)).

use crate::noise::{smoothstep, tiled};
use arbrume_core::math::DetMath;
use arbrume_core::species::{Foliage, VariegationKind};
use glam::Vec2;

/// Cover in `[0, 1]` of the second colour at the point `q` of the frame of a blade;
/// `across` is its place between the midrib (0) and the edge (-1 or 1).
pub(crate) fn cover(foliage: &Foliage, q: Vec2, across: f32, seed: u64) -> f32 {
    let paint = &foliage.variegation;
    let side = across.abs().min(1.0);
    let wave = tiled(q + Vec2::splat(0.5), [5, 5], seed ^ 0xD1);
    let slope = foliage.venation.angle_deg.to_radians().det_tan();
    // Place along the midrib where the secondary vein through `q` leaves it.
    let foot = q.x - q.y.abs() / slope;
    let amount = paint.amount;
    let cover = match paint.kind {
        VariegationKind::None => return 0.0,
        VariegationKind::Margin => {
            let from = 1.0 - amount + 0.08 * wave;
            smoothstep(from - 0.04, from + 0.04, side)
        }
        VariegationKind::Center => {
            let to = amount + 0.05 * wave;
            1.0 - smoothstep(to - 0.05, to + 0.05, side)
        }
        VariegationKind::Bands => {
            let fine = tiled(Vec2::new(q.x, 0.5 + 0.5 * across), [40, 6], seed ^ 0xD2);
            let phase = q.x * paint.count as f32 + 0.35 * wave + 0.45 * fine;
            stripe(phase, amount)
        }
        VariegationKind::Blotches => {
            let at = Vec2::new(foot + 1.0, 0.5 + 0.5 * across);
            let coarse = tiled(at, [7, 3], seed ^ 0xD3);
            let fine = tiled(at, [28, 9], seed ^ 0xD4);
            // Denser along the midrib, as on Dieffenbachia.
            let level = coarse + 0.6 * fine + 0.7 * (0.5 - side);
            let from = 1.0 - 2.0 * amount;
            smoothstep(0.7 * from - 0.08, 0.7 * from + 0.08, level)
        }
        VariegationKind::Feathered => {
            let veins = foliage.venation.veins.max(1) as f32;
            let body = smoothstep(0.02, 0.1, side) * (1.0 - smoothstep(0.75, 0.95, side));
            stripe(
                foot * veins / 0.82 + 0.12 * wave,
                amount * (1.0 - 0.5 * side),
            ) * body
        }
    };
    cover * paint.strength
}

/// A stripe over the share `amount` of each period of `phase`, its edges soft.
fn stripe(phase: f32, amount: f32) -> f32 {
    let place = phase - phase.floor();
    let from_middle = 2.0 * (place - 0.5).abs();
    1.0 - smoothstep(amount - 0.12, amount + 0.12, from_middle)
}

#[cfg(test)]
mod tests {
    use super::cover;
    use arbrume_core::species::{Foliage, VariegationKind};
    use glam::Vec2;

    /// Mean cover over a rectangular blade, and at its edge and midrib.
    fn mean(kind: VariegationKind) -> [f32; 3] {
        let mut foliage = Foliage::default();
        foliage.variegation.kind = kind;
        foliage.variegation.amount = 0.3;
        let at = |t: f32, across: f32| cover(&foliage, Vec2::new(t, 0.25 * across), across, 3);
        let mut all = 0.0;
        for i in 0..2500 {
            let (x, y) = ((i % 50) as f32 / 50.0, (i / 50) as f32 / 25.0 - 1.0);
            all += at(x, y) / 2500.0;
        }
        [all, at(0.5, 0.99), at(0.5, 0.0)]
    }

    #[test]
    fn each_pattern_covers_a_part_of_the_blade() {
        assert!(mean(VariegationKind::None)[0] < 1e-6);
        for kind in [
            VariegationKind::Margin,
            VariegationKind::Center,
            VariegationKind::Bands,
            VariegationKind::Blotches,
            VariegationKind::Feathered,
        ] {
            let [all, ..] = mean(kind);
            assert!((0.08..0.55).contains(&all), "{kind:?} covers {all}");
        }
    }

    #[test]
    fn borders_and_stripes_are_where_they_should_be() {
        let [_, edge, midrib] = mean(VariegationKind::Margin);
        assert!(edge > 0.9 && midrib < 0.1);
        let [_, edge, midrib] = mean(VariegationKind::Center);
        assert!(edge < 0.1 && midrib > 0.9);
    }
}
