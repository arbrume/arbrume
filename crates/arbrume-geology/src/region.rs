//! The description of a region: which beds, joints and sinkholes its rock has, and how the
//! sea and the weather cut it. One TOML file per region, as species are described.

use serde::Deserialize;

/// Name and TOML text of every region of the library, sorted by name.
const REGIONS: &[(&str, &str)] = &[("algarve_like", include_str!("../regions/algarve_like.toml"))];

/// Why a region cannot be used.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RegionError {
    /// The library has no region of that name.
    #[error("no region named `{0}`")]
    Unknown(String),
    /// The text is not a region.
    #[error("not a region: {0}")]
    Toml(String),
    /// A value is outside its range.
    #[error("`{field}` is {value}, not in [{low}, {high}]")]
    Range {
        /// Name of the field.
        field: &'static str,
        /// Its value.
        value: f32,
        /// Least value allowed.
        low: f32,
        /// Largest value allowed.
        high: f32,
    },
    /// A colour is not written `#rrggbb`.
    #[error("`{0}` is not a colour like `#d4a976`")]
    Color(String),
    /// The list of beds is empty.
    #[error("a region needs at least one kind of bed")]
    NoBeds,
    /// The sea cannot get that far in the cells of the grid.
    #[error(
        "`coast.retreat` is {retreat}, but in cells of this size the sea reaches {most} m at most: take larger cells"
    )]
    Retreat {
        /// The retreat of the region.
        retreat: f32,
        /// The farthest that the sea can cut.
        most: f32,
    },
}

/// The rock of a region and what wears it. Lengths in meters, angles in degrees, bearings
/// clockwise from north (`-z`), east being `+x`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// Name of the region.
    pub name: String,
    /// The land behind the coast.
    pub ground: Ground,
    /// How the beds lie.
    pub structure: Structure,
    /// Sets of parallel cracks.
    #[serde(default)]
    pub joints: Vec<JointSet>,
    /// Pipes dissolved in the rock and filled with soft sand.
    pub sinkholes: Sinkholes,
    /// The kinds of beds that the rock is a stack of.
    pub beds: Vec<BedKind>,
    /// The soil on top.
    pub cover: Cover,
    /// What the sea does to it.
    pub coast: Coast,
    /// The sand of the coves.
    pub beach: Beach,
    /// Blocks at the foot of the cliffs.
    pub fallen: Fallen,
}

/// The land behind the coast.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ground {
    /// Mean height over the sea.
    pub height: f32,
    /// Height of its undulations.
    pub relief: f32,
    /// Mean depth of the soil.
    pub soil: f32,
}

/// How the beds lie.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Structure {
    /// Angle of the beds to the level.
    pub dip: f32,
    /// Bearing toward which they go down.
    pub dip_toward: f32,
    /// Height of the folds, from the mean.
    pub fold_height: f32,
    /// Length of a fold.
    pub fold_length: f32,
    /// Mean distance between faults.
    pub fault_spacing: f32,
    /// Largest shift of the beds across a fault.
    pub fault_throw: f32,
    /// Bearing of the faults.
    pub fault_strike: f32,
}

/// A set of upright, parallel cracks.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointSet {
    /// Bearing along which the cracks run.
    pub strike: f32,
    /// Mean distance between them.
    pub spacing: f32,
    /// Width of the crushed rock along one.
    pub width: f32,
    /// Resistance to the sea in it, as a share of that of sound rock.
    pub resistance: f32,
}

/// Pipes dissolved in the rock and filled with soft sand.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sinkholes {
    /// Mean count per hectare.
    pub per_hectare: f32,
    /// Least and largest radius at the top.
    pub radius: [f32; 2],
    /// Radius at sea level as a multiple of that at the top.
    pub bell: f32,
    /// Resistance of the fill to the sea, as a share of that of sound rock.
    pub resistance: f32,
    /// Darkest and lightest colour of the fill.
    pub color: [String; 2],
}

/// One kind of bed.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BedKind {
    /// What it is.
    pub name: String,
    /// Share of the beds that are of this kind.
    pub share: f32,
    /// Least and largest thickness.
    pub thickness: [f32; 2],
    /// Least and largest hardness, from 0 to 1.
    pub hardness: [f32; 2],
    /// Slope to which the weather brings its face.
    pub slope: f32,
    /// How much of its face has solution pits, from 0 to 1.
    pub pits: f32,
    /// Darkest and lightest colour.
    pub color: [String; 2],
}

