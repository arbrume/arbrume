//! Foliage layer: the leaves the mesher instances at organ sites.
//!
//! Where leaves sit around an axis is the phyllotaxis of the architecture layer; this
//! layer describes the leaf itself: its size, the outline of its blade
//! ([`BladeShape`]), how the blade is folded and curved, its petiole, whether it is
//! compound, and how much leaves differ from one another, and what its procedural
//! texture looks like (`venation`, `margin`, see the `leaf_texture` module). All
//! defaults are starting points for tuning, not measured values.

use super::blade::{BladeForm, Fenestration, Variegation};
use super::leaf_texture::{Margin, Venation, validate_texture};
use super::{SpeciesError, check_color, check_range};
use crate::curve::Curve;
use crate::math::DetMath;
use serde::{Deserialize, Serialize};

/// Largest value of [`Foliage::segments`].
pub const MAX_BLADE_SEGMENTS: u32 = 16;

/// Half-angle in radians of the notch of a [`BladeShape::Pad`], at its centre.
pub const PAD_NOTCH_HALF_ANGLE: f32 = 0.12;

/// Largest value of [`Foliage::leaflet_pairs`].
pub const MAX_LEAFLET_PAIRS: u32 = 32;

/// Outline of a leaf blade (or of each leaflet of a compound leaf).
///
/// The half-width of the blade at the relative position `t` along the midrib is
/// proportional to `t^a (1 - t)^b`; the shape chooses the exponents and so where the
/// blade is widest (at `t = a / (a + b)`). See [`Foliage::blade_width`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BladeShape {
    /// An ellipse, widest at the middle.
    Elliptic,
    /// Egg-shaped, widest near the base.
    #[default]
    Ovate,
    /// Egg-shaped, widest near the tip.
    Obovate,
    /// Broad and blunt at the base, tapering to a point: with a sinus, the outline of a
    /// heart ([`BladeForm::sinus_deg`]).
    Cordate,
    /// Widest near the base with a long tapering tip.
    Lanceolate,
    /// Nearly parallel sides with a short point at both ends.
    Needle,
    /// A long ribbon of nearly constant width with a rounded tip: seagrass, eelgrass,
    /// tape grass, kelp blades.
    Strap,
    /// A round floating leaf with a narrow notch from its edge to its centre, where the
    /// petiole is attached (a water lily pad). The blade is centred on the organ site
    /// and is never meshed as a card.
    Pad,
}

impl BladeShape {
    /// Exponents `(a, b)` of the outline `t^a (1 - t)^b`.
    #[must_use]
    pub const fn exponents(self) -> (f32, f32) {
        match self {
            Self::Elliptic | Self::Pad => (0.5, 0.5),
            Self::Ovate => (0.45, 0.9),
            Self::Obovate => (0.9, 0.45),
            Self::Cordate => (0.3, 0.75),
            Self::Lanceolate => (0.5, 1.5),
            Self::Needle => (0.15, 0.3),
            Self::Strap => (0.1, 0.2),
        }
    }
}

/// What the mesher builds for one leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LeafGeometry {
    /// A small mesh following the outline of the blade, folded and curved.
    #[default]
    Outline,
    /// A flat rectangle covering the leaf, meant for an alpha-masked texture.
    Card,
    /// An opaque strip that narrows to a point, shaded as if it were round: a blade of
    /// grass. It has no midrib and no petiole, follows the outline of the blade itself with
    /// or without textures, and costs `2 segments - 3` triangles.
    Ribbon,
}

/// Largest value of [`Twig::leaves`].
pub const MAX_TWIG_LEAVES: u32 = 64;
/// Largest value of [`Twig::fins`].
pub const MAX_TWIG_FINS: u32 = 8;
/// Largest value of [`Twig::variants`].
pub const MAX_TWIG_VARIANTS: u32 = 16;

