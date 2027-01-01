//! What stands around a plant: a crown envelope, obstacles and neighbours.
//!
//! [`Surroundings`] is read by the self-organizing mode. Everything is expressed in
//! meters in the frame of the plant: the plant stands at the origin, Y is up.
//!
//! * The **envelope** is the volume the crown may fill. Shoots stop at its surface, and
//!   with space colonization the markers are scattered inside it (Runions et al. 2007).
//!   A **soft** envelope bounds the crown without cutting it: a shoot may step out of it,
//!   but a step that starts outside must come closer, so it passes by one metamer. Leaves
//!   are not shortened, and the crown ends in an uneven fringe instead of a cut surface.
//!   An envelope with a [`Cut`] is clipped with shears: uneven, with a little
//!   regrowth and leaves that stand out of it.
//! * An **occluder** is a volume that blocks growth, casts shade, or both. A wall or the
//!   clip volume of a hedge (Prusinkiewicz et al. 1994) blocks; the crown of a
//!   neighbouring tree only shades.
//!
//! Volumes are analytic [`Shape`]s or a [`VoxelMask`], which is how an arbitrary mesh
//! is passed in once voxelized.
//!
//! # Shade of an occluder
//!
//! The shadow model of Palubicki et al. (2009) lets every metamer darken a pyramid of
//! voxels below it by `a * b^-q` at depth `q`. A solid volume is treated as one opaque
//! layer per depth: a point receives `shade * a * b^-q` for every `q` in `0..=q_max`
//! such that the volume comes within `q` voxels of the point lifted by `q` voxels. This
//! is a coarse rule of this crate with one strength per occluder, not a light
//! simulation.
//!
//! # Light under a canopy
//!
//! The shadow pyramid reaches `q_max` voxels below a metamer, a few meters: the crowns of
//! trees far above a plant cast no shade on it in this model. `canopy_light` stands for
//! such a canopy: the share `I` of the open-sky light that it lets through. Every bud
//! exposure `Q` is multiplied by a factor `L` before `light_exponent` applies, as the
//! canopy takes the same share of the light from every bud and the plant's own shadow
//! the rest.
//!
//! `L` is not `I`. The model has a compensation point: a bud flushes `floor(v)` metamers
//! of its resource `v`, and a seedling, whose one bud sees `Q = C` (`full_exposure`),
//! gets `v = alpha * C^e` (`resource_coefficient`, `light_exponent`). With the usual
//! `alpha = 2`, `C = 1`, a factor under 0.5 grows nothing at all: `forest_grown_broadleaf`
//! in 30 cycles makes a full crown in the open, a bare stem of 30 metamers at `L = 0.5`
//! and none at 0.45, where real shade-tolerant saplings grow at a few percent of the
//! open-sky light. `L` is therefore set so that the resource of the seedling above the
//! one metamer it needs is the share `I` of that in the open:
//! `alpha * (C L)^e - 1 = I * (alpha * C^e - 1)`, with the coefficients of the individual
//! grown ([`Surroundings::exposure_factor`]). `I = 1` is the open; at `I = 0` a
//! single-stem seedling with the Borchert-Honda split grows one metamer a cycle while it
//! has one bud. The rule is derived for that seedling only.
//!
//! Near the compensation point growth is irregular, since a bud whose share falls under
//! one metamer stops: the self-organizing test fixture (Borchert-Honda) at 14 cycles
//! makes 28, 19, 56, 8 and 161 metamers at `I` = 0, 0.02, 0.05, 0.1 and 0.2, then 290,
//! 551 and 1 101 at 0.3, 0.5 and 1. The priority split responds weakly and not
//! monotonically, as the leader takes the resource first: `excurrent_conifer` at 12
//! cycles makes 284, 268, 273, 337, 344 and 420 metamers and reaches 6.98, 6.93, 6.75,
//! 7.37, 7.38 and 7.22 m at `I` = 0, 0.05, 0.1, 0.244, 0.5 and 1.

use crate::distance_field::DistanceField;
use crate::tubes::Tubes;
use crate::water::Water;
use arbrume_core::graph::Aabb;
use arbrume_core::math::DetMath;
use arbrume_core::noise3::gradient3;
use arbrume_core::species::SelfOrganization;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

