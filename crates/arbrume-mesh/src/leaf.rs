//! Leaf template: the geometry of one leaf of a species, built once per mesh and then
//! instanced at every organ site.
//!
//! The template lives in the frame of an organ site: `x` along the leaf from its base to
//! its tip, `y` across it, `z` towards its upper side. The unit is the leaf length: the
//! petiole runs from `x = 0` to `x = petiole_length` and the blade (or the rachis and
//! leaflets of a compound leaf) over the next unit.
//!
//! An **outline** leaf is a strip of triangles on both sides of the midrib, bounded by the
//! outline `Foliage::blade_width`. Each half is raised about the midrib by the fold angle
//! and the midrib bends along a circular arc by the curvature angle. Normals are those of
//! the folded, bent surface and are shared along the midrib, so the fold shades as a
//! smooth crease. A blade of `n` segments has `3 n - 1` vertices and `4 (n - 1)`
//! triangles. A species that asks for one segment gets a single flat triangle, widest at
//! its base: a needle.
//!
//! Detail below the tolerance is left out: the stalk of a simple leaf when it is thinner
//! than the tolerance, and the fold and bend of a blade of two segments when both stay
//! within the tolerance, which leaves a flat diamond of two triangles laid along the chord
//! of the bent midrib, so that its tip stays in place. A pinnately **compound** leaf is `2 pairs + 1` such blades on a straight
//! rachis: each leaflet has the length `1 / (1 + pairs / 2)`, the last pair sits at the
//! base of the terminal leaflet and the others are evenly spaced below it. The petiole
//! and the rachis are one thin triangle.
//!
//! A **card** leaf is a rectangle over the same extent, for an alpha-masked texture:
//! flat along that chord when the fold and bend stay within the tolerance (two triangles),
//! otherwise folded and bent like a blade, in one segment fewer than the blade would
//! have, which gives it the same triangle count. The card of a spray (`margin.kind = "spray"`)
//! without a fold is bent as a strip of two triangles per segment. Both kinds have texture coordinates
//! over that rectangle (`arbrume_core::species::LeafLayout`), `v` from base to tip, so a
//! leaf texture fits either.
//!
//! Triangles are counter-clockwise seen from the upper side; the leaf material is
//! double-sided.

use crate::ripple::Ripple;
use arbrume_core::math::DetMath;
use arbrume_core::species::{BladeShape, Foliage, LeafGeometry, MarginKind};
use glam::{Vec2, Vec3};
use std::f32::consts::PI;

/// Half-width of the petiole at the stem, as a fraction of the leaf length.
const STALK_HALF_WIDTH: f32 = 0.02;

/// Geometry of one leaf in the frame of its organ site, for a leaf of length 1.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LeafTemplate {
    /// Vertex positions.
    pub positions: Vec<Vec3>,
    /// Unit vertex normals.
    pub normals: Vec<Vec3>,
    /// Texture coordinates.
    pub uvs: Vec<[f32; 2]>,
    /// Factor on the vertex colour of an instance, per vertex: 1 for a single leaf;
    /// the shade of each leaf and the colour of the stem for a twig.
    pub tints: Vec<[f32; 3]>,
    /// Triangle list.
    pub indices: Vec<u32>,
}

/// Where the parts of a leaf go, in leaf lengths.
#[derive(Debug, Clone, Copy)]
struct Layout {
    /// Length of the petiole.
    petiole: f32,
    /// Length of the rachis of a compound leaf, 0 for a simple leaf.
    rachis: f32,
    /// Length of a blade: 1 for a simple leaf, less for a leaflet.
    blade: f32,
    /// Half of the extent of the leaf across its axis.
    half_width: f32,
}

impl Layout {
    fn new(foliage: &Foliage) -> Self {
        let layout = foliage.leaf_layout();
        Self {
            petiole: layout.petiole,
            rachis: layout.rachis,
            blade: layout.blade,
            half_width: layout.half_width,
        }
    }