/// A leafy twig instanced at every organ site instead of a single leaf.
///
/// The twig is a small template built by the mesher: a thin stem carrying several
/// leaves, placed around it like the leaves of a real shoot. A tree uses a few variants
/// of its template, which differ in the size, attitude and shade of their leaves
/// (Raistrick et al. 2023 instance twigs the same way). With `inclination_deg` of the
/// foliage at 0 the twig lies along the axis that bears it, which is how the needles of
/// a conifer shoot are drawn: one twig stands for the needles of one node.
///
/// Needles are far too many and too thin to draw one by one. A needle-bearing twig
/// therefore has `fins`: flat blades along its stem, as wide as the needles reach, that
/// stand for the bulk of the needles, while a few enlarged needles fringe the outline.
///
/// `leaves = 0` with no fins disables twigs: each site then bears one leaf.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Twig {
    /// Number of leaves on one twig, at most [`MAX_TWIG_LEAVES`]; 0 for no twig.
    pub leaves: u32,
    /// Length of the twig stem, in meters.
    pub length: f32,
    /// Leaves at each node of the twig: 1 alternate, 2 opposite, more for a whorl.
    pub leaves_per_node: u8,
    /// Angle in degrees by which successive nodes of the twig are turned: 137.5 for a
    /// spiral, 180 for two flat ranks, 90 with two leaves per node for decussate pairs.
    pub divergence_deg: f32,
    /// Angle in degrees between a leaf and the twig, 0 pointing along the twig.
    pub inclination_deg: f32,
    /// Total angle in degrees by which the twig bends from base to tip, positive
    /// towards the lower side of its organ site.
    pub bend_deg: f32,
    /// Radius of the twig stem at its base, in meters; 0 for no stem (a twig that lies
    /// on the axis bearing it needs none).
    pub stem_radius: f32,
    /// Whether a leaf continues the twig at its tip.
    pub terminal_leaf: bool,
    /// Attitude of the leaves. `false`: the upper side of every leaf faces the upper
    /// side of the organ site, as on a flat spray. `true`: the plane of every leaf
    /// contains the twig, as for needles standing around a shoot.
    pub radial: bool,
    /// Number of flat blades along the stem, evenly turned around it, at most
    /// [`MAX_TWIG_FINS`]; 0 for none.
    pub fins: u32,
    /// Half-width of a fin, in meters.
    pub fin_width: f32,
    /// Brightness of the fins relative to the leaves, in `[0, 1]`: the inside of a
    /// needle-clad shoot is darker than its fringe.
    pub fin_shade: f32,
    /// Length of the side shoots of a bare twig (`foliage.bare`), one where each lateral
    /// leaf was, as a fraction of `length`; 0 for none.
    pub spur_length: f32,
    /// Number of variants of the template used by one plant, from 1 to
    /// [`MAX_TWIG_VARIANTS`].
    pub variants: u32,
}

impl Default for Twig {
    fn default() -> Self {
        Self {
            leaves: 0,
            length: 0.12,
            leaves_per_node: 1,
            divergence_deg: 137.5,
            inclination_deg: 50.0,
            bend_deg: 15.0,
            stem_radius: 0.002,
            terminal_leaf: true,
            radial: false,
            fins: 0,
            fin_width: 0.02,
            fin_shade: 0.8,
            spur_length: 0.6,
            variants: 4,
        }
    }
}