/// A volume. Analytic shapes are read from configuration files; [`Shape::Voxels`] is
/// built in code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Shape {
    /// A ball.
    Sphere {
        /// Centre.
        center: Vec3,
        /// Radius.
        radius: f32,
    },
    /// An ellipsoid with its axes along X, Y and Z.
    Ellipsoid {
        /// Centre.
        center: Vec3,
        /// Half-extent along each axis.
        radii: Vec3,
    },
    /// An axis-aligned box.
    Box {
        /// Smallest coordinates.
        min: Vec3,
        /// Largest coordinates.
        max: Vec3,
    },
    /// A vertical cylinder.
    Cylinder {
        /// Centre of the bottom disc.
        base: Vec3,
        /// Radius.
        radius: f32,
        /// Height above `base`.
        height: f32,
    },
    /// A vertical cone, apex up.
    Cone {
        /// Centre of the bottom disc.
        base: Vec3,
        /// Radius of the bottom disc.
        radius: f32,
        /// Height of the apex above `base`.
        height: f32,
    },
    /// A length of clipped hedge along X: a prism whose sides lean in from the ground to
    /// the top, with rounded shoulders.
    Hedge {
        /// Centre of the footprint.
        base: Vec3,
        /// Length along X.
        length: f32,
        /// Width along Z at the ground and at the top.
        widths: [f32; 2],
        /// Height of the top above `base`.
        height: f32,
        /// Radius of the shoulders, from 0 for square ones to half the width at the top
        /// for a round top.
        #[serde(default)]
        shoulder: f32,
    },
    /// A clipped ball on a stem, a solid of revolution about the vertical. Its profile is
    /// two half superellipses that meet at the widest level, so that its sides can be
    /// steep and its shoulders square.
    Dome {
        /// Lowest point, on the axis.
        base: Vec3,
        /// Radius at the widest level.
        radius: f32,
        /// Height of the top above `base`.
        height: f32,
        /// Height of the widest level above `base`, as a fraction of `height`.
        #[serde(default = "default_waist")]
        waist: f32,
        /// Exponent of the profile: 2 for an ellipse, more for steeper sides and a flatter
        /// top, 1 for two cones.
        #[serde(default = "default_square")]
        square: f32,
    },
    /// A voxel mask.
    #[serde(skip)]
    Voxels(Arc<VoxelMask>),
    /// A union of tapered capsules, such as the wood of a grown plant.
    #[serde(skip)]
    Tubes(Arc<Tubes>),
}

/// Widest level of a [`Shape::Dome`] given none.
const fn default_waist() -> f32 {
    0.4
}

/// Exponent of a [`Shape::Dome`] given none.
const fn default_square() -> f32 {
    2.5
}

impl Shape {
    /// Whether `point` is inside the volume (boundary included).
    #[must_use]
    pub fn contains(&self, point: Vec3) -> bool {
        match self {
            Self::Voxels(mask) => mask.contains(point),
            Self::Tubes(tubes) => tubes.within(point, 0.0).is_some(),
            _ => self.distance(point) <= 0.0,
        }
    }

    /// Whether the volume comes within `reach` meters of `point`.
    ///
    /// Exact for spheres, boxes and cylinders, a first-order estimate for ellipsoids,
    /// cones and hedges, and for a dome the distance along the line to its middle. A voxel
    /// mask is sampled at `point` and at the eight horizontal offsets of `reach` around it.
    #[must_use]
    pub fn near(&self, point: Vec3, reach: f32) -> bool {
        match self {
            Self::Voxels(mask) => {
                let offsets = [-reach, 0.0, reach];
                offsets.iter().any(|&x| {
                    offsets
                        .iter()
                        .any(|&z| mask.contains(point + Vec3::new(x, 0.0, z)))
                })
            }
            Self::Tubes(tubes) => tubes.within(point, reach).is_some(),
            _ => self.distance(point) <= reach,
        }
    }

    /// Signed distance from `point` to the surface, negative inside. See [`Shape::near`]
    /// for its accuracy. A voxel mask gives minus one voxel edge inside, and outside the
    /// distance to the centre of its nearest filled voxel ([`VoxelMask::distance`]).
    #[must_use]
    pub fn distance(&self, point: Vec3) -> f32 {
        match *self {
            Self::Sphere { center, radius } => point.distance(center) - radius,
            Self::Ellipsoid { center, radii } => {
                let scaled = ((point - center) / radii).length();
                (scaled - 1.0) * radii.min_element()
            }
            Self::Box { min, max } => {
                let outside = (min - point).max(point - max);
                outside.max(Vec3::ZERO).length() + outside.max_element().min(0.0)
            }
            Self::Cylinder {
                base,
                radius,
                height,
            } => {
                let local = point - base;
                let radial = Vec3::new(local.x, 0.0, local.z).length() - radius;
                let vertical = (-local.y).max(local.y - height);
                radial.max(0.0).det_hypot(vertical.max(0.0)) + radial.max(vertical).min(0.0)
            }
            Self::Cone {
                base,
                radius,
                height,
            } => {
                let local = point - base;
                let slope = radius.det_hypot(height);
                let side = Vec3::new(local.x, 0.0, local.z).length() - radius;
                let lateral = (side * height + local.y * radius) / slope;
                lateral.max(-local.y)
            }
            Self::Hedge {
                base,
                length,
                widths,
                height,
                shoulder,
            } => {
                let local = point - base;
                let lean = 0.5 * (widths[0] - widths[1]);
                let out = local.z.abs() - 0.5 * widths[0];
                let side = (out * height + local.y * lean) / height.det_hypot(lean);
                let (across, up) = (side + shoulder, local.y - height + shoulder);
                let round = across.max(0.0).det_hypot(up.max(0.0)) + across.max(up).min(0.0);
                let end = local.x.abs() - 0.5 * length;
                (round - shoulder).max(end).max(-local.y)
            }
            Self::Dome {
                base,
                radius,
                height,
                waist,
                square,
            } => {
                let local = point - base - Vec3::Y * (waist * height);
                let half = height * if local.y < 0.0 { waist } else { 1.0 - waist };
                let across = local.x.det_hypot(local.z) / radius;
                let up = local.y.abs() / half;
                let scaled =
                    (across.det_powf(square) + up.det_powf(square)).det_powf(square.recip());
                if scaled < 1e-3 {
                    return -radius.min(height * waist.min(1.0 - waist));
                }
                local.length() * (1.0 - scaled.recip())
            }
            Self::Voxels(ref mask) => {
                if mask.contains(point) {
                    return -mask.cell;
                }
                mask.distance(point)
            }
            Self::Tubes(ref tubes) => tubes.distance(point),
        }
    }

