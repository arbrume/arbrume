//! Flower layer: the flowers at the tips of the axes, optional.
//!
//! A flowering axis ends in one *inflorescence* ([`Inflorescence`]): a single flower, a
//! raceme or spike, an umbel or a panicle, whose members are all copies of one *flower*
//! ([`Flower`]): petals around a centre, a bell, the spikelet of a grass or a tuft of hair.
//! The spikes and plumes of grasses are described by the same table as the flowers of herbs.
//!
//! The plant graph only holds one organ site per inflorescence, at the tip of its axis
//! ([`Flowers::min_order`], [`Flowers::share`]); the mesher builds a few variants of the whole
//! inflorescence and instances them, as it does for twigs. A species without this table is
//! grown and meshed exactly as if the layer did not exist.
//!
//! Lengths are in meters, angles in degrees and colours are linear reflectances. All defaults
//! are starting points chosen by eye, not measured values.

use super::bark::check_resolution;
use super::{SpeciesError, check_color, check_range};
use crate::curve::Curve;
use serde::{Deserialize, Serialize};

/// Largest number of members of an inflorescence, all branches together.
pub const MAX_FLOWERS: u32 = 2000;
/// Largest value of [`Flower::petals`].
pub const MAX_PETALS: u32 = 96;
/// Largest value of [`Flowers::variants`].
pub const MAX_FLOWER_VARIANTS: u32 = 16;

/// How the flowers of one axis are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arrangement {
    /// One flower at the end of a stalk of [`Inflorescence::length`].
    #[default]
    Single,
    /// Flowers along the axis, the oldest at its base: a raceme, or a spike when
    /// [`Inflorescence::pedicel_length`] is 0.
    Raceme,
    /// Flowers on rays that leave one point and end on a dome. With
    /// [`Inflorescence::branches`] each ray bears a smaller umbel of that many flowers.
    Umbel,
    /// Branches along the axis, each bearing [`Inflorescence::count`] flowers on its outer
    /// part: the panicle of a grass.
    Panicle,
}

/// Arrangement of the flowers at the end of an axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Inflorescence {
    /// Kind of arrangement.
    pub kind: Arrangement,
    /// Number of flowers of a raceme, of rays of an umbel, of flowers on each branch of a
    /// panicle.
    pub count: u32,
    /// Branches of a panicle; flowers of each secondary umbel of an umbel, 0 for none.
    pub branches: u32,
    /// Length of the axis that bears the flowers, which continues that of the plant. In an
    /// umbel, the length of the stalk below the rays.
    pub length: f32,
    /// Radius of that axis at its base; its branches and pedicels are thinner.
    pub radius: f32,
    /// Angle by which it bends from base to tip, towards the side the plant leans to.
    pub bend_deg: f32,
    /// Flowers, or branches, at each node of the axis.
    pub per_node: u32,
    /// Angle by which successive nodes are turned.
    pub divergence_deg: f32,
    /// Length of the longest branch of a panicle.
    pub branch_length: f32,
    /// Angle between a branch of a panicle and the axis.
    pub branch_angle_deg: f32,
    /// Length of the stalk of each flower; of the rays of an umbel.
    pub pedicel_length: f32,
    /// Angle between those stalks and the axis bearing them. In an umbel, that of the outer
    /// rays.
    pub pedicel_angle_deg: f32,
    /// How far stalks and branches bend towards the ground, in `[0, 1]`: at 1 the flowers
    /// hang.
    pub droop: f32,
    /// Share of the turn around the axis that is given up to face one side, in `[0, 1]`.
    pub one_sided: f32,
    /// Factor on the size of the flowers of a raceme or on the length of the branches of a
    /// panicle along the axis, from its base to its tip; on the flowers from the edge to the
    /// middle of an umbel.
    pub size_along: Curve,
    /// Linear RGB colour of the stalks.
    pub color: [f32; 3],
}

