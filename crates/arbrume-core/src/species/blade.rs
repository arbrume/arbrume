//! What sets the blades of large-leaved plants apart: where the petiole meets the blade,
//! the notch of a heart-shaped base, the waist of a fiddle, the thickness of a succulent
//! leaf, the holes and splits of a Swiss cheese plant, and leaves of two colours.
//!
//! [`BladeForm`] is the table `[foliage.blade]`, [`Fenestration`] is
//! `[foliage.fenestration]` and [`Variegation`] is `[foliage.variegation]`. Their defaults
//! change nothing. The rules behind them are in `docs/houseplants.md`.

use super::leaf_texture::{MarginKind, VenationKind};
use super::{BladeShape, Foliage, LeafGeometry, SpeciesError, check_color, check_range};
use serde::{Deserialize, Serialize};

/// Half-width, in blade lengths, of the waist of [`BladeForm::waist`].
const WAIST_SPAN: f32 = 0.2;

/// Form of a simple blade beyond its outline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BladeForm {
    /// Where the petiole meets the midrib, from 0 at the base of the blade to 0.6 of its
    /// length: above 0 the blade reaches back past its petiole, in two lobes when there is
    /// a sinus, all around it when there is none (a peltate leaf).
    pub attachment: f32,
    /// Opening in degrees of the notch from the petiole to the base of the blade, the sinus
    /// of a heart-shaped leaf; 0 for none. Drawn by the leaf texture.
    pub sinus_deg: f32,
    /// Angle in degrees by which the blade is turned down from its petiole where they meet.
    pub hinge_deg: f32,
    /// Narrowing of the blade at its waist, as a fraction of its width there: the outline
    /// of a fiddle.
    pub waist: f32,
    /// Position of the waist along the blade.
    pub waist_position: f32,
    /// Largest thickness of the blade divided by its width: above 0 the leaf is a closed
    /// body with an upper and a lower face, a succulent leaf, and not a card. Its edge is
    /// then entire, without a sinus, holes or splits.
    pub thickness: f32,
}

impl Default for BladeForm {
    fn default() -> Self {
        Self {
            attachment: 0.0,
            sinus_deg: 0.0,
            hinge_deg: 0.0,
            waist: 0.0,
            waist_position: 0.35,
            thickness: 0.0,
        }
    }
}

impl BladeForm {
    /// Whether the blade is thick, or set on its petiole at an angle or away from its base,
    /// so that the petiole is a body of its own and not a part of the leaf texture.
    #[must_use]
    pub fn stalk_apart(&self) -> bool {
        self.attachment > 0.0 || self.hinge_deg != 0.0 || self.thickness > 0.0
    }

    /// Point of a leaf cell on the midrib just past the petiole, which the texture keeps
    /// opaque whatever the notch, the holes and the splits.
    #[must_use]
    pub fn midrib_uv(&self) -> [f32; 2] {
        [0.5, (self.attachment + 0.04).min(0.9)]
    }

    /// Factor of the waist on the width of the blade at `t`.
    #[must_use]
    pub fn waist_factor(&self, t: f32) -> f32 {
        let x = (t - self.waist_position) / WAIST_SPAN;
        let bump = (1.0 - x * x).max(0.0);
        1.0 - self.waist * bump * bump
    }
}

/// Holes and splits of the blade between its secondary veins, for pinnate venation.
///
/// In Monstera, patches of cells half-way between two lateral veins die early in the
/// growth of the leaf; the pinholes stretch with the blade, and those near the edge open
/// into it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fenestration {
    /// Share of the fields between two veins that are split to the margin.
    pub splits: f32,
    /// How far a split reaches from the margin towards the midrib.
    pub split_depth: f32,
    /// Share of the fields between two veins that have a hole beside the midrib.
    pub holes: f32,
    /// Width of the holes and splits, as a fraction of the distance between two veins.
    pub width: f32,
}

impl Default for Fenestration {
    fn default() -> Self {
        Self {
            splits: 0.0,
            split_depth: 0.6,
            holes: 0.0,
            width: 0.35,
        }
    }
}

/// Where the second colour of a leaf goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VariegationKind {
    /// Leaves of one colour.
    #[default]
    None,
    /// A border along the edge.
    Margin,
    /// A stripe along the midrib.
    Center,
    /// Wavy bands across the blade.
    Bands,
    /// Irregular patches drawn out along the secondary veins.
    Blotches,
    /// Brush strokes parallel to the secondary veins, about one per vein.
    Feathered,
}

/// Second colour of the leaves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Variegation {
    /// Pattern of the second colour.
    pub kind: VariegationKind,
    /// Linear RGB of the second colour, beside a leaf of `foliage.color`.
    pub color: [f32; 3],
    /// Share of the blade that takes the second colour, about.
    pub amount: f32,
    /// Number of bands along the blade.
    pub count: u32,
    /// How far the second colour covers the first, in `[0, 1]`.
    pub strength: f32,
}

impl Default for Variegation {
    fn default() -> Self {
        Self {
            kind: VariegationKind::None,
            color: [0.5, 0.5, 0.25],
            amount: 0.3,
            count: 12,
            strength: 1.0,
        }
    }
}