    /// [`Shape::distance`] when it is at most `limit`, `None` otherwise; cheaper than
    /// the full distance for tubes far from `point`.
    #[must_use]
    pub fn distance_within(&self, point: Vec3, limit: f32) -> Option<f32> {
        match self {
            Self::Tubes(tubes) => tubes.within(point, limit),
            _ => Some(self.distance(point)).filter(|&d| d <= limit),
        }
    }

    /// Bounding box of the volume.
    #[must_use]
    pub fn bounds(&self) -> Aabb {
        match *self {
            Self::Sphere { center, radius } => Aabb {
                min: center - Vec3::splat(radius),
                max: center + Vec3::splat(radius),
            },
            Self::Ellipsoid { center, radii } => Aabb {
                min: center - radii,
                max: center + radii,
            },
            Self::Box { min, max } => Aabb { min, max },
            Self::Cylinder {
                base,
                radius,
                height,
            }
            | Self::Cone {
                base,
                radius,
                height,
            }
            | Self::Dome {
                base,
                radius,
                height,
                ..
            } => Aabb {
                min: base - Vec3::new(radius, 0.0, radius),
                max: base + Vec3::new(radius, height, radius),
            },
            Self::Hedge {
                base,
                length,
                widths,
                height,
                ..
            } => {
                let half = 0.5 * Vec3::new(length, 0.0, widths[0].max(widths[1]));
                Aabb {
                    min: base - half,
                    max: base + half + Vec3::Y * height,
                }
            }
            Self::Voxels(ref mask) => mask.bounds(),
            Self::Tubes(ref tubes) => tubes.bounds(),
        }
    }

    /// Checks that the sizes are positive and every number finite.
    pub(crate) fn validate(&self) -> Result<(), String> {
        let bounds = self.bounds();
        let size = bounds.max - bounds.min;
        if !(bounds.min.is_finite() && bounds.max.is_finite()) {
            return Err(format!("{self:?} has a value that is not finite"));
        }
        if size.min_element() <= 0.0 {
            return Err(format!("{self:?} has no volume"));
        }
        if let Self::Hedge {
            widths, shoulder, ..
        } = *self
            && (!widths.iter().all(|w| w.is_finite() && *w >= 0.0)
                || !(0.0..=0.5 * widths[1]).contains(&shoulder))
        {
            return Err(format!(
                "{self:?} needs finite widths of at least 0 and a shoulder of at most half its top"
            ));
        }
        if let Self::Dome { waist, square, .. } = *self
            && !(waist > 0.0 && waist < 1.0 && square >= 1.0 && square.is_finite())
        {
            return Err(format!(
                "{self:?} needs a waist between 0 and 1 and a finite square of at least 1"
            ));
        }
        Ok(())
    }
}

/// A volume given as a grid of filled and empty cubic voxels.
///
/// The distance from a point to the mask ([`VoxelMask::distance`]) is read from a
/// distance field built the first time it is needed and dropped when a voxel changes.
#[derive(Debug, Clone)]
pub struct VoxelMask {
    origin: Vec3,
    cell: f32,
    size: [u32; 3],
    bits: Vec<u64>,
    /// Distance field of the filled voxels, holding `None` when no voxel is filled.
    field: OnceLock<Option<DistanceField>>,
}

impl PartialEq for VoxelMask {
    /// Masks are equal when they have the same grid and filled voxels.
    fn eq(&self, other: &Self) -> bool {
        self.origin == other.origin
            && self.cell.to_bits() == other.cell.to_bits()
            && self.size == other.size
            && self.bits == other.bits
    }
}

impl VoxelMask {
    /// An empty mask of `size` voxels of edge `cell` meters along X, Y and Z, whose
    /// corner of smallest coordinates is `origin`.
    #[must_use]
    pub fn new(origin: Vec3, cell: f32, size: [u32; 3]) -> Self {
        let count = size.iter().map(|&n| n as usize).product::<usize>();
        Self {
            origin,
            cell,
            size,
            bits: vec![0; count.div_ceil(64)],
            field: OnceLock::new(),
        }
    }

    /// A mask whose voxels are filled where `inside` holds at their centre.
    #[must_use]
    pub fn from_fn(
        origin: Vec3,
        cell: f32,
        size: [u32; 3],
        mut inside: impl FnMut(Vec3) -> bool,
    ) -> Self {
        let mut mask = Self::new(origin, cell, size);
        let [nx, ny, nz] = size;
        let voxels =
            (0..nz).flat_map(|z| (0..ny).flat_map(move |y| (0..nx).map(move |x| [x, y, z])));
        for voxel in voxels {
            let [x, y, z] = voxel.map(|v| v as f32);
            if inside(origin + (Vec3::new(x, y, z) + 0.5) * cell) {
                mask.set(voxel, true);
            }
        }
        mask
    }

    /// Number of voxels along X, Y and Z.
    #[must_use]
    pub const fn size(&self) -> [u32; 3] {
        self.size
    }

