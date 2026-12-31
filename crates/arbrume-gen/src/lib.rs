//! One-call generation pipeline: species and seed in, plant graph and mesh out.
//!
//! ```
//! use arbrume_gen::{GenParams, generate, preset};
//!
//! let species = preset("shrub").unwrap();
//! let plant = generate(&species, &GenParams::new(7, 4)).unwrap();
//! assert!(plant.stats.triangles > 0);
//! assert_eq!(plant.stats.nodes, plant.graph.node_count());
//! ```
//!
//! # Pieces
//!
//! * [`generate`] grows a plant with `arbrume-grow` and meshes it with `arbrume-mesh`.
//! * [`Generator`] does the same while keeping the working memory of the mesher, and
//!   with [`Generator::generate_into`] the mesh buffers, from one plant to the next.
//! * [`generate_many`] and [`run_batch`] spread a batch over the current `rayon` thread
//!   pool, one [`Generator`] per thread, results in input order.
//! * [`Sampler`] turns a base seed, an index and distributions of age and scale into the
//!   [`GenParams`] of one plant of a dataset.
//! * [`RandomSampler`] draws a varied individual of a random preset for each index,
//!   within a triangle budget.
//! * [`presets`] are species files embedded in the library; [`species_with_overrides`]
//!   changes fields of a species file by dotted path before it is parsed.
//! * [`Generator::generate_group`] grows a stand of plants of any species together, so
//!   that they shade one another, and meshes each in its own frame.
//! * [`GenParams::with_surroundings`] places the plant in an envelope, next to obstacles
//!   or under neighbours ([`Surroundings`]); species in the self-organizing mode respond.
//! * [`GenParams::with_guides`] steers the growth with painted strokes ([`Guides`]):
//!   crown markers, limbs that axes follow, erased volumes and freezes.
//! * [`GenParams::with_snow`] bends the branches of the grown plant under [`Snow`], and
//!   [`Generator::under_snow`] does it to a plant generated without, any number of times.
//! * [`settle_guests`] places the plants that live on another, the `[[guests]]` of its
//!   species: mistletoe, witches' brooms. Every generating method does it.
//! * [`size`] and [`sizes`] grow a plant without meshing it and measure its height,
//!   spread and crown base, at one age or several.
//! * [`Generator::timeline`] and [`Generator::frame`] mesh one grown plant at several
//!   ages, for growth sequences.
//! * [`Generator::set_textures`] gives every mesh the procedural bark and leaf textures
//!   of its species, synthesized once per species by a shared [`TextureCache`].
//! * [`metadata`] is the JSON stored in the `extras` of an exported file, enough to
//!   generate the same plant again.
//!
//! # Determinism
//!
//! A plant depends only on the species, its [`GenParams`] and the version of the crates.
//! A batch gives the same plants whatever the number of threads, and the same as calling
//! [`generate`] on each job in turn: each job is computed by one thread from its own
//! inputs, and a [`Generator`] never carries state from one plant into the next.

#![forbid(unsafe_code)]

mod batch;
mod group;
mod guests;
mod guided;
mod lods;
mod metadata;
mod overrides;
mod params;
mod plant;
mod presets;
mod random;
mod rooted;
mod sample;
mod size;
mod snowed;
mod timeline;

pub use arbrume_grow::{Ground, HeightField, Resource, Soil};
pub use arbrume_grow::{
    GuideReport, Guides, Occluder, Shape, Snow, Stroke, StrokeKind, StrokeReport, Surroundings,
    VoxelMask, Water,
};
pub use arbrume_lod::{BillboardMethod, BillboardOptions, ImpostorOptions};
pub use arbrume_mesh::{Junctions, LeafInstance, LeafInstances, LodOptions};
pub use arbrume_texture::{SpeciesTextures, TextureCache, TextureOptions, textured_species};
pub use batch::{Budget, Generator, generate, generate_many, run_batch};
pub use group::GroupEntry;
pub use guests::{PlantGuest, guest_species, settle_guests};
pub use lods::{ImpostorLayout, LodKind, LodMesh, LodSettings};
pub use metadata::{GENERATOR, VERSION, metadata};
pub use overrides::species_with_overrides;
pub use params::{GenError, GenParams};
pub use plant::{Bounds, Plant, Stats, Timings};
pub use presets::{preset, preset_toml, presets};
pub use random::{RANDOM_BUDGET, RANDOM_QUALITY, RandomPick, RandomSampler};
pub use sample::{Distribution, Sampler, plant_seed};
pub use size::{Size, size, sizes};
pub use timeline::Timeline;