/// Checks the three tables of `foliage`.
pub(super) fn validate(foliage: &Foliage) -> Result<(), SpeciesError> {
    let form = &foliage.blade;
    check_range("foliage.blade.attachment", form.attachment, 0.0, 0.6)?;
    check_range("foliage.blade.sinus_deg", form.sinus_deg, 0.0, 170.0)?;
    check_range("foliage.blade.hinge_deg", form.hinge_deg, -180.0, 180.0)?;
    check_range("foliage.blade.waist", form.waist, 0.0, 0.9)?;
    let waist = form.waist_position;
    check_range("foliage.blade.waist_position", waist, 0.0, 1.0)?;
    check_range("foliage.blade.thickness", form.thickness, 0.0, 1.0)?;
    let cut = &foliage.fenestration;
    check_range("foliage.fenestration.splits", cut.splits, 0.0, 1.0)?;
    let depth = cut.split_depth;
    check_range("foliage.fenestration.split_depth", depth, 0.0, 0.95)?;
    check_range("foliage.fenestration.holes", cut.holes, 0.0, 1.0)?;
    check_range("foliage.fenestration.width", cut.width, 0.0, 0.9)?;
    let pinnate = foliage.venation.kind == VenationKind::Pinnate;
    if (cut.splits > 0.0 || cut.holes > 0.0) && !pinnate {
        return Err(SpeciesError::Invalid {
            field: "foliage.fenestration",
            reason: "holes and splits need pinnate venation".to_owned(),
        });
    }
    check_form(foliage)?;
    let paint = &foliage.variegation;
    check_color("foliage.variegation.color", paint.color)?;
    check_range("foliage.variegation.amount", paint.amount, 0.0, 1.0)?;
    let count = paint.count as f32;
    check_range("foliage.variegation.count", count, 1.0, 64.0)?;
    check_range("foliage.variegation.strength", paint.strength, 0.0, 1.0)
}

/// Refuses the forms of a blade that the kind of leaf of `foliage` cannot show.
fn check_form(foliage: &Foliage) -> Result<(), SpeciesError> {
    let form = &foliage.blade;
    let invalid = |reason: &str| {
        Err(SpeciesError::Invalid {
            field: "foliage.blade",
            reason: reason.to_owned(),
        })
    };
    let simple = foliage.leaflet_pairs == 0 && !foliage.twig.enabled();
    if form.stalk_apart() && !simple {
        return invalid("attachment, hinge_deg and thickness are for simple leaves without a twig");
    }
    let plain = foliage.geometry == LeafGeometry::Ribbon || foliage.shape == BladeShape::Pad;
    if form.stalk_apart() && plain {
        return invalid("attachment, hinge_deg and thickness are not for ribbons and pads");
    }
    let cut = &foliage.fenestration;
    let whole = form.sinus_deg <= 0.0
        && cut.holes <= 0.0
        && cut.splits <= 0.0
        && foliage.margin.kind == MarginKind::Entire;
    if form.thickness > 0.0 && !whole {
        return invalid(
            "a leaf with a thickness cannot have a sinus, holes, splits or a margin that is not \
             entire",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Species;
    use super::BladeForm;

    #[test]
    fn the_defaults_change_nothing() {
        let form = BladeForm::default();
        assert!(!form.stalk_apart());
        assert!((form.waist_factor(form.waist_position) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_waist_narrows_the_blade_where_it_is() {
        let form = BladeForm {
            waist: 0.4,
            ..BladeForm::default()
        };
        assert!((form.waist_factor(0.35) - 0.6).abs() < 1e-6);
        assert!((form.waist_factor(0.8) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn combinations_that_cannot_be_drawn_are_refused() {
        let check = |text: &str| Species::from_toml_str(text).is_ok();
        assert!(check("[foliage]\n[foliage.blade]\nattachment = 0.2"));
        assert!(!check("[foliage]\n[foliage.blade]\nattachment = 0.9"));
        assert!(!check(
            "[foliage]\nleaflet_pairs = 3\n[foliage.blade]\nthickness = 0.2"
        ));
        assert!(!check(
            "[foliage]\nvenation = { kind = \"parallel\" }\n[foliage.fenestration]\nholes = 0.5"
        ));
        let blade =
            |leaf: &str, form: &str| check(&format!("[foliage]\n{leaf}\n[foliage.blade]\n{form}"));
        assert!(blade("", "thickness = 0.3\nhinge_deg = 60.0"));
        assert!(!blade(
            "",
            "thickness = 0.3\nattachment = 0.2\nsinus_deg = 40.0"
        ));
        for cut in [
            "fenestration = { holes = 0.5 }",
            "fenestration = { splits = 0.5 }",
            "margin = { kind = \"serrate\" }",
        ] {
            assert!(blade(cut, "") && !blade(cut, "thickness = 0.3"), "{cut}");
        }
        for leaf in ["geometry = \"ribbon\"", "shape = \"pad\""] {
            assert!(blade(leaf, ""), "{leaf}");
            for form in ["thickness = 0.3", "hinge_deg = 60.0", "attachment = 0.2"] {
                assert!(!blade(leaf, form), "{leaf}, {form}");
            }
        }
    }
}