impl Default for Inflorescence {
    fn default() -> Self {
        Self {
            kind: Arrangement::Single,
            count: 12,
            branches: 0,
            length: 0.0,
            radius: 0.0012,
            bend_deg: 0.0,
            per_node: 1,
            divergence_deg: 137.5,
            branch_length: 0.05,
            branch_angle_deg: 45.0,
            pedicel_length: 0.01,
            pedicel_angle_deg: 60.0,
            droop: 0.0,
            one_sided: 0.0,
            size_along: Curve::constant(1.0),
            color: [0.12, 0.24, 0.06],
        }
    }
}

impl Inflorescence {
    /// Number of flowers of the whole inflorescence.
    #[must_use]
    pub const fn flowers(&self) -> u32 {
        match self.kind {
            Arrangement::Single => 1,
            Arrangement::Raceme => self.count,
            Arrangement::Umbel if self.branches == 0 => self.count,
            Arrangement::Umbel | Arrangement::Panicle => self.count.saturating_mul(self.branches),
        }
    }

    fn validate(&self) -> Result<(), SpeciesError> {
        let max = 100.0;
        if self.kind == Arrangement::Panicle {
            let (branches, most) = (self.branches as f32, MAX_FLOWERS as f32);
            check_range("flowers.inflorescence.branches", branches, 1.0, most)?;
        }
        let flowers = self.flowers() as f32;
        check_range(
            "flowers.inflorescence.count",
            flowers,
            1.0,
            MAX_FLOWERS as f32,
        )?;
        check_range("flowers.inflorescence.length", self.length, 0.0, max)?;
        check_range("flowers.inflorescence.radius", self.radius, 1e-5, 1.0)?;
        check_range(
            "flowers.inflorescence.bend_deg",
            self.bend_deg,
            -360.0,
            360.0,
        )?;
        let per_node = self.per_node as f32;
        check_range("flowers.inflorescence.per_node", per_node, 1.0, 64.0)?;
        let divergence = self.divergence_deg;
        check_range(
            "flowers.inflorescence.divergence_deg",
            divergence,
            0.0,
            360.0,
        )?;
        let branch = self.branch_length;
        check_range("flowers.inflorescence.branch_length", branch, 0.0, max)?;
        let angle = self.branch_angle_deg;
        check_range("flowers.inflorescence.branch_angle_deg", angle, 0.0, 180.0)?;
        let pedicel = self.pedicel_length;
        check_range("flowers.inflorescence.pedicel_length", pedicel, 0.0, max)?;
        let angle = self.pedicel_angle_deg;
        check_range("flowers.inflorescence.pedicel_angle_deg", angle, 0.0, 180.0)?;
        check_range("flowers.inflorescence.droop", self.droop, 0.0, 1.0)?;
        check_range("flowers.inflorescence.one_sided", self.one_sided, 0.0, 1.0)?;
        let (low, high) = self.size_along.bounds();
        check_range("flowers.inflorescence.size_along", low, 0.0, 10.0)?;
        check_range("flowers.inflorescence.size_along", high, 1e-3, 10.0)?;
        check_color("flowers.inflorescence.color", self.color)
    }
}

/// What one flower is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowerKind {
    /// Separate petals around a centre: a buttercup, a poppy, and with many narrow petals
    /// around a wide disc the head of a daisy.
    #[default]
    Open,
    /// Petals joined in a tube that opens at its mouth, with a lobe per petal.
    Bell,
    /// The spikelet of a grass: a flattened grain of scales, with awns ([`Awns`]).
    Spikelet,
    /// A ball of silky hair, [`Flower::petals`] tufts of it.
    Tuft,
}

/// Outline of a petal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PetalShape {
    /// Widest near a rounded end.
    #[default]
    Round,
    /// Ending in a point.
    Pointed,
    /// Rounded with a shallow notch.
    Notched,
    /// Cut in two lobes over more than half its length, as in stitchwort.
    Split,
    /// Nearly parallel sides with a blunt end: the ray of a daisy.
    Strap,
}