    /// Edge of a voxel, in meters.
    #[must_use]
    pub const fn cell(&self) -> f32 {
        self.cell
    }

    /// Bit index of `voxel`, or `None` outside the grid.
    fn index(&self, voxel: [u32; 3]) -> Option<usize> {
        let inside = voxel.iter().zip(&self.size).all(|(v, n)| v < n);
        let [x, y, z] = voxel.map(|v| v as usize);
        let [nx, ny, _] = self.size.map(|n| n as usize);
        inside.then(|| (z * ny + y) * nx + x)
    }

    /// Fills or empties `voxel`. Voxels outside the grid are ignored.
    pub fn set(&mut self, voxel: [u32; 3], filled: bool) {
        if let Some(index) = self.index(voxel) {
            self.field = OnceLock::new();
            let bit = 1_u64 << (index % 64);
            if filled {
                self.bits[index / 64] |= bit;
            } else {
                self.bits[index / 64] &= !bit;
            }
        }
    }

    /// Whether `voxel` is filled; `false` outside the grid.
    #[must_use]
    pub fn get(&self, voxel: [u32; 3]) -> bool {
        self.index(voxel)
            .is_some_and(|index| self.bits[index / 64] >> (index % 64) & 1 == 1)
    }

    /// The filled voxels, by increasing Z, then Y, then X.
    pub fn filled(&self) -> impl Iterator<Item = [u32; 3]> + '_ {
        let [nx, ny, nz] = self.size;
        let voxels =
            (0..nz).flat_map(move |z| (0..ny).flat_map(move |y| (0..nx).map(move |x| [x, y, z])));
        voxels.filter(|&voxel| self.get(voxel))
    }

    /// Whether `point` lies in a filled voxel.
    #[must_use]
    pub fn contains(&self, point: Vec3) -> bool {
        let local = ((point - self.origin) / self.cell).floor();
        if local.min_element() < 0.0 {
            return false;
        }
        self.get([local.x as u32, local.y as u32, local.z as u32])
    }

    /// Distance from `point` to the centre of the nearest filled voxel: exact at the
    /// centres of the voxels, interpolated between them, and outside the grid the
    /// distance to the nearest centre on its boundary added. It falls as `point` comes
    /// closer to the filled voxels from any side, wherever the mask lies.
    /// [`f32::MAX`] when no voxel is filled.
    #[must_use]
    pub fn distance(&self, point: Vec3) -> f32 {
        let field = self.field.get_or_init(|| {
            DistanceField::new(self.size, |index| {
                self.bits[index / 64] >> (index % 64) & 1 == 1
            })
        });
        field.as_ref().map_or(f32::MAX, |field| {
            field.sample((point - self.origin) / self.cell) * self.cell
        })
    }

    /// Bounding box of the grid.
    #[must_use]
    pub fn bounds(&self) -> Aabb {
        let size = Vec3::new(
            self.size[0] as f32,
            self.size[1] as f32,
            self.size[2] as f32,
        );
        Aabb {
            min: self.origin,
            max: self.origin + size * self.cell,
        }
    }
}

/// A volume that blocks growth, casts shade, or both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Occluder {
    /// The volume.
    #[serde(flatten)]
    pub shape: Shape,
    /// No shoot enters the volume.
    #[serde(default = "yes")]
    pub blocks: bool,
    /// Strength of the shade the volume casts, as a multiple of the shadow of one
    /// metamer per layer (see the [module documentation](self)). 0 casts none.
    #[serde(default = "one")]
    pub shade: f32,
}

const fn yes() -> bool {
    true
}

const fn one() -> f32 {
    1.0
}

impl Occluder {
    /// A solid obstacle: blocks growth and casts shade of strength 1.
    #[must_use]
    pub const fn obstacle(shape: Shape) -> Self {
        Self {
            shape,
            blocks: true,
            shade: 1.0,
        }
    }

    /// A neighbouring crown: casts shade of strength `shade` and lets shoots through.
    #[must_use]
    pub const fn neighbour(shape: Shape, shade: f32) -> Self {
        Self {
            shape,
            blocks: false,
            shade,
        }
    }
}

/// How shears leave the surface of an envelope. The envelope is moved out or in by a
/// smooth noise, and shoots pass it by an uneven length that has grown since the cut.
/// Leaves may stand out of it by half their reach.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cut {
    /// Depth in meters of the lumps and hollows of a cut by hand.
    pub relief: f32,
    /// Distance in meters from one lump to the next.
    pub relief_size: f32,
    /// Longest regrowth past the cut, in meters.
    pub regrowth: f32,
    /// Seed of both noises. Plants in the same envelope need the same one.
    pub seed: u64,
    /// Cuts repeated while the plant grows; `None` for a plant that grows up to the
    /// surface and stops there, `regrowth` being then drawn from a noise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim: Option<Trim>,
}

/// Cuts repeated while a plant grows, the last one at its final age. Between two cuts
/// the shoots grow freely past the envelope; each cut removes what is past its line and
/// wakes the buds behind (see [`crate::shears`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trim {
    /// Age in cycles before which the plant is never cut.
    pub first: u16,
    /// Cycles from one cut to the next.
    pub every: u16,
    /// Distance in meters by which the line moves out at each cut. The last one is the
    /// envelope.
    pub rise: f32,
}