    /// Texture coordinates of the flat point `(x, y)` of the leaf.
    fn uv(&self, flat: Vec2) -> [f32; 2] {
        [
            0.5 + 0.5 * flat.y / self.half_width,
            flat.x / (self.petiole + 1.0),
        ]
    }
}

/// Position, rotation about `z` and size of one blade in the leaf.
#[derive(Debug, Clone, Copy)]
struct Placement {
    origin: f32,
    sin: f32,
    cos: f32,
    scale: f32,
}

impl Placement {
    fn new(origin: f32, angle: f32, scale: f32) -> Self {
        let (sin, cos) = angle.det_sin_cos();
        Self {
            origin,
            sin,
            cos,
            scale,
        }
    }

    /// Rotates a blade-local vector into the leaf frame.
    fn turn(&self, v: Vec3) -> Vec3 {
        Vec3::new(
            v.x * self.cos - v.y * self.sin,
            v.x * self.sin + v.y * self.cos,
            v.z,
        )
    }
}

/// Point and upward normal of the midrib at the relative position `t`, for a midrib of
/// length 1 bending by `bend` radians along a circular arc towards `-z`.
pub(crate) fn midrib(t: f32, bend: f32) -> (Vec3, Vec3) {
    if bend.abs() < 1e-3 {
        return (Vec3::new(t, 0.0, 0.0), Vec3::Z);
    }
    let (sin, cos) = (bend * t).det_sin_cos();
    (
        Vec3::new(sin / bend, 0.0, (cos - 1.0) / bend),
        Vec3::new(sin, 0.0, cos),
    )
}

/// Factor by which a blade of `segments` segments is widened so that its polygon has the
/// area of the smooth outline (`Foliage::outline_fill`).
fn outline_fill(foliage: &Foliage, segments: u32) -> f32 {
    foliage.outline_fill(segments)
}

struct Builder<'a> {
    foliage: &'a Foliage,
    layout: Layout,
    segments: u32,
    /// Widening of the blades that preserves their area.
    fill: f32,
    /// Factor on the width of the blades or of the card, which leaves their texture
    /// coordinates as they are. The fold, twist and undulation are applied to the wide blade.
    widening: f32,
    /// Draw a blade of two segments as a flat diamond.
    flat: bool,
    /// Draw a card as a flat rectangle.
    flat_card: bool,
    /// Draw the petiole and rachis.
    stalked: bool,
    /// Twist and undulation of the blades.
    ripple: Ripple,
    template: LeafTemplate,
}