impl Twig {
    /// `true` when sites bear twigs instead of single leaves.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.leaves > 0 || self.fins > 0
    }

    /// Leaves a twig keeps when thinned to `fraction` of them: at least one of those it has.
    #[must_use]
    pub fn kept_leaves(&self, fraction: f32) -> u32 {
        let kept = (fraction * self.leaves as f32).round() as u32;
        kept.clamp(self.leaves.min(1), self.leaves)
    }

    /// Factor on the size of the leaves kept by [`Self::kept_leaves`] that preserves the
    /// leaf area of the twig.
    #[must_use]
    pub fn leaf_scale(&self, fraction: f32) -> f32 {
        let kept = self.kept_leaves(fraction).max(1);
        (self.leaves.max(1) as f32 / kept as f32).sqrt()
    }

    fn validate(&self) -> Result<(), SpeciesError> {
        let max = f32::MAX;
        let leaves = self.leaves as f32;
        check_range("foliage.twig.leaves", leaves, 0.0, MAX_TWIG_LEAVES as f32)?;
        check_range("foliage.twig.length", self.length, f32::MIN_POSITIVE, max)?;
        let per_node = f32::from(self.leaves_per_node);
        check_range("foliage.twig.leaves_per_node", per_node, 1.0, 255.0)?;
        let divergence = self.divergence_deg;
        check_range("foliage.twig.divergence_deg", divergence, 0.0, 360.0)?;
        let inclination = self.inclination_deg;
        check_range("foliage.twig.inclination_deg", inclination, 0.0, 180.0)?;
        check_range("foliage.twig.bend_deg", self.bend_deg, -180.0, 180.0)?;
        check_range("foliage.twig.stem_radius", self.stem_radius, 0.0, max)?;
        let fins = self.fins as f32;
        check_range("foliage.twig.fins", fins, 0.0, MAX_TWIG_FINS as f32)?;
        check_range("foliage.twig.fin_width", self.fin_width, 0.0, max)?;
        check_range("foliage.twig.fin_shade", self.fin_shade, 0.0, 1.0)?;
        check_range("foliage.twig.spur_length", self.spur_length, 0.0, max)?;
        let variants = self.variants as f32;
        check_range(
            "foliage.twig.variants",
            variants,
            1.0,
            MAX_TWIG_VARIANTS as f32,
        )
    }
}