/// The soil on top.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    /// Slope at which it stands.
    pub slope: f32,
    /// Darkest and lightest colour.
    pub color: [String; 2],
}

/// What the sea does to the rock.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coast {
    /// How far the sea has cut into sound rock that lies open to the swell, about; 320 cells of
    /// the grid at most.
    pub retreat: f32,
    /// Bearing that the swell comes from.
    pub swell_from: f32,
    /// Spread of its bearings on either side.
    pub swell_spread: f32,
    /// Width of the widest roofs that stand, in the weakest and in the most massive rock.
    pub roof_span: [f32; 2],
    /// Height of a vault as a multiple of half its width.
    pub vault: f32,
    /// Least and largest depth of the notch at the waterline.
    pub notch: [f32; 2],
    /// How far the hardest beds stand out from the softest.
    pub ledge: f32,
    /// Fall of the rock platform per meter of retreat.
    pub platform: f32,
}

/// The sand of the coves.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beach {
    /// Share of the area cut by the sea that lies dry under sand.
    pub sand: f32,
    /// Slope of the beach face.
    pub slope: f32,
    /// Height at which the face ends in a nearly level berm.
    pub berm: f32,
    /// Darkest and lightest colour.
    pub color: [String; 2],
}

/// Blocks at the foot of the cliffs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fallen {
    /// Rock falls per 100 m of cliff that still show.
    pub per_100_m: f32,
    /// Least and largest size of a block.
    pub size: [f32; 2],
    /// Median distance that a fall reaches, as a multiple of the height of the cliff.
    pub runout: f32,
}

impl Region {
    /// The region `name` of the library.
    ///
    /// # Errors
    /// [`RegionError::Unknown`] when the library has none of that name.
    pub fn named(name: &str) -> Result<Self, RegionError> {
        let (_, text) = REGIONS
            .iter()
            .find(|(n, _)| *n == name)
            .ok_or_else(|| RegionError::Unknown(name.to_owned()))?;
        Self::from_toml(text)
    }