/// What a flower past its prime looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FadedForm {
    /// The petals shrivel and hang.
    #[default]
    Wilted,
    /// The petals have fallen and a pod or a capsule stands.
    Pod,
    /// A ball of seeds on their parachutes: the clock of a dandelion.
    Clock,
}

/// Middle of an open flower.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Center {
    /// Radius of the disc as a fraction of [`Flower::size`]; 0 for no disc. In a bell, that
    /// of the dark throat seen through the mouth.
    pub radius: f32,
    /// Height of the dome of the disc as a fraction of its radius.
    pub height: f32,
    /// Linear RGB colour of the disc.
    pub color: [f32; 3],
    /// Number of stamens around the disc.
    pub stamens: u32,
    /// Length of the stamens as a fraction of [`Flower::size`].
    pub stamen_length: f32,
    /// Linear RGB colour of the stamens.
    pub stamen_color: [f32; 3],
}

impl Default for Center {
    fn default() -> Self {
        Self {
            radius: 0.15,
            height: 0.6,
            color: [0.6, 0.4, 0.03],
            stamens: 0,
            stamen_length: 0.3,
            stamen_color: [0.7, 0.5, 0.05],
        }
    }
}

/// Bristles of a spikelet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Awns {
    /// Number of awns of a spikelet; 0 for none.
    pub count: u32,
    /// Length of an awn.
    pub length: f32,
    /// Width of an awn; of its fringe of hair with `feathery`.
    pub width: f32,
    /// Angle by which an awn bends towards the ground.
    pub bend_deg: f32,
    /// Angle between the outer awns of a spikelet and its axis.
    pub spread_deg: f32,
    /// Whether the awn is a feather of long hairs, as in feather grass.
    pub feathery: bool,
    /// Linear RGB colour.
    pub color: [f32; 3],
}

impl Default for Awns {
    fn default() -> Self {
        Self {
            count: 0,
            length: 0.03,
            width: 0.0006,
            bend_deg: 10.0,
            spread_deg: 12.0,
            feathery: false,
            color: [0.5, 0.42, 0.2],
        }
    }
}

/// One flower.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flower {
    /// What the flower is.
    pub kind: FlowerKind,
    /// Length of a petal, a bell, a spikelet or a tuft, in meters.
    pub size: f32,
    /// Number of petals, lobes of a bell or tufts of hair, at most [`MAX_PETALS`].
    pub petals: u32,
    /// Whorls the petals are shared between, the inner ones shorter and more upright.
    pub layers: u32,
    /// Outline of the petals.
    pub shape: PetalShape,
    /// Width of a petal divided by its length; of the tube of a bell, of a spikelet.
    pub width_ratio: f32,
    /// Angle between a petal and the axis of the flower where it is attached: 0 closed, 90
    /// flat.
    pub opening_deg: f32,
    /// Angle by which a petal bends outwards along its length, negative for a cup. In a bell,
    /// that of its lobes.
    pub curvature_deg: f32,
    /// How hollow a petal is across, in `[0, 1]`; at 1 its edges stand up like those of a
    /// boat.
    pub cup: f32,
    /// Linear RGB colour of the outer part of the petals.
    pub color: [f32; 3],
    /// Linear RGB colour of their base, when it differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_color: Option<[f32; 3]>,
    /// Linear RGB colour of the oldest flowers of an inflorescence, when it differs: the
    /// outer flowers of a lantana.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aged_color: Option<[f32; 3]>,
    /// Variation of the brightness and hue from flower to flower, in `[0, 1]`.
    pub color_variation: f32,
    /// Contrast of the veins of the petal texture, in `[0, 1]`.
    pub veins: f32,
    /// Middle of the flower.
    pub center: Center,
    /// Number of sepals under the petals; 0 for none.
    pub sepals: u32,
    /// Length of a sepal as a fraction of `size`.
    pub sepal_length: f32,
    /// Linear RGB colour of the sepals, of the base of a bell and of the buds.
    pub sepal_color: [f32; 3],
    /// Awns of a spikelet.
    pub awns: Awns,
    /// Form of the flowers past their prime.
    pub faded: FadedForm,
    /// Linear RGB colour of the faded form.
    pub faded_color: [f32; 3],
}