impl Default for Trim {
    fn default() -> Self {
        Self {
            first: 3,
            every: 1,
            rise: 0.012,
        }
    }
}

impl Trim {
    /// Number of cuts still to come after the one that ends `cycle`, for a plant grown to
    /// `age`; `None` when no cut is due.
    pub(crate) fn cuts_after(self, cycle: u16, age: u16) -> Option<u16> {
        let left = age.saturating_sub(cycle + 1);
        (cycle + 1 >= self.first && left.is_multiple_of(self.every)).then(|| left / self.every)
    }
}

/// Width in meters of a tuft of regrowth.
const TUFT: f32 = 0.15;

impl Default for Cut {
    fn default() -> Self {
        Self {
            relief: 0.05,
            relief_size: 1.0,
            regrowth: 0.08,
            seed: 0,
            trim: None,
        }
    }
}

impl Cut {
    /// How far past the envelope shoots may stand at `point`, in meters; negative in a
    /// hollow.
    #[must_use]
    pub fn margin(&self, point: Vec3) -> f32 {
        let lump = gradient3(point / self.relief_size, self.seed);
        if self.trim.is_some() {
            return self.relief * lump;
        }
        let tuft = gradient3(point / TUFT, self.seed.wrapping_add(1)).clamp(0.0, 1.0);
        self.relief * lump + self.regrowth * tuft
    }

    /// How far past the envelope the plant stands at `point` at most, regrowth included.
    fn reach(&self, point: Vec3) -> f32 {
        self.margin(point) + self.trim.map_or(0.0, |_| self.regrowth)
    }

    /// Checks that the lengths are finite and not negative.
    fn validate(&self) -> Result<(), String> {
        let rise = self.trim.map_or(0.0, |trim| trim.rise);
        let lengths = [self.relief, self.relief_size, self.regrowth, rise];
        let sized = lengths.iter().all(|l| l.is_finite() && *l >= 0.0) && self.relief_size > 0.0;
        if sized && self.trim.is_none_or(|trim| trim.every > 0) {
            return Ok(());
        }
        Err(format!(
            "{self:?} needs finite lengths of at least 0, a relief_size and an every above 0"
        ))
    }
}

/// Envelope and occluders around one plant. See the [module documentation](self).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Surroundings {
    /// Volume the crown may fill; `None` for no limit.
    pub envelope: Option<Shape>,
    /// Shoots may step out of the envelope by one metamer and leaves are not shortened to
    /// it. It still bounds the crown, and holds the markers of species that sense space.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub soft_envelope: bool,
    /// The envelope is cut with shears; `None` for an exact surface, which no leaf
    /// passes. Not for a soft envelope.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
    /// Volumes that block growth or cast shade.
    pub occluders: Vec<Occluder>,
    /// Water the plant stands in, read by aquatic species only; `None` for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub water: Option<Water>,
    /// Share of the open-sky light a canopy far above the plant lets through, in
    /// `[0, 1]`; `None` for open sky. Read by the self-organizing mode only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canopy_light: Option<f32>,
}