/// Leaf parameters of a species.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Foliage {
    /// Whether the plant bears leaves at all.
    pub enabled: bool,
    /// Length of a full-size leaf blade, in meters. For a compound leaf, the length of
    /// the whole leaf without its petiole.
    pub length: f32,
    /// Blade width divided by blade length. For a compound leaf, of each leaflet.
    pub width_ratio: f32,
    /// Leaf size factor over the position of the leaf along its axis (0 base, 1 tip).
    pub size_along_axis: Curve,
    /// Leaf size factor over the age of the node, as a fraction of `retention_cycles` (0
    /// for a node of the last cycle, 1 for one about to lose its leaves), multiplied with
    /// `size_along_axis`. With twigs, a rising curve gives short twigs on the new shoots
    /// and on a young plant, and full ones on the older wood.
    pub size_with_age: Curve,
    /// Angle in degrees between the leaf and the axis bearing it, 0 pointing along the
    /// axis towards its tip and 90 perpendicular to it.
    pub inclination_deg: f32,
    /// Number of growth cycles a metamer keeps its leaves: 1 for a plant that carries
    /// leaves only on the shoots of the current cycle, more for evergreens.
    pub retention_cycles: u16,
    /// Probability in `(0, 1]` that a leaf position of a retained node bears a leaf (or
    /// a twig): below 1 the foliage is thinned at random.
    pub density: f32,
    /// Number of leaf positions on each node, spread evenly around it; 0 for those of
    /// the phyllotaxis. A count above that of the phyllotaxis thickens the foliage without
    /// adding buds. On a plagiotropic axis the sites only take its two horizontal sides,
    /// so more than two per node lie on top of each other; shorten the internodes instead.
    pub per_node: u8,
    /// Lowest branching order that bears leaves: 1 keeps the stems bare.
    pub min_order: u8,
    /// Twig instanced at each site instead of a single leaf.
    pub twig: Twig,
    /// Linear RGB base colour.
    pub color: [f32; 3],
    /// Surface roughness in `[0, 1]`.
    pub roughness: f32,
    /// Path of an image (PNG or JPEG, its alpha cutting the outline) of one leaf, used
    /// in the leaf atlas instead of the synthesized leaves: the image covers the
    /// rectangle of the leaf, stalk at the bottom centre. A relative path is resolved
    /// against `Species::asset_dir` (see `docs/packs.md`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    /// Path of a tangent-space normal map that goes with `texture`; a flat normal when
    /// absent. Only read with `texture`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal_texture: Option<String>,
    /// Kind of geometry built for each leaf.
    pub geometry: LeafGeometry,
    /// Outline of the blade.
    pub shape: BladeShape,
    /// Number of segments along the midrib of an outline blade, from 2 (a diamond of
    /// four triangles) to [`MAX_BLADE_SEGMENTS`]. The mesher may use fewer for a coarse
    /// tolerance. 1 draws the blade as a single triangle, widest at its base, which is
    /// meant for needles.
    pub segments: u32,
    /// Angle in degrees by which each half of the blade is raised about the midrib, 0
    /// for a flat blade.
    pub fold_deg: f32,
    /// Total angle in degrees by which the blade bends from base to tip, positive
    /// towards its lower side (drooping), negative towards its upper side.
    pub curvature_deg: f32,
    /// Total twist of the blade about its midrib from base to tip, in degrees: the
    /// spiral of a ribbon leaf. 0 for a flat blade.
    pub twist_deg: f32,
    /// Amplitude of the waves of the margin out of the plane of the blade, as a
    /// fraction of its half-width: the ruffled edge of a kelp blade. 0 for none.
    pub undulation: f32,
    /// Number of waves of the margin along the blade.
    pub undulation_waves: f32,
    /// Length of the petiole (leaf stalk) divided by the leaf length, 0 for a sessile
    /// leaf.
    pub petiole_length: f32,
    /// Number of pairs of lateral leaflets of a pinnately compound leaf, 0 for a simple
    /// leaf. A compound leaf also has a terminal leaflet.
    pub leaflet_pairs: u32,
    /// Angle in degrees between a lateral leaflet and the rachis of a compound leaf.
    pub leaflet_angle_deg: f32,
    /// Relative variation of the size of individual leaves, in `[0, 1)`: sizes are
    /// spread uniformly within this fraction around the nominal size.
    pub size_variation: f32,
    /// Largest random rotation of an individual leaf away from the attitude of its
    /// organ site, in degrees, about each of its three axes; at most 45.
    pub orientation_variation_deg: f32,
    /// How far each leaf is turned about its own direction until its blade stands in a
    /// vertical plane, in `[0, 1]`: 0 leaves it as its site holds it, 1 puts every blade on
    /// edge, like the sprays of an arborvitae. A leaf that points straight up stays as it is.
    pub on_edge: f32,
    /// How unlike one another the ends of the branches are, in `[0, 1]`: each leaf or twig
    /// strays from the even spacing around its node and from `inclination_deg`, some stay
    /// short, some are missing, and the last one of an axis continues it. The side shoots
    /// of a bare twig get uneven lengths and places too.
    pub irregularity: f32,
    /// Variation of leaf hue in `[0, 1]`: the red and blue channels of a leaf are scaled
    /// in opposite directions by up to this fraction.
    pub hue_variation: f32,
    /// Variation of leaf brightness in `[0, 1]`: a leaf is darkened by up to this
    /// fraction.
    pub brightness_variation: f32,
    /// How much the foliage of one plant differs from that of the next, in `[0, 1]`, drawn from
    /// its seed: all its leaves are darker by up to half this fraction, their red and blue are
    /// scaled in opposite directions by up to a fifth of it, and `winter` is less by up to all of it.
    pub plant_variation: f32,
    /// Strength of the clumping of the leaves, in `[0, 1]`: 0 spreads them evenly over
    /// the crown; above 0 a smooth random field of cells about `clump_size` across thins
    /// them out between clumps, and at 1 leaves no leaf in the emptiest cells.
    pub clumping: f32,
    /// Size in meters of the clumps and gaps of `clumping`, at least 0.01.
    pub clump_size: f32,
    /// Darkening of the leaves deep inside the crown, in `[0, 1]`: a leaf at the centre
    /// of the crown is darkened by this fraction, one on its surface not at all.
    pub inner_shade: f32,
    /// Darkening of each leaf (and of its petiole) at its base, in `[0, 1]`, fading out
    /// towards its middle: the inside of a tuft or of a rosette, which gets little light.
    pub base_shade: f32,
    /// Factor in `[0, 1]` per colour channel reached at the tip of each leaf from its middle
    /// on: below 1 in green and blue it turns the tips yellow or brown. 1 leaves them as
    /// they are.
    pub tip_tint: [f32; 3],
    /// Share of the way from `color` to `winter_color` that the most exposed leaves have
    /// gone, in `[0, 1]`: 0 in summer. Leaves deeper in the crown change less, down to a
    /// third of it at the centre.
    pub winter: f32,
    /// Linear RGB colour of the exposed leaves of an evergreen in the cold season.
    pub winter_color: [f32; 3],
    /// Whether the leaves have fallen: every twig keeps its stem, bears a side shoot where
    /// each lateral leaf was (`twig.spur_length`) and loses its leaves and fins; a
    /// species without twig stems shows nothing. The plant grows the same.
    pub bare: bool,
    /// Width and height in texels of the synthesized leaf texture atlas, a power of two
    /// from 16 to 4096.
    pub texture_resolution: u32,
    /// Number of leaf variants in the texture atlas, from 1 to 16. Leaves pick a
    /// variant at random.
    pub texture_variants: u32,
    /// Variation of the colour within a leaf texture (mottling, paler margins) and
    /// between its variants, in `[0, 1]`.
    pub texture_variation: f32,
    /// Veins drawn on the leaf texture.
    pub venation: Venation,
    /// Edge of the blade on the leaf texture.
    pub margin: Margin,
    /// Attachment, sinus, waist and thickness of the blade.
    pub blade: BladeForm,
    /// Holes and splits of the blade on the leaf texture.
    pub fenestration: Fenestration,
    /// Second colour of the leaves.
    pub variegation: Variegation,
}