impl Default for Flower {
    fn default() -> Self {
        Self {
            kind: FlowerKind::Open,
            size: 0.012,
            petals: 5,
            layers: 1,
            shape: PetalShape::Round,
            width_ratio: 0.8,
            opening_deg: 70.0,
            curvature_deg: 15.0,
            cup: 0.2,
            color: [0.7, 0.7, 0.68],
            base_color: None,
            aged_color: None,
            color_variation: 0.15,
            veins: 0.3,
            center: Center::default(),
            sepals: 5,
            sepal_length: 0.5,
            sepal_color: [0.12, 0.24, 0.06],
            awns: Awns::default(),
            faded: FadedForm::Wilted,
            faded_color: [0.3, 0.2, 0.1],
        }
    }
}

impl Flower {
    fn validate(&self) -> Result<(), SpeciesError> {
        check_range("flowers.flower.size", self.size, 1e-5, 10.0)?;
        let petals = self.petals as f32;
        check_range("flowers.flower.petals", petals, 0.0, MAX_PETALS as f32)?;
        check_range("flowers.flower.layers", self.layers as f32, 1.0, 8.0)?;
        check_range("flowers.flower.width_ratio", self.width_ratio, 1e-3, 10.0)?;
        check_range("flowers.flower.opening_deg", self.opening_deg, 0.0, 180.0)?;
        let bend = self.curvature_deg;
        check_range("flowers.flower.curvature_deg", bend, -360.0, 360.0)?;
        check_range("flowers.flower.cup", self.cup, 0.0, 1.0)?;
        check_color("flowers.flower.color", self.color)?;
        if let Some(color) = self.base_color {
            check_color("flowers.flower.base_color", color)?;
        }
        if let Some(color) = self.aged_color {
            check_color("flowers.flower.aged_color", color)?;
        }
        let variation = self.color_variation;
        check_range("flowers.flower.color_variation", variation, 0.0, 1.0)?;
        check_range("flowers.flower.veins", self.veins, 0.0, 1.0)?;
        check_range("flowers.flower.sepals", self.sepals as f32, 0.0, 32.0)?;
        check_range("flowers.flower.sepal_length", self.sepal_length, 0.0, 10.0)?;
        check_color("flowers.flower.sepal_color", self.sepal_color)?;
        check_color("flowers.flower.faded_color", self.faded_color)?;
        self.validate_parts()
    }

    fn validate_parts(&self) -> Result<(), SpeciesError> {
        let center = &self.center;
        check_range("flowers.flower.center.radius", center.radius, 0.0, 10.0)?;
        check_range("flowers.flower.center.height", center.height, 0.0, 10.0)?;
        check_color("flowers.flower.center.color", center.color)?;
        let stamens = center.stamens as f32;
        check_range("flowers.flower.center.stamens", stamens, 0.0, 64.0)?;
        let length = center.stamen_length;
        check_range("flowers.flower.center.stamen_length", length, 0.0, 10.0)?;
        check_color("flowers.flower.center.stamen_color", center.stamen_color)?;
        let awns = &self.awns;
        check_range("flowers.flower.awns.count", awns.count as f32, 0.0, 32.0)?;
        check_range("flowers.flower.awns.length", awns.length, 0.0, 10.0)?;
        check_range("flowers.flower.awns.width", awns.width, 0.0, 1.0)?;
        check_range("flowers.flower.awns.bend_deg", awns.bend_deg, -360.0, 360.0)?;
        check_range("flowers.flower.awns.spread_deg", awns.spread_deg, 0.0, 90.0)?;
        check_color("flowers.flower.awns.color", awns.color)
    }
}