impl Surroundings {
    /// Open ground: no envelope, no occluder.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            envelope: None,
            occluders: Vec::new(),
            water: None,
            canopy_light: None,
            soft_envelope: false,
            cut: None,
        }
    }

    /// Whether `point` is inside `envelope` as the cut leaves it.
    fn encloses(&self, envelope: &Shape, point: Vec3) -> bool {
        self.cut.map_or_else(
            || envelope.contains(point),
            |cut| envelope.distance(point) <= cut.margin(point),
        )
    }

    /// The cuts repeated while the plant grows, if any.
    pub(crate) fn trim(&self) -> Option<Trim> {
        self.envelope.as_ref().and(self.cut)?.trim
    }

    /// Distance from `point` to the line of the cut that `left` more cuts follow,
    /// positive for a point the shears remove.
    pub(crate) fn past_cut(&self, point: Vec3, left: u16) -> f32 {
        let (Some(envelope), Some(cut)) = (&self.envelope, &self.cut) else {
            return f32::NEG_INFINITY;
        };
        let rise = cut.trim.map_or(0.0, |trim| trim.rise);
        envelope.distance(point) - cut.margin(point) + rise * f32::from(left)
    }

    /// Factor `L` of the exposure of every bud of a plant with the coefficients of
    /// `model` under `canopy_light` (see the [module documentation](self)); 1 under open
    /// sky, or for a model that would not grow in the open either.
    #[must_use]
    pub fn exposure_factor(&self, model: &SelfOrganization) -> f32 {
        let Some(light) = self.canopy_light else {
            return 1.0;
        };
        let (alpha, full) = (model.resource_coefficient, model.full_exposure);
        let exponent = model.light_exponent;
        let open = alpha * full.det_powf(exponent);
        if !(open > 1.0 && full > 0.0) {
            return 1.0;
        }
        // The margin keeps a seedling in the dark above one metamer through rounding.
        let resource = (1.0 + light.clamp(0.0, 1.0) * (open - 1.0)).max(1.0 + 16.0 * f32::EPSILON);
        ((resource / alpha).det_powf(exponent.recip()) / full).clamp(0.0, 1.0)
    }

    /// `true` when there is neither envelope nor occluder. Water blocks nothing and is
    /// not counted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.envelope.is_none() && self.occluders.is_empty()
    }

    /// Whether `point` is closed to growth: outside an envelope that is not soft, or
    /// inside a blocking occluder.
    #[must_use]
    pub fn blocked(&self, point: Vec3) -> bool {
        let outside = self
            .envelope
            .as_ref()
            .is_some_and(|envelope| !self.soft_envelope && !self.encloses(envelope, point));
        outside || self.obstructed(point)
    }

    /// Whether `point` is at most `reach` meters out of the envelope as the cut leaves it.
    pub(crate) fn within(&self, point: Vec3, reach: f32) -> bool {
        self.envelope.as_ref().is_none_or(|envelope| {
            self.encloses(envelope, point)
                || envelope.distance(point) <= reach + self.cut.map_or(0.0, |c| c.reach(point))
        })
    }

    /// Whether `point` is inside a blocking occluder.
    pub(crate) fn obstructed(&self, point: Vec3) -> bool {
        self.occluders
            .iter()
            .any(|occluder| occluder.blocks && occluder.shape.contains(point))
    }

    /// Whether a shoot may not step from `from` to `to`: `to` is inside a blocking
    /// occluder, or the step leaves an envelope that is not soft. A step that starts
    /// outside the envelope is allowed as long as it comes closer to it, so a trunk can
    /// rise into a crown envelope that floats above the ground. An envelope kept by
    /// repeated cuts stops no step.
    #[must_use]
    pub fn blocks_step(&self, from: Vec3, to: Vec3) -> bool {
        if self.obstructed(to) {
            return true;
        }
        let Some(envelope) = self.envelope.as_ref().filter(|_| self.trim().is_none()) else {
            return false;
        };
        if self.encloses(envelope, to) {
            return false;
        }
        if self.encloses(envelope, from) {
            return !self.soft_envelope;
        }
        envelope.distance(to) >= envelope.distance(from)
    }

    /// Shade the occluders cast on `point`, for voxels of edge `cell` and the shadow
    /// `weights[q]` of one metamer at depth `q`.
    #[must_use]
    pub fn shade(&self, point: Vec3, cell: f32, weights: &[f32]) -> f32 {
        let mut shade = 0.0;
        for occluder in self.occluders.iter().filter(|o| o.shade > 0.0) {
            for (depth, weight) in weights.iter().enumerate() {
                let reach = depth as f32 * cell;
                if occluder.shape.near(point + Vec3::Y * reach, reach) {
                    shade += occluder.shade * weight;
                }
            }
        }
        shade
    }

    /// Checks every volume and strength.
    ///
    /// # Errors
    ///
    /// Returns a message naming the first volume without a positive, finite size, or the
    /// first shade that is negative or not finite.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(envelope) = &self.envelope {
            envelope.validate()?;
        }
        if let Some(cut) = &self.cut {
            cut.validate()?;
            if self.envelope.is_none() || self.soft_envelope {
                return Err("a cut needs an envelope that is not soft".to_owned());
            }
        }
        for occluder in &self.occluders {
            occluder.shape.validate()?;
            if !(occluder.shade >= 0.0 && occluder.shade.is_finite()) {
                return Err(format!("shade {} is not a positive number", occluder.shade));
            }
        }
        if let Some(light) = self.canopy_light
            && !(0.0..=1.0).contains(&light)
        {
            return Err(format!("canopy_light {light} is not in [0, 1]"));
        }
        self.water.as_ref().map_or(Ok(()), Water::validate)
    }
}

#[cfg(test)]
mod tests {
    use super::{Cut, Occluder, Shape, Surroundings, Trim, VoxelMask};
    use glam::Vec3;

    #[test]
    fn cuts_end_at_the_final_age_and_the_line_rises_to_the_envelope() {
        let trim = Trim {
            first: 4,
            every: 3,
            rise: 0.1,
        };
        let due: Vec<_> = (0..10).map(|cycle| trim.cuts_after(cycle, 10)).collect();
        let none = None;
        let expected = [
            none,
            none,
            none,
            Some(2),
            none,
            none,
            Some(1),
            none,
            none,
            Some(0),
        ];
        assert_eq!(due, expected);
        let around = Surroundings {
            envelope: Some(Shape::Sphere {
                center: Vec3::ZERO,
                radius: 1.0,
            }),
            cut: Some(Cut {
                relief: 0.0,
                trim: Some(trim),
                ..Cut::default()
            }),
            ..Surroundings::none()
        };
        around.validate().unwrap();
        assert!(!around.blocks_step(Vec3::X * 0.9, Vec3::X * 1.4));
        assert!((around.past_cut(Vec3::X, 0)).abs() < 1e-6);
        assert!((around.past_cut(Vec3::X, 2) - 0.2).abs() < 1e-6);
        let never = Trim { every: 0, ..trim };
        let broken = Surroundings {
            cut: around.cut.map(|cut| Cut {
                trim: Some(never),
                ..cut
            }),
            ..around
        };
        assert!(broken.validate().is_err());
    }
    use std::sync::Arc;