impl Default for Foliage {
    fn default() -> Self {
        Self {
            enabled: true,
            length: 0.08,
            width_ratio: 0.5,
            size_along_axis: Curve::constant(1.0),
            size_with_age: Curve::constant(1.0),
            inclination_deg: 45.0,
            retention_cycles: 1,
            density: 1.0,
            per_node: 0,
            min_order: 0,
            twig: Twig::default(),
            color: [0.12, 0.3, 0.06],
            roughness: 0.6,
            texture: None,
            normal_texture: None,
            geometry: LeafGeometry::default(),
            shape: BladeShape::default(),
            segments: 4,
            fold_deg: 15.0,
            curvature_deg: 25.0,
            twist_deg: 0.0,
            undulation: 0.0,
            undulation_waves: 4.0,
            petiole_length: 0.15,
            leaflet_pairs: 0,
            leaflet_angle_deg: 55.0,
            size_variation: 0.15,
            orientation_variation_deg: 12.0,
            on_edge: 0.0,
            irregularity: 0.0,
            hue_variation: 0.08,
            brightness_variation: 0.25,
            plant_variation: 0.0,
            clumping: 0.0,
            clump_size: 1.0,
            inner_shade: 0.0,
            base_shade: 0.0,
            tip_tint: [1.0; 3],
            winter: 0.0,
            winter_color: [0.16, 0.1, 0.03],
            bare: false,
            texture_resolution: 512,
            texture_variants: 4,
            texture_variation: 0.3,
            venation: Venation::default(),
            margin: Margin::default(),
            blade: BladeForm::default(),
            fenestration: Fenestration::default(),
            variegation: Variegation::default(),
        }
    }
}

impl Foliage {
    /// Half-width of the blade at the relative position `t` along the midrib (0 base,
    /// 1 tip), as a fraction of the largest half-width: 0 at both ends and 1 where the
    /// blade is widest.
    #[must_use]
    pub fn blade_width(&self, t: f32) -> f32 {
        let (a, b) = self.shape.exponents();
        let t = t.clamp(0.0, 1.0);
        let widest = a / (a + b);
        let peak = widest.det_powf(a) * (1.0 - widest).det_powf(b);
        let outline = t.det_powf(a) * (1.0 - t).det_powf(b) / peak;
        outline * self.blade.waist_factor(t)
    }

    /// `true` when leaves are closed bodies with a thickness.
    #[must_use]
    pub fn fleshy(&self) -> bool {
        self.blade.thickness > 0.0
    }

    /// `true` when leaves are flat textured cards instead of outline meshes.
    #[must_use]
    pub fn uses_cards(&self) -> bool {
        self.geometry == LeafGeometry::Card
    }

    /// Colour factor at the relative position `t` from the stem to the tip of a leaf, of
    /// `base_shade` and `tip_tint`; 1 per channel when neither is set.
    #[must_use]
    pub fn tint_along(&self, t: f32) -> [f32; 3] {
        let low = (1.0 - t / 0.55).clamp(0.0, 1.0);
        let shade = 1.0 - self.base_shade * low;
        let high = ((t - 0.5) / 0.5).clamp(0.0, 1.0);
        self.tip_tint
            .map(|tip| shade * (1.0 - (1.0 - tip) * high * high))
    }