    /// Names of the regions of the library, sorted.
    pub fn names() -> impl Iterator<Item = &'static str> {
        REGIONS.iter().map(|(name, _)| *name)
    }

    /// Reads and checks the text of a region.
    ///
    /// # Errors
    /// When the text does not parse, or a value is out of its range.
    pub fn from_toml(text: &str) -> Result<Self, RegionError> {
        let region: Self = toml::from_str(text).map_err(|e| RegionError::Toml(e.to_string()))?;
        region.check()?;
        Ok(region)
    }

    /// Fails when a value is out of its range.
    ///
    /// # Errors
    /// [`RegionError`], naming the field.
    pub fn check(&self) -> Result<(), RegionError> {
        let (g, s, c) = (&self.ground, &self.structure, &self.coast);
        within("ground.height", g.height, 4.0, 200.0)?;
        within("ground.relief", g.relief, 0.0, 40.0)?;
        within("ground.soil", g.soil, 0.0, 10.0)?;
        within("structure.dip", s.dip, 0.0, 45.0)?;
        within("structure.dip_toward", s.dip_toward, -360.0, 360.0)?;
        within("structure.fold_height", s.fold_height, 0.0, 30.0)?;
        within("structure.fold_length", s.fold_length, 20.0, 5000.0)?;
        within("structure.fault_spacing", s.fault_spacing, 10.0, 5000.0)?;
        within("structure.fault_throw", s.fault_throw, 0.0, 30.0)?;
        within("structure.fault_strike", s.fault_strike, -360.0, 360.0)?;
        within("coast.retreat", c.retreat, 0.0, 1000.0)?;
        within("coast.swell_from", c.swell_from, -360.0, 360.0)?;
        within("coast.swell_spread", c.swell_spread, 5.0, 180.0)?;
        pair("coast.roof_span", c.roof_span, 0.0, 60.0)?;
        within("coast.vault", c.vault, 0.2, 4.0)?;
        pair("coast.notch", c.notch, 0.0, 6.0)?;
        within("coast.ledge", c.ledge, 0.0, 4.0)?;
        within("coast.platform", c.platform, 0.0, 1.0)?;
        within("beach.sand", self.beach.sand, 0.0, 1.0)?;
        within("beach.slope", self.beach.slope, 0.5, 30.0)?;
        within("beach.berm", self.beach.berm, 0.0, 10.0)?;
        within("fallen.per_100_m", self.fallen.per_100_m, 0.0, 200.0)?;
        pair("fallen.size", self.fallen.size, 0.1, 20.0)?;
        within("fallen.runout", self.fallen.runout, 0.0, 5.0)?;
        within("cover.slope", self.cover.slope, 10.0, 89.0)?;
        self.check_rock()
    }

    fn check_rock(&self) -> Result<(), RegionError> {
        for joint in &self.joints {
            within("joints.strike", joint.strike, -360.0, 360.0)?;
            within("joints.spacing", joint.spacing, 2.0, 1000.0)?;
            within("joints.width", joint.width, 0.0, 20.0)?;
            within("joints.resistance", joint.resistance, 0.01, 1.0)?;
        }
        let holes = &self.sinkholes;
        within("sinkholes.per_hectare", holes.per_hectare, 0.0, 200.0)?;
        pair("sinkholes.radius", holes.radius, 0.5, 60.0)?;
        within("sinkholes.bell", holes.bell, 0.5, 4.0)?;
        within("sinkholes.resistance", holes.resistance, 0.01, 1.0)?;
        if self.beds.is_empty() {
            return Err(RegionError::NoBeds);
        }
        for bed in &self.beds {
            within("beds.share", bed.share, 0.001, 1000.0)?;
            pair("beds.thickness", bed.thickness, 0.05, 100.0)?;
            pair("beds.hardness", bed.hardness, 0.0, 1.0)?;
            within("beds.slope", bed.slope, 10.0, 90.0)?;
            within("beds.pits", bed.pits, 0.0, 1.0)?;
            shades(&bed.color)?;
        }
        shades(&holes.color)?;
        shades(&self.cover.color)?;
        shades(&self.beach.color)?;
        Ok(())
    }
}

fn within(field: &'static str, value: f32, low: f32, high: f32) -> Result<(), RegionError> {
    if (low..=high).contains(&value) {
        return Ok(());
    }
    Err(RegionError::Range {
        field,
        value,
        low,
        high,
    })
}

/// A least and a largest value, in that order.
fn pair(field: &'static str, pair: [f32; 2], low: f32, high: f32) -> Result<(), RegionError> {
    within(field, pair[0], low, high)?;
    within(field, pair[1], pair[0], high)
}

/// Two colours written `#rrggbb`, as sRGB from 0 to 1.
pub(crate) fn shades(pair: &[String; 2]) -> Result<[[f32; 3]; 2], RegionError> {
    Ok([shade(&pair[0])?, shade(&pair[1])?])
}

fn shade(text: &str) -> Result<[f32; 3], RegionError> {
    let wrong = || RegionError::Color(text.to_owned());
    let digits = text.strip_prefix('#').ok_or_else(wrong)?;
    if digits.len() != 6 {
        return Err(wrong());
    }
    let value = u32::from_str_radix(digits, 16).map_err(|_| wrong())?;
    Ok([16, 8, 0].map(|shift| ((value >> shift) & 255) as f32 / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_region_of_the_library_is_valid_and_named_after_its_file() {
        for name in Region::names() {
            let region = Region::named(name).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(region.name, name);
        }
        assert!(matches!(
            Region::named("atlantis"),
            Err(RegionError::Unknown(_))
        ));
    }

    #[test]
    fn wrong_values_are_refused_by_name() {
        let good = Region::named("algarve_like").unwrap();
        let mut region = good.clone();
        region.beds[0].thickness = [2.0, 1.0];
        assert!(matches!(
            region.check(),
            Err(RegionError::Range {
                field: "beds.thickness",
                ..
            })
        ));
        let mut region = good.clone();
        region.cover.color[0] = "ochre".to_owned();
        assert!(matches!(region.check(), Err(RegionError::Color(_))));
        let mut region = good;
        region.beds.clear();
        assert_eq!(region.check(), Err(RegionError::NoBeds));
    }
}
