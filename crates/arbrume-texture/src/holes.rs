//! Holes and splits of a blade between its secondary veins
//! ([`Fenestration`](arbrume_core::species::Fenestration)).
//!
//! In Monstera a patch of cells dies half-way between two lateral veins while the leaf is
//! small, and the growth of the blade stretches the pinhole along the veins (Gunawardena et
//! al. 2005). Each field between two neighbouring veins of one side therefore gets at most
//! one hole beside the midrib and one split that opens into the margin, both along the line
//! half-way between the two veins. A cut is a capsule whose radius grows from one end to the
//! other. The last fields before the tip stay whole, as on the leaves of the plant.

use crate::noise::random;
use crate::venation::Blade;
use arbrume_core::math::DetMath;
use arbrume_core::species::Foliage;
use glam::Vec2;

/// Fields end this far from the base and the tip of the blade.
const FIELDS: [f32; 2] = [0.1, 0.86];

/// A capsule cut out of a blade, in the frame of the blade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cut {
    ends: [Vec2; 2],
    radii: [f32; 2],
}

impl Cut {
    /// Distance from `q` to the cut: negative inside it.
    pub fn outside(&self, q: Vec2) -> f32 {
        let [a, b] = self.ends;
        let along = b - a;
        let f = ((q - a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
        q.distance(a + along * f) - (self.radii[0] + (self.radii[1] - self.radii[0]) * f)
    }
}

/// The holes and splits of `blade`.
pub(crate) fn cuts(blade: &Blade, foliage: &Foliage, seed: u64) -> Vec<Cut> {
    let rule = &foliage.fenestration;
    if rule.splits <= 0.0 && rule.holes <= 0.0 {
        return Vec::new();
    }
    let slope = foliage.venation.angle_deg.to_radians().det_tan();
    let mut cuts = Vec::new();
    for (side, sign) in [1.0_f32, -1.0].into_iter().enumerate() {
        let ends = blade.vein_ends(side);
        for (index, pair) in ends.windows(2).enumerate() {
            let middle = f32::midpoint(pair[0], pair[1]);
            if !(FIELDS[0]..FIELDS[1]).contains(&middle) {
                continue;
            }
            let draw = |salt: u64| random(seed, index as u32, side as u32, salt);
            // The line half-way between the veins, from the midrib to the margin.
            let edge = Vec2::new(middle, sign * blade.smooth(middle));
            let foot = Vec2::new((middle - edge.y.abs() / slope).max(0.03), 0.0);
            let line = |f: f32| foot + (edge - foot) * f;
            let (sin, _) = foliage.venation.angle_deg.to_radians().det_sin_cos();
            let room = (pair[1] - pair[0]) * sin;
            let radius = 0.5 * rule.width * room * (0.75 + 0.5 * draw(0xC1));
            let mut start = 1.0;
            if draw(0xC2) < rule.splits {
                start = 1.0 - rule.split_depth * (0.8 + 0.3 * draw(0xC3));
                cuts.push(Cut {
                    ends: [line(start), line(1.25)],
                    radii: [0.8 * radius, 1.25 * radius],
                });
            }
            if draw(0xC4) < rule.holes {
                let near = 0.14 + 0.06 * draw(0xC5);
                let far = (near + 0.18 + 0.1 * draw(0xC6)).min(start - 0.2);
                if far > near {
                    cuts.push(Cut {
                        ends: [line(near), line(far)],
                        radii: [0.45 * radius, 0.75 * radius],
                    });
                }
            }
        }
    }
    cuts
}

#[cfg(test)]
mod tests {
    use crate::venation::Blade;
    use arbrume_core::species::Species;
    use glam::Vec2;

    fn share_inside(extra: &str) -> f32 {
        let text = format!(
            "[foliage]\nwidth_ratio = 0.9\nshape = \"cordate\"\nvenation = {{ veins = 7 }}\n{extra}"
        );
        let foliage = Species::from_toml_str(&text).unwrap().foliage;
        let (blade, _) = Blade::new(&foliage, 5);
        let points = (0..10_000).map(|i| {
            let (x, y) = (i % 100, i / 100);
            Vec2::new(x as f32 / 100.0, 0.9 * (y as f32 / 100.0 - 0.5))
        });
        points.filter(|&q| blade.inside(q) > 0.0).count() as f32 / 10_000.0
    }

    #[test]
    fn holes_and_splits_take_area_from_the_blade() {
        let whole = share_inside("");
        let holes = share_inside("fenestration = { holes = 1.0 }");
        let both = share_inside("fenestration = { holes = 1.0, splits = 1.0 }");
        assert!(holes < whole, "{holes} against {whole}");
        assert!(both < holes, "{both} against {holes}");
        assert!(both > 0.4 * whole, "too little is left: {both} of {whole}");
    }

    #[test]
    fn a_sinus_opens_the_base_only() {
        let whole = share_inside("");
        let heart = share_inside("[foliage.blade]\nattachment = 0.2\nsinus_deg = 50.0");
        assert!(heart < whole && heart > 0.85 * whole, "{heart} of {whole}");
    }
}