/// Where the inflorescences of a plant stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowerPlace {
    /// At the tip of every axis that ends in the open.
    #[default]
    Tips,
    /// With every leaf or twig of the foliage and along it, as flowers in the axils of the
    /// leaves.
    Leaves,
}

/// Flower layer of a species. See the [module documentation](self).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flowers {
    /// Where the inflorescences stand.
    pub place: FlowerPlace,
    /// Lowest branching order whose axes bear inflorescences.
    pub min_order: u8,
    /// Share of those places that bear one, in `[0, 1]`.
    pub share: f32,
    /// Number of variants of the inflorescence used by one plant, from 1 to
    /// [`MAX_FLOWER_VARIANTS`].
    pub variants: u32,
    /// Relative variation of the size of an inflorescence, in `[0, 1)`.
    pub size_variation: f32,
    /// Largest random tilt of an inflorescence, and of each of its flowers, away from its
    /// place, at most 45 degrees.
    pub orientation_variation_deg: f32,
    /// Share of the flowers still in bud, in `[0, 1]`: the top of a raceme, any flower
    /// elsewhere.
    pub buds: f32,
    /// Share of the flowers past their prime, in `[0, 1]`: the base of a raceme, any flower
    /// elsewhere.
    pub faded: f32,
    /// Surface roughness in `[0, 1]`.
    pub roughness: f32,
    /// Width and height in texels of the synthesized flower texture, a power of two from 16
    /// to 4096.
    pub texture_resolution: u32,
    /// Arrangement of the flowers.
    pub inflorescence: Inflorescence,
    /// The flower.
    pub flower: Flower,
}

impl Default for Flowers {
    fn default() -> Self {
        Self {
            place: FlowerPlace::Tips,
            min_order: 0,
            share: 1.0,
            variants: 4,
            size_variation: 0.15,
            orientation_variation_deg: 12.0,
            buds: 0.0,
            faded: 0.0,
            roughness: 0.6,
            texture_resolution: 128,
            inflorescence: Inflorescence::default(),
            flower: Flower::default(),
        }
    }
}

impl Flowers {
    /// Checks the domain of every parameter.
    ///
    /// # Errors
    ///
    /// Returns the first [`SpeciesError::Invalid`] parameter found.
    pub fn validate(&self) -> Result<(), SpeciesError> {
        check_range("flowers.share", self.share, 0.0, 1.0)?;
        let variants = self.variants as f32;
        check_range(
            "flowers.variants",
            variants,
            1.0,
            MAX_FLOWER_VARIANTS as f32,
        )?;
        check_range("flowers.size_variation", self.size_variation, 0.0, 0.99)?;
        let turn = self.orientation_variation_deg;
        check_range("flowers.orientation_variation_deg", turn, 0.0, 45.0)?;
        check_range("flowers.buds", self.buds, 0.0, 1.0)?;
        check_range("flowers.faded", self.faded, 0.0, 1.0 - self.buds)?;
        check_range("flowers.roughness", self.roughness, 0.0, 1.0)?;
        check_resolution("flowers.texture_resolution", self.texture_resolution)?;
        self.inflorescence.validate()?;
        self.flower.validate()
    }
}

/// The square flower texture: `2 x 2` cells, whatever the species.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowerCell {
    /// A veined petal, `v` from its base to its tip; also stalks, sepals and awns.
    Petal,
    /// The grain of a disc or of a spike.
    Grain,
    /// A wisp of hairs that spread from one point, cut out by the alpha, `v` along them.
    Wisp,
    /// Hairs that leave a midrib, cut out by the alpha, `v` along the midrib.
    Hair,
}

impl FlowerCell {
    /// Every cell, row by row from the top of the texture.
    pub const ALL: [Self; 4] = [Self::Petal, Self::Grain, Self::Wisp, Self::Hair];