    /// Largest value per channel of the colours the leaves take between summer and `winter`:
    /// `color` itself in summer. The colour of a leaf is a factor of at most 1 on it.
    #[must_use]
    pub fn peak_color(&self) -> [f32; 3] {
        let cold = self.winter_color_at(self.winter);
        std::array::from_fn(|channel| self.color[channel].max(cold[channel]))
    }

    /// Colour of a leaf that has gone the share `amount` of the way to `winter_color`.
    #[must_use]
    pub fn winter_color_at(&self, amount: f32) -> [f32; 3] {
        let (from, to) = (self.color, self.winter_color);
        std::array::from_fn(|channel| (to[channel] - from[channel]).mul_add(amount, from[channel]))
    }

    /// The `size_with_age` factor of a leaf whose node was born `age` cycles before the
    /// last cycle of the plant.
    #[must_use]
    pub fn age_factor(&self, age: u16) -> f32 {
        let oldest = f32::from(self.retention_cycles.saturating_sub(1).max(1));
        self.size_with_age.eval((f32::from(age) / oldest).min(1.0))
    }

    pub(super) fn validate(&self) -> Result<(), SpeciesError> {
        let (tiny, max) = (f32::MIN_POSITIVE, f32::MAX);
        check_range("foliage.length", self.length, tiny, max)?;
        check_range("foliage.width_ratio", self.width_ratio, tiny, max)?;
        let (size_lo, size_hi) = self.size_along_axis.bounds();
        check_range("foliage.size_along_axis", size_lo, 0.0, max)?;
        check_range("foliage.size_along_axis", size_hi, 0.0, max)?;
        let (aged_lo, aged_hi) = self.size_with_age.bounds();
        check_range("foliage.size_with_age", aged_lo, 0.0, max)?;
        check_range("foliage.size_with_age", aged_hi, 0.0, max)?;
        check_range("foliage.inclination_deg", self.inclination_deg, 0.0, 180.0)?;
        check_color("foliage.color", self.color)?;
        check_range("foliage.roughness", self.roughness, 0.0, 1.0)?;
        check_range("foliage.density", self.density, f32::MIN_POSITIVE, 1.0)?;
        self.twig.validate()?;
        self.validate_blade()?;
        super::blade::validate(self)?;
        self.validate_variation()?;
        let normal = self.normal_texture.as_deref();
        super::check_texture_paths("foliage", self.texture.as_deref(), normal)?;
        validate_texture(self)
    }

    fn validate_blade(&self) -> Result<(), SpeciesError> {
        let segments = self.segments as f32;
        check_range("foliage.segments", segments, 1.0, MAX_BLADE_SEGMENTS as f32)?;
        check_range("foliage.fold_deg", self.fold_deg, 0.0, 90.0)?;
        check_range("foliage.curvature_deg", self.curvature_deg, -180.0, 180.0)?;
        check_range("foliage.twist_deg", self.twist_deg, -720.0, 720.0)?;
        check_range("foliage.undulation", self.undulation, 0.0, 2.0)?;
        check_range("foliage.undulation_waves", self.undulation_waves, 0.0, 32.0)?;
        check_range("foliage.petiole_length", self.petiole_length, 0.0, f32::MAX)?;
        let pairs = self.leaflet_pairs as f32;
        check_range(
            "foliage.leaflet_pairs",
            pairs,
            0.0,
            MAX_LEAFLET_PAIRS as f32,
        )?;
        check_range(
            "foliage.leaflet_angle_deg",
            self.leaflet_angle_deg,
            0.0,
            90.0,
        )
    }