impl Builder<'_> {
    /// Adds a vertex given in the frame of a blade; `flat` is its position before the
    /// blade was folded and bent. Returns its index.
    fn vertex(&mut self, place: &Placement, local: Vec3, normal: Vec3, flat: Vec2) -> u32 {
        let shift = Vec3::new(place.origin, 0.0, 0.0);
        let flat = place.turn(flat.extend(0.0)) * place.scale + shift;
        let template = &mut self.template;
        template
            .positions
            .push(place.turn(local) * place.scale + shift);
        template.normals.push(place.turn(normal));
        template.uvs.push(self.layout.uv(flat.truncate()));
        (template.positions.len() - 1) as u32
    }

    /// Adds a blade of one segment: a flat triangle, widest at its base.
    fn needle(&mut self, place: &Placement) {
        let half = 0.5 * self.foliage.width_ratio * self.fill;
        let side = Vec2::new(0.0, half);
        let wide = side * self.widening;
        let right = self.vertex(place, (-wide).extend(0.0), Vec3::Z, -side);
        let tip = self.vertex(place, Vec3::X, Vec3::Z, Vec2::X);
        let left = self.vertex(place, wide.extend(0.0), Vec3::Z, side);
        self.template.indices.extend([right, tip, left]);
    }

    /// Tip and upward normal of a flat blade: the chord of the bent midrib.
    fn chord(&self) -> (Vec3, Vec3) {
        let (tip, _) = midrib(1.0, self.foliage.curvature_deg.to_radians());
        (tip, tip.cross(Vec3::Y).normalize_or(Vec3::Z))
    }

    /// Adds a blade of two segments drawn flat along its chord: two triangles.
    fn diamond(&mut self, place: &Placement) {
        let (chord, up) = self.chord();
        let width = 0.5 * self.foliage.width_ratio * self.fill * self.foliage.blade_width(0.5);
        let side = Vec2::new(0.5, width);
        let (middle, across) = (0.5 * chord, Vec3::Y * (width * self.widening));
        let mirrored = side * Vec2::new(1.0, -1.0);
        let base = self.vertex(place, Vec3::ZERO, up, Vec2::ZERO);
        let right = self.vertex(place, middle - across, up, mirrored);
        let tip = self.vertex(place, chord, up, Vec2::X);
        let left = self.vertex(place, middle + across, up, side);
        self.template
            .indices
            .extend([base, right, tip, base, tip, left]);
    }

    /// Adds one folded, bent blade.
    fn blade(&mut self, place: &Placement) {
        if self.segments < 2 {
            return self.needle(place);
        }
        if self.flat {
            return self.diamond(place);
        }
        let foliage = self.foliage;
        let bend = foliage.curvature_deg.to_radians();
        let (fold_sin, fold_cos) = foliage.fold_deg.to_radians().det_sin_cos();
        let half = 0.5 * foliage.width_ratio * self.fill;
        let segments = self.segments;
        let base = self.vertex(place, Vec3::ZERO, Vec3::Z, Vec2::ZERO);
        let first = base + 1;
        for station in 1..segments {
            let t = station as f32 / segments as f32;
            let (point, up) = midrib(t, bend);
            let width = half * foliage.blade_width(t);
            let wide = width * self.widening;
            let rise = up * (wide * fold_sin);
            let reach = Vec3::Y * (wide * fold_cos);
            let tilt = Vec3::Y * fold_sin;
            let midrib = (point, up);
            let (left, left_normal) =
                self.ripple
                    .apply(t, midrib, (point + reach + rise, up * fold_cos - tilt), 1.0);
            self.vertex(place, left, left_normal, Vec2::new(t, width));
            let (mid, mid_normal) = self.ripple.apply(t, midrib, (point, up), 0.0);
            self.vertex(place, mid, mid_normal, Vec2::new(t, 0.0));
            let (right, right_normal) = self.ripple.apply(
                t,
                midrib,
                (point - reach + rise, up * fold_cos + tilt),
                -1.0,
            );
            self.vertex(place, right, right_normal, Vec2::new(t, -width));
        }
        let (point, up) = midrib(1.0, bend);
        let tip = self.vertex(place, point, up, Vec2::X);
        let last = first + 3 * (segments - 2);
        let indices = &mut self.template.indices;
        indices.extend([base, first + 1, first, base, first + 2, first + 1]);
        for station in 0..segments - 2 {
            let (left, next) = (first + 3 * station, first + 3 * station + 3);
            let (mid, right) = (left + 1, left + 2);
            indices.extend([mid, next + 1, next, mid, next, left]);
            indices.extend([right, next + 2, next + 1, right, next + 1, mid]);
        }
        indices.extend([last + 1, tip, last, last + 2, tip, last + 1]);
    }

    /// Adds the triangle of the petiole and rachis, from the stem to `end`.
    fn stalk(&mut self, end: f32) {
        let whole = Placement::new(0.0, 0.0, 1.0);
        let side = Vec2::new(0.0, STALK_HALF_WIDTH);
        let right = self.vertex(&whole, (-side).extend(0.0), Vec3::Z, -side);
        let tip = self.vertex(&whole, Vec3::X * end, Vec3::Z, Vec2::X * end);
        let left = self.vertex(&whole, side.extend(0.0), Vec3::Z, side);
        self.template.indices.extend([right, tip, left]);
    }

    /// Adds the blades of a simple or compound leaf and its stalk.
    fn outline(&mut self) {
        let layout = self.layout;
        let end = layout.petiole + layout.rachis;
        if end > 0.0 && self.stalked {
            self.stalk(end);
        }
        let pairs = self.foliage.leaflet_pairs;
        let angle = self.foliage.leaflet_angle_deg.to_radians();
        for pair in 1..=pairs {
            let origin = layout.petiole + layout.rachis * pair as f32 / pairs as f32;
            self.blade(&Placement::new(origin, angle, layout.blade));
            self.blade(&Placement::new(origin, -angle, layout.blade));
        }
        self.blade(&Placement::new(end, 0.0, layout.blade));
    }

    /// Adds the rectangle of a card leaf: flat, or folded and bent like a blade.
    fn card(&mut self) {
        if self.flat_card {
            let whole = Placement::new(0.0, 0.0, 1.0);
            let (length, half) = (self.layout.petiole + 1.0, self.layout.half_width);
            let (chord, up) = self.chord();
            let corners = [[0.0, -half], [length, -half], [length, half], [0.0, half]];
            for corner in corners {
                let flat = Vec2::from(corner);
                let across = Vec3::Y * (flat.y * self.widening);
                self.vertex(&whole, chord * flat.x + across, up, flat);
            }
            self.template.indices.extend([0, 1, 2, 0, 2, 3]);
        } else {
            self.folded_card();
        }
    }

    /// Adds a card bent along its axis by `bend`, flat across: two triangles in each of `spans`.
    fn bent_strip(&mut self, whole: &Placement, half: f32, spans: u32, bend: f32) {
        for station in 0..=spans {
            let t = station as f32 / spans as f32;
            let (point, up) = midrib(t, bend);
            for side in [-half, half] {
                let across = Vec3::Y * (side * self.widening);
                self.vertex(whole, point + across, up, Vec2::new(t, side));
            }
        }
        for low in (0..2 * spans).step_by(2) {
            let indices = &mut self.template.indices;
            indices.extend([low, low + 2, low + 3, low, low + 3, low + 1]);
        }
    }

    /// Adds a card folded about its axis by the fold angle and bent along it by the
    /// curvature angle, in `segments - 1` segments of three vertices across.
    fn folded_card(&mut self) {
        let foliage = self.foliage;
        let length = self.layout.petiole + 1.0;
        let whole = Placement::new(0.0, 0.0, length);
        let bend = foliage.curvature_deg.to_radians();
        let (fold_sin, fold_cos) = foliage.fold_deg.to_radians().det_sin_cos();
        let half = self.layout.half_width / length;
        let wide = half * self.widening;
        let spans = self.segments.saturating_sub(1).max(1);
        if foliage.margin.kind == MarginKind::Spray && foliage.fold_deg <= 0.0 {
            return self.bent_strip(&whole, half, spans, bend);
        }
        for station in 0..=spans {
            let t = station as f32 / spans as f32;
            let (point, up) = midrib(t, bend);
            let rise = up * (wide * fold_sin);
            let reach = Vec3::Y * (wide * fold_cos);
            let tilt = Vec3::Y * fold_sin;
            let midrib = (point, up);
            let (left, normal_left) =
                self.ripple
                    .apply(t, midrib, (point + reach + rise, up * fold_cos - tilt), 1.0);
            self.vertex(&whole, left, normal_left, Vec2::new(t, half));
            let (mid, mid_normal) = self.ripple.apply(t, midrib, (point, up), 0.0);
            self.vertex(&whole, mid, mid_normal, Vec2::new(t, 0.0));
            let (right, normal_right) = self.ripple.apply(
                t,
                midrib,
                (point - reach + rise, up * fold_cos + tilt),
                -1.0,
            );
            self.vertex(&whole, right, normal_right, Vec2::new(t, -half));
        }
        let indices = &mut self.template.indices;
        for span in 0..spans {
            let (left, next) = (3 * span, 3 * span + 3);
            let (mid, right) = (left + 1, left + 2);
            indices.extend([mid, next + 1, next, mid, next, left]);
            indices.extend([right, next + 2, next + 1, right, next + 1, mid]);
        }
    }
}