    fn shapes() -> Vec<Shape> {
        vec![
            Shape::Sphere {
                center: Vec3::new(0.0, 2.0, 0.0),
                radius: 1.5,
            },
            Shape::Ellipsoid {
                center: Vec3::new(0.0, 2.0, 0.0),
                radii: Vec3::new(1.0, 2.0, 1.5),
            },
            Shape::Box {
                min: Vec3::new(-1.0, 0.0, -2.0),
                max: Vec3::new(1.0, 3.0, 2.0),
            },
            Shape::Cylinder {
                base: Vec3::ZERO,
                radius: 1.0,
                height: 4.0,
            },
            Shape::Cone {
                base: Vec3::ZERO,
                radius: 2.0,
                height: 4.0,
            },
            Shape::Hedge {
                base: Vec3::ZERO,
                length: 3.0,
                widths: [1.2, 0.8],
                height: 2.0,
                shoulder: 0.3,
            },
            Shape::Dome {
                base: Vec3::Y * 0.5,
                radius: 2.0,
                height: 4.0,
                waist: 0.4,
                square: 3.0,
            },
        ]
    }

    #[test]
    fn shapes_contain_their_centre_and_not_far_points() {
        for shape in shapes() {
            let bounds = shape.bounds();
            let inside = Vec3::new(0.0, 1.5, 0.0);
            assert!(shape.contains(inside), "{shape:?}");
            assert!(!shape.contains(bounds.max + Vec3::ONE), "{shape:?}");
            assert!(!shape.contains(bounds.min - Vec3::ONE), "{shape:?}");
            assert!(shape.near(bounds.max + Vec3::splat(0.1), 5.0));
            assert!(shape.distance(inside) < 0.0);
        }
    }

    #[test]
    fn a_dome_has_steep_sides_and_a_tucked_in_foot() {
        let dome = &shapes()[6];
        for (point, inside) in [
            ([1.99, 2.1, 0.0], true),
            ([2.01, 2.1, 0.0], false),
            ([1.75, 3.5, 0.0], true),
            ([0.0, 4.49, 0.0], true),
            ([0.0, 4.51, 0.0], false),
            ([1.75, 0.8, 0.0], false),
            ([0.0, 0.51, 0.0], true),
            ([0.0, 0.49, 0.0], false),
        ] {
            assert_eq!(dome.contains(Vec3::from(point)), inside, "{point:?}");
        }
        let round = Shape::Dome {
            base: Vec3::ZERO,
            radius: 1.0,
            height: 2.0,
            waist: 0.5,
            square: 2.0,
        };
        let ball = Shape::Sphere {
            center: Vec3::Y,
            radius: 1.0,
        };
        for point in [Vec3::Y, Vec3::new(0.3, 1.4, 0.2), Vec3::new(2.0, 3.0, -1.0)] {
            assert!((round.distance(point) - ball.distance(point)).abs() < 1e-3);
        }
        for (waist, square) in [(0.0, 2.0), (1.0, 2.0), (0.5, 0.5), (0.5, f32::NAN)] {
            let bad = Shape::Dome {
                base: Vec3::ZERO,
                radius: 1.0,
                height: 2.0,
                waist,
                square,
            };
            assert!(bad.validate().is_err(), "{waist} {square}");
        }
    }

    #[test]
    fn a_cut_moves_the_surface_by_no_more_than_its_lengths() {
        let cut = Cut::default();
        let margins: Vec<f32> = (0..4000)
            .map(|i| cut.margin(Vec3::new(0.137, 0.071, 0.113) * i as f32))
            .collect();
        let (low, high) =
            (margins.iter()).fold((0.0_f32, 0.0_f32), |(l, h), &m| (l.min(m), h.max(m)));
        assert!(low < -0.02 && low > -1.2 * cut.relief, "{low}");
        assert!(
            high > 0.05 && high < 1.2 * cut.relief + cut.regrowth,
            "{high}"
        );
        let around = |envelope, soft_envelope| Surroundings {
            envelope,
            soft_envelope,
            cut: Some(cut),
            ..Surroundings::none()
        };
        assert!(around(Some(shapes()[6].clone()), false).validate().is_ok());
        assert!(around(Some(shapes()[6].clone()), true).validate().is_err());
        assert!(around(None, false).validate().is_err());
    }

    #[test]
    fn cone_narrows_to_its_apex() {
        let cone = &shapes()[4];
        assert!(cone.contains(Vec3::new(1.9, 0.05, 0.0)));
        assert!(!cone.contains(Vec3::new(1.9, 1.0, 0.0)));
        assert!(cone.contains(Vec3::new(0.0, 3.9, 0.0)));
        assert!(!cone.contains(Vec3::new(0.0, 4.1, 0.0)));
        assert!(!cone.contains(Vec3::new(0.0, -0.1, 0.0)));
    }

    #[test]
    fn hedge_leans_in_and_has_round_shoulders() {
        let hedge = &shapes()[5];
        for (point, inside) in [
            ([1.4, 0.01, 0.58], true),
            ([1.6, 0.5, 0.0], false),
            ([0.0, 1.0, 0.48], true),
            ([0.0, 1.0, 0.52], false),
            ([0.0, 1.99, 0.05], true),
            ([0.0, 1.98, 0.38], false),
            ([0.0, -0.01, 0.0], false),
        ] {
            assert_eq!(hedge.contains(Vec3::from(point)), inside, "{point:?}");
        }
        let square = |widths, shoulder| Shape::Hedge {
            base: Vec3::ZERO,
            length: 3.0,
            widths,
            height: 2.0,
            shoulder,
        };
        assert!(square([1.2, 0.8], 0.0).contains(Vec3::new(0.0, 1.98, 0.39)));
        assert!(square([1.2, 0.8], 0.4).validate().is_ok());
        assert!(square([1.2, 0.8], 0.5).validate().is_err());
        assert!(square([1.2, -0.8], 0.0).validate().is_err());
        assert!(square([f32::NAN, 0.8], 0.0).validate().is_err());
    }