    fn validate_variation(&self) -> Result<(), SpeciesError> {
        let size = self.size_variation;
        if !(0.0..1.0).contains(&size) {
            return Err(SpeciesError::Invalid {
                field: "foliage.size_variation",
                reason: format!("{size} is outside [0, 1)"),
            });
        }
        let turn = self.orientation_variation_deg;
        check_range("foliage.orientation_variation_deg", turn, 0.0, 45.0)?;
        check_range("foliage.on_edge", self.on_edge, 0.0, 1.0)?;
        check_range("foliage.irregularity", self.irregularity, 0.0, 1.0)?;
        check_range("foliage.hue_variation", self.hue_variation, 0.0, 1.0)?;
        let brightness = self.brightness_variation;
        check_range("foliage.brightness_variation", brightness, 0.0, 1.0)?;
        check_range("foliage.plant_variation", self.plant_variation, 0.0, 1.0)?;
        check_range("foliage.clumping", self.clumping, 0.0, 1.0)?;
        check_range("foliage.clump_size", self.clump_size, 0.01, f32::MAX)?;
        check_range("foliage.inner_shade", self.inner_shade, 0.0, 1.0)?;
        check_range("foliage.base_shade", self.base_shade, 0.0, 1.0)?;
        check_color("foliage.tip_tint", self.tip_tint)?;
        check_range("foliage.winter", self.winter, 0.0, 1.0)?;
        check_color("foliage.winter_color", self.winter_color)
    }
}

#[cfg(test)]
mod tests {
    use super::{BladeShape, Foliage, LeafGeometry, Twig};

    const SHAPES: [BladeShape; 6] = [
        BladeShape::Cordate,
        BladeShape::Elliptic,
        BladeShape::Ovate,
        BladeShape::Obovate,
        BladeShape::Lanceolate,
        BladeShape::Needle,
    ];

    fn width(shape: BladeShape, t: f32) -> f32 {
        let foliage = Foliage {
            shape,
            ..Default::default()
        };
        foliage.blade_width(t)
    }

    #[test]
    fn blade_outline_is_closed_and_normalized() {
        for shape in SHAPES {
            assert!(width(shape, 0.0).abs() < 1e-6, "{shape:?}");
            assert!(width(shape, 1.0).abs() < 1e-6, "{shape:?}");
            let (a, b) = shape.exponents();
            assert!((width(shape, a / (a + b)) - 1.0).abs() < 1e-5);
            let mut widths = (0..=100).map(|i| width(shape, i as f32 / 100.0));
            assert!(widths.all(|w| (0.0..=1.0 + 1e-5).contains(&w)));
        }
    }

    #[test]
    fn shapes_differ_in_where_they_are_widest() {
        assert!(width(BladeShape::Ovate, 0.25) > width(BladeShape::Ovate, 0.75));
        assert!(width(BladeShape::Obovate, 0.25) < width(BladeShape::Obovate, 0.75));
        let elliptic = width(BladeShape::Elliptic, 0.25) - width(BladeShape::Elliptic, 0.75);
        assert!(elliptic.abs() < 1e-5);
        assert!(width(BladeShape::Needle, 0.5) > 0.95);
    }

    #[test]
    fn blade_parameters_are_validated() {
        let invalid = [
            Foliage {
                segments: 0,
                ..Default::default()
            },
            Foliage {
                density: 0.0,
                ..Default::default()
            },
            Foliage {
                twig: Twig {
                    leaves: 1000,
                    ..Twig::default()
                },
                ..Default::default()
            },
            Foliage {
                fold_deg: 120.0,
                ..Default::default()
            },
            Foliage {
                leaflet_pairs: 100,
                ..Default::default()
            },
            Foliage {
                size_variation: 1.0,
                ..Default::default()
            },
            Foliage {
                hue_variation: f32::NAN,
                ..Default::default()
            },
            Foliage {
                roughness: 2.0,
                ..Default::default()
            },
            Foliage {
                clumping: 1.5,
                ..Default::default()
            },
            Foliage {
                clump_size: 0.0,
                ..Default::default()
            },
            Foliage {
                inner_shade: -0.1,
                ..Default::default()
            },
        ];
        let card = Foliage {
            geometry: LeafGeometry::Card,
            ..Default::default()
        };
        card.validate().unwrap();
        assert!(card.uses_cards() && !Foliage::default().uses_cards());
        for foliage in invalid {
            assert!(foliage.validate().is_err(), "{foliage:?}");
        }
    }
}