impl LeafTemplate {
    /// [`Self::widened`] by nothing.
    #[cfg(test)]
    pub(crate) fn new(foliage: &Foliage, tolerance: f32) -> Self {
        Self::widened(foliage, tolerance, 1.0)
    }

    /// Template of the leaves of `foliage`, with blades `widening` times as wide in as many
    /// triangles.
    ///
    /// The outline of a blade of width `w` cut into `n` segments deviates from the smooth
    /// outline by about `w pi^2 / (16 n^2)`, so a blade gets
    /// `n = pi sqrt(w / (16 tolerance))` segments, at least 2 and at most
    /// `Foliage::segments`. Whatever `n`, the polygon is widened so that its area is that
    /// of the smooth outline: a coarse leaf covers as much as a fine one. With
    /// `Foliage::segments` at 1 every blade is one triangle.
    pub(crate) fn widened(foliage: &Foliage, tolerance: f32, widening: f32) -> Self {
        if foliage.shape == BladeShape::Pad {
            let mut pad = crate::pad::template(foliage, tolerance);
            pad.positions.iter_mut().for_each(|p| p.y *= widening);
            return pad;
        }
        if foliage.geometry == LeafGeometry::Ribbon {
            return crate::ribbon::template(foliage, tolerance, widening, 1.0);
        }
        if foliage.fleshy() {
            let mut body = crate::fleshy::template(foliage, tolerance, widening);
            crate::hinge::attach(&mut body, foliage, tolerance);
            body.tint_along(foliage);
            return body;
        }
        let layout = Layout::new(foliage);
        let width = foliage.length * foliage.width_ratio * layout.blade;
        let ripple = Ripple::new(foliage);
        let bend = foliage.curvature_deg.to_radians();
        let rippled = ripple.segments(foliage.length * layout.blade, width, bend, tolerance);
        let ideal = (PI * (width / (16.0 * tolerance)).sqrt()).ceil() as u32;
        let most = foliage.segments.max(1);
        let segments = ideal.max(rippled).clamp(most.min(2), most);
        let mut rise = 0.5 * width * foliage.fold_deg.to_radians().det_sin();
        if !ripple.is_flat() {
            rise = rise.max(width);
        }
        let sag = foliage.length * layout.blade * foliage.curvature_deg.to_radians().abs() / 8.0;
        let stalk_width = 2.0 * STALK_HALF_WIDTH * foliage.length;
        let mut builder = Builder {
            foliage,
            layout,
            segments,
            fill: outline_fill(foliage, segments),
            widening,
            flat: segments == 2 && rise.max(sag) < tolerance,
            flat_card: segments <= 2 && rise < tolerance || rise.max(sag) < tolerance,
            stalked: foliage.leaflet_pairs > 0 || stalk_width >= tolerance,
            ripple,
            template: Self::default(),
        };
        if foliage.uses_cards() {
            builder.card();
        } else {
            builder.outline();
        }
        let mut template = builder.template;
        if foliage.blade.stalk_apart() {
            crate::hinge::attach(&mut template, foliage, tolerance);
        }
        template.tint_along(foliage);
        template
    }