    #[test]
    fn voxel_mask_matches_the_function_it_samples() {
        let ball = |p: Vec3| p.distance(Vec3::splat(1.0)) < 0.8;
        let mask = VoxelMask::from_fn(Vec3::ZERO, 0.1, [20, 20, 20], ball);
        assert!(mask.contains(Vec3::splat(1.0)));
        assert!(!mask.contains(Vec3::splat(0.05)));
        assert!(!mask.contains(Vec3::splat(-0.5)) && !mask.contains(Vec3::splat(2.5)));
        let filled = mask.filled().count();
        assert!(filled > 1900 && filled < 2400, "{filled}");
        assert!(mask.filled().all(|voxel| mask.get(voxel)));
        let shape = Shape::Voxels(Arc::new(mask));
        assert!(shape.contains(Vec3::new(1.0, 1.0, 1.5)));
        assert!(shape.near(Vec3::new(2.0, 1.0, 1.0), 0.4));
        assert!(!shape.near(Vec3::new(3.0, 1.0, 1.0), 0.4));
    }

    #[test]
    fn blocking_and_shade() {
        let wall = Shape::Box {
            min: Vec3::new(1.0, 0.0, -5.0),
            max: Vec3::new(1.5, 4.0, 5.0),
        };
        let surroundings = Surroundings {
            envelope: Some(Shape::Sphere {
                center: Vec3::ZERO,
                radius: 10.0,
            }),
            occluders: vec![Occluder::obstacle(wall)],
            water: None,
            canopy_light: None,
            soft_envelope: false,
            cut: None,
        };
        surroundings.validate().unwrap();
        assert!(surroundings.blocked(Vec3::new(1.2, 1.0, 0.0)));
        assert!(surroundings.blocked(Vec3::new(0.0, 11.0, 0.0)));
        assert!(!surroundings.blocked(Vec3::new(0.0, 1.0, 0.0)));
        let (inside, beyond) = (Vec3::new(0.0, 9.5, 0.0), Vec3::new(0.0, 10.5, 0.0));
        assert!(surroundings.blocks_step(inside, beyond));
        assert!(!surroundings.blocks_step(Vec3::new(0.0, 12.0, 0.0), beyond));
        assert!(surroundings.blocks_step(beyond, Vec3::new(0.0, 12.0, 0.0)));
        assert!(surroundings.blocks_step(Vec3::new(0.5, 1.0, 0.0), Vec3::new(1.2, 1.0, 0.0)));
        assert!(!surroundings.blocks_step(Vec3::ZERO, Vec3::Y));
        let weights = [0.2, 0.1, 0.05, 0.025];
        let beside = surroundings.shade(Vec3::new(0.5, 0.5, 0.0), 0.5, &weights);
        let far = surroundings.shade(Vec3::new(-6.0, 0.5, 0.0), 0.5, &weights);
        let above = surroundings.shade(Vec3::new(0.5, 6.0, 0.0), 0.5, &weights);
        assert!(beside > 0.0 && far == 0.0 && above == 0.0);
    }

    #[test]
    fn surroundings_parse_from_toml() {
        let text = r#"
            envelope = { shape = "ellipsoid", center = [0.0, 3.0, 0.0], radii = [2.0, 3.0, 2.0] }
            [[occluders]]
            shape = "box"
            min = [1.0, 0.0, -4.0]
            max = [1.3, 3.0, 4.0]
            [[occluders]]
            shape = "sphere"
            center = [-4.0, 5.0, 0.0]
            radius = 2.5
            blocks = false
            shade = 3.0
        "#;
        let surroundings: Surroundings = toml::from_str(text).unwrap();
        surroundings.validate().unwrap();
        assert_eq!(surroundings.occluders.len(), 2);
        assert!(surroundings.occluders[0].blocks && !surroundings.occluders[1].blocks);
        let empty = Shape::Sphere {
            center: Vec3::ZERO,
            radius: 0.0,
        };
        let bad = Surroundings {
            envelope: Some(empty),
            occluders: Vec::new(),
            water: None,
            canopy_light: None,
            soft_envelope: false,
            cut: None,
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn the_canopy_shares_the_light_above_the_compensation_point() {
        let model = arbrume_core::species::SelfOrganization::default();
        let open = model.resource_coefficient * model.full_exposure;
        let under = |light: f32| Surroundings {
            canopy_light: Some(light),
            ..Surroundings::none()
        };
        assert!((Surroundings::none().exposure_factor(&model) - 1.0).abs() < 1e-6);
        assert!((under(1.0).exposure_factor(&model) - 1.0).abs() < 1e-6);
        let seedling = |light: f32| open * under(light).exposure_factor(&model);
        assert!(seedling(0.0) >= 1.0 && seedling(0.0) < 1.0 + 1e-5);
        assert!((seedling(0.25) - 1.0 - 0.25 * (open - 1.0)).abs() < 1e-5);
        assert!(seedling(0.1) < seedling(0.3));
    }
}