    /// Share of the side of a cell left as padding on each side, against bleeding between
    /// cells when the texture is filtered.
    pub const PADDING: f32 = 0.06;

    /// Texture coordinates of the point `uv` of the unit square of the cell.
    #[must_use]
    pub fn map(self, uv: [f32; 2]) -> [f32; 2] {
        let index = self as u8;
        let corner = [f32::from(index % 2), f32::from(index / 2)];
        std::array::from_fn(|axis| {
            let inside = Self::PADDING + (1.0 - 2.0 * Self::PADDING) * uv[axis].clamp(0.0, 1.0);
            f32::midpoint(corner[axis], inside)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Arrangement, FlowerCell, Flowers, Inflorescence};
    use crate::species::{Species, SpeciesError};

    #[test]
    fn the_layer_is_absent_by_default_and_round_trips() {
        assert_eq!(Species::from_toml_str("").unwrap().flowers, None);
        let text = "[flowers]\nbuds = 0.2\n[flowers.inflorescence]\nkind = \"raceme\"\n\
                    [flowers.flower]\nkind = \"bell\"\nshape = \"pointed\"";
        let species = Species::from_toml_str(text).unwrap();
        let again = Species::from_toml_str(&species.to_toml_string().unwrap()).unwrap();
        assert_eq!(again, species);
        assert!(
            !Species::default()
                .to_toml_string()
                .unwrap()
                .contains("flowers")
        );
        Flowers::default().validate().unwrap();
    }

    #[test]
    fn values_out_of_their_domain_name_the_field() {
        for (text, field) in [
            ("share = 2.0", "flowers.share"),
            ("buds = 0.7\nfaded = 0.6", "flowers.faded"),
            ("texture_resolution = 100", "flowers.texture_resolution"),
            (
                "inflorescence = { kind = \"raceme\", count = 0 }",
                "flowers.inflorescence.count",
            ),
            (
                "inflorescence = { kind = \"panicle\", count = 12 }",
                "flowers.inflorescence.branches",
            ),
            (
                "flower = { aged_color = [2.0, 0.0, 0.0] }",
                "flowers.flower.aged_color",
            ),
            ("flower = { petals = 500 }", "flowers.flower.petals"),
            (
                "flower = { color = [1.0, 2.0, 0.0] }",
                "flowers.flower.color",
            ),
            (
                "flower = { awns = { width = -1.0 } }",
                "flowers.flower.awns.width",
            ),
        ] {
            match Species::from_toml_str(&format!("[flowers]\n{text}")) {
                Err(SpeciesError::Invalid { field: found, .. }) => assert_eq!(found, field),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn axes_that_end_in_a_pad_or_a_float_bear_no_flowers() {
        let of = |aquatic| Species::from_toml_str(&format!("[flowers]\n[aquatic]\n{aquatic}"));
        of("").unwrap();
        for aquatic in ["pads = true", "[aquatic.tip_float]"] {
            let refused = of(aquatic);
            assert!(
                matches!(
                    refused,
                    Err(SpeciesError::Invalid {
                        field: "flowers",
                        ..
                    })
                ),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn an_inflorescence_counts_its_flowers() {
        let of = |kind, count, branches| Inflorescence {
            kind,
            count,
            branches,
            ..Default::default()
        };
        assert_eq!(of(Arrangement::Single, 9, 9).flowers(), 1);
        assert_eq!(of(Arrangement::Raceme, 9, 4).flowers(), 9);
        assert_eq!(of(Arrangement::Umbel, 9, 0).flowers(), 9);
        assert_eq!(of(Arrangement::Panicle, 9, 4).flowers(), 36);
    }

    #[test]
    fn cells_do_not_touch() {
        let [u, v] = FlowerCell::Petal.map([1.0, 1.0]);
        let [x, y] = FlowerCell::Hair.map([0.0, 0.0]);
        assert!(u < 0.48 && v < 0.48 && x > 0.52 && y > 0.52);
    }
}