    /// Sets the tints from the shade of the base and the tint of the tip of `foliage`, `v`
    /// of the texture coordinates running from the stem to the tip.
    pub(crate) fn tint_along(&mut self, foliage: &Foliage) {
        self.tints.clear();
        let tints = self.uvs.iter().map(|uv| foliage.tint_along(uv[1]));
        self.tints.extend(tints);
    }

    /// Surface area of the template, in squared leaf lengths.
    #[cfg(test)]
    pub(crate) fn area(&self) -> f32 {
        let corner = |index: u32| self.positions[index as usize];
        let (triangles, _) = self.indices.as_chunks::<3>();
        triangles
            .iter()
            .map(|t| {
                0.5 * (corner(t[1]) - corner(t[0]))
                    .cross(corner(t[2]) - corner(t[0]))
                    .length()
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::LeafTemplate;
    use arbrume_core::species::{Foliage, Species};
    use glam::Vec3;

    fn foliage(toml: &str) -> Foliage {
        Species::from_toml_str(&format!("[foliage]\n{toml}"))
            .unwrap()
            .foliage
    }

    fn check(template: &LeafTemplate) {
        let count = template.positions.len();
        assert_eq!(template.normals.len(), count);
        assert_eq!(template.uvs.len(), count);
        assert_eq!(template.tints.len(), count);
        assert_eq!(template.indices.len() % 3, 0);
        let mut used = vec![false; count];
        for triangle in template.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|index| template.positions[index as usize]);
            let face = (b - a).cross(c - a);
            assert!(face.length() > 1e-7, "degenerate triangle {triangle:?}");
            for &index in triangle {
                used[index as usize] = true;
                let normal = template.normals[index as usize];
                assert!((normal.length() - 1.0).abs() < 1e-5);
                assert!(
                    normal.dot(face) > 0.0,
                    "triangle faces away from its normals"
                );
            }
        }
        assert!(used.iter().all(|&used| used));
        let in_unit = |uv: &[f32; 2]| uv.iter().all(|c| (-1e-5..=1.0 + 1e-5).contains(c));
        assert!(template.uvs.iter().all(in_unit));
    }

    #[test]
    fn widening_a_twisted_blade_widens_its_surface() {
        let blade = "shape = \"strap\"\nsegments = 6\nwidth_ratio = 0.02\npetiole_length = 0.0\ncurvature_deg = 30.0";
        for (extra, tolerance) in [
            ("", 1e-6),
            ("twist_deg = 160.0", 1e-6),
            ("twist_deg = 160.0", 0.01),
        ] {
            let foliage = foliage(&format!("{blade}\n{extra}"));
            let narrow = LeafTemplate::new(&foliage, tolerance);
            let wide = LeafTemplate::widened(&foliage, tolerance, 3.0);
            assert_eq!(wide.uvs, narrow.uvs);
            assert_eq!(wide.indices, narrow.indices);
            let gain = wide.area() / narrow.area();
            assert!((gain - 3.0).abs() < 0.15, "{extra} {tolerance}: {gain}");
        }
    }

    #[test]
    fn simple_blade_has_the_documented_counts() {
        for segments in 2..=8 {
            let foliage = foliage(&format!("segments = {segments}\npetiole_length = 0.0"));
            let template = LeafTemplate::new(&foliage, 1e-6);
            assert_eq!(template.positions.len(), 3 * segments - 1);
            assert_eq!(template.indices.len(), 3 * 4 * (segments - 1));
            check(&template);
        }
    }

    #[test]
    fn every_shape_and_layout_is_well_formed() {
        let shapes = ["elliptic", "ovate", "obovate", "lanceolate", "needle"];
        for shape in shapes {
            for extra in [
                "",
                "fold_deg = 0.0\ncurvature_deg = 0.0",
                "curvature_deg = -90.0\nfold_deg = 60.0",
                "leaflet_pairs = 3\nsegments = 2",
                "leaflet_pairs = 1\npetiole_length = 0.0",
            ] {
                let foliage = foliage(&format!("shape = \"{shape}\"\n{extra}"));
                check(&LeafTemplate::new(&foliage, 1e-6));
            }
        }
    }

    #[test]
    fn flat_elliptic_blade_approaches_the_area_of_its_ellipse() {
        let text = "shape = \"elliptic\"\nsegments = 16\nfold_deg = 0.0\ncurvature_deg = 0.0\n\
                    petiole_length = 0.0\nwidth_ratio = 0.5";
        let template = LeafTemplate::new(&foliage(text), 1e-7);
        let ellipse = std::f32::consts::PI * 0.5 * 0.25;
        assert!((template.area() - ellipse).abs() < 0.03 * ellipse);
    }

    #[test]
    fn leaf_spans_its_length_and_droops() {
        let template = LeafTemplate::new(&foliage("petiole_length = 0.2"), 1e-6);
        let tip = template
            .positions
            .iter()
            .copied()
            .fold(Vec3::ZERO, |far, p| if p.x > far.x { p } else { far });
        assert!(tip.x > 1.1 && tip.x <= 1.2 + 1e-5);
        assert!(tip.z < -0.1, "positive curvature bends the blade down");
        assert!(
            template.positions.iter().any(|p| p.z > 0.01),
            "fold raises the margins"
        );
    }

    #[test]
    fn coarse_tolerance_uses_fewer_segments() {
        let plain = foliage("segments = 6");
        let fine = LeafTemplate::new(&plain, 1e-5);
        let coarse = LeafTemplate::new(&plain, 0.05);
        assert!(coarse.indices.len() < fine.indices.len());
        assert_eq!(coarse.indices.len(), 3 * 2);
        check(&coarse);
        let folded = foliage(
            "segments = 6
fold_deg = 40.0",
        );
        let middling = LeafTemplate::new(&folded, 0.008);
        assert_eq!(middling.indices.len(), 3 * 4);
    }

    #[test]
    fn a_flat_blade_keeps_the_tip_of_the_bent_one() {
        for extra in ["", "\ngeometry = \"card\""] {
            let text = format!("segments = 6\npetiole_length = 0.0\ncurvature_deg = 80.0{extra}");
            let foliage = foliage(&text);
            let flat = LeafTemplate::new(&foliage, 1.0);
            check(&flat);
            assert_eq!(flat.indices.len(), 3 * 2);
            let (tip, _) = super::midrib(1.0, 80.0_f32.to_radians());
            let far = flat.positions.iter().map(|p| p.x).fold(0.0, f32::max);
            let low = flat.positions.iter().map(|p| p.z).fold(0.0, f32::min);
            assert!((far - tip.x).abs() < 1e-5 && (low - tip.z).abs() < 1e-5);
        }
    }

    #[test]
    fn one_segment_is_a_single_triangle_of_the_outline_area() {
        let text = "shape = \"needle\"\nsegments = 1\npetiole_length = 0.0\nwidth_ratio = 0.1";
        let needle = LeafTemplate::new(&foliage(text), 1e-6);
        assert_eq!((needle.positions.len(), needle.indices.len()), (3, 3));
        check(&needle);
        let fine = text.replace("segments = 1", "segments = 16");
        let fine = LeafTemplate::new(&foliage(&fine), 1e-7);
        assert!((needle.area() / fine.area() - 1.0).abs() < 0.05);
    }

    #[test]
    fn card_is_one_flat_rectangle() {
        let text = "geometry = \"card\"
fold_deg = 0.0
curvature_deg = 0.0";
        let template = LeafTemplate::new(&foliage(text), 1e-6);
        assert_eq!((template.positions.len(), template.indices.len()), (4, 6));
        check(&template);
        assert!(template.positions.iter().all(|p| p.z == 0.0));
    }

    #[test]
    fn bent_spray_is_a_strip_of_two_triangles_per_segment() {
        let text = "geometry = \"card\"
segments = 3
fold_deg = 0.0
curvature_deg = 80.0
margin = { kind = \"spray\" }";
        let template = LeafTemplate::new(&foliage(text), 1e-6);
        assert_eq!((template.positions.len(), template.indices.len()), (6, 12));
        check(&template);
        let tip = template.positions[5];
        assert!(tip.z < -0.1, "the tip bends down");
    }

    #[test]
    fn folded_card_has_the_triangles_of_the_outline_blade() {
        for segments in 2..=6 {
            let text = format!(
                "segments = {segments}
petiole_length = 0.1"
            );
            let outline = LeafTemplate::new(&foliage(&text), 1e-6);
            let text = format!(
                "{text}
geometry = \"card\""
            );
            let card = LeafTemplate::new(&foliage(&text), 1e-6);
            check(&card);
            assert_eq!(
                card.indices.len(),
                outline.indices.len() - 3,
                "outline has a stalk"
            );
            assert!(
                card.positions.iter().any(|p| p.z > 0.01),
                "the fold raises the edges"
            );
            let reach = card.positions.iter().map(|p| p.x).fold(0.0, f32::max);
            assert!(reach > 1.0 && reach < 1.2, "{reach}");
        }
    }
}
