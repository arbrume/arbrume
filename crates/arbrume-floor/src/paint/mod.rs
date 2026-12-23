//! Synthesized textures of the forest floor. Each is a pure function of its [`Skin`], so
//! things that share a skin share the same bytes.

mod canvas;
mod fungi;
mod moss;
mod stone;
mod wood;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use arbrume_core::mesh::{Material, MeshBuffers, MeshPart, PartKind, TreeMesh};
use arbrume_core::species::Species;
use arbrume_texture::surface::height_normals;
use arbrume_texture::{Image, TextureError, TextureOptions, load_textures};
use glam::{Vec2, Vec3};
use rayon::prelude::*;

pub use canvas::Canvas;
pub use fungi::{cap_uv, stem_uv, under_uv};
pub use moss::TUFT_CELLS;

use crate::fungi::Fungus;
use crate::rock::Stone;

/// A material with its textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Skin {
    /// Rock with lichens, their amount in quarters.
    Stone(Stone, u8),
    /// The cushion of moss.
    Moss,
    /// Shoots of moss on alpha-masked cards.
    Tufts,
    /// A cut end with its rings.
    Rings,
    /// Fibres of torn or bare wood.
    Grain,
    /// Soil in the roots.
    Soil,
    /// The cap, underside and stem of a mushroom.
    Fungus(Fungus),
}

/// Side of a tile of rock, in meters.
pub const STONE_TILE: f32 = 1.0;
/// Side of a tile of moss, in meters.
pub const MOSS_TILE: f32 = 0.4;

/// Side of a tile of bare wood, in meters.
pub const WOOD_TILE: f32 = 0.5;
/// Side of a tile of soil, in meters.
pub const SOIL_TILE: f32 = 0.6;

/// One texel of a tile.
#[derive(Debug, Clone, Copy)]
pub struct Texel {
    /// Linear colour.
    pub color: Vec3,
    /// Height in meters.
    pub height: f32,
    /// Roughness in `[0, 1]`.
    pub rough: f32,
}

/// The textures made so far.
#[derive(Debug, Default)]
pub struct Skins {
    made: Mutex<HashMap<Skin, Arc<Paint>>>,
    barks: Mutex<HashMap<String, Arc<Paint>>>,
}

/// A material and the mean linear colour of its texture.
#[derive(Debug, Clone)]
pub struct Paint {
    pub material: Material,
    pub mean: Vec3,
}

impl Skins {
    /// The paint of `skin`, synthesized at its first use.
    pub fn get(&self, skin: Skin) -> Arc<Paint> {
        let known = |made: &HashMap<Skin, Arc<Paint>>| made.get(&skin).cloned();
        let lock = || self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(material) = known(&lock()) {
            return material;
        }
        let material = Arc::new(match skin {
            Skin::Stone(stone, lichen) => stone::material(stone, f32::from(lichen) / 4.0),
            Skin::Moss => moss::cushion(),
            Skin::Tufts => moss::tufts(),
            Skin::Rings => wood::rings(),
            Skin::Grain => wood::grain(),
            Skin::Soil => wood::soil(),
            Skin::Fungus(kind) => fungi::paint(kind),
        });
        lock().entry(skin).or_insert(material).clone()
    }

    /// The bark of `species`: the bytes of its textures are those its trees have.
    ///
    /// # Errors
    ///
    /// Returns the error of an image file named by the species.
    pub fn bark(&self, species: &Species) -> Result<Arc<Paint>, TextureError> {
        let key = format!("{}/{:?}", species.name, species.bark);
        let lock = || self.barks.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = lock().get(&key).cloned() {
            return Ok(known);
        }
        let mut bare = species.clone();
        bare.foliage.enabled = false;
        bare.foliage.texture = None;
        let textures = load_textures(&bare, &TextureOptions::default())?;
        let color = Vec3::from(species.bark.material_color());
        let mut mesh = TreeMesh {
            parts: vec![MeshPart {
                kind: PartKind::Bark,
                material: Material {
                    name: "bark".to_owned(),
                    base_color: color.extend(1.0).into(),
                    roughness: species.bark.roughness,
                    double_sided: false,
                    alpha_cutoff: None,
                    base_color_texture: None,
                    normal_texture: None,
                    roughness_texture: None,
                },
                buffers: MeshBuffers::default(),
            }],
            wind: None,
        };
        textures.apply(&mut mesh, species);
        let paint = Arc::new(Paint {
            material: mesh.parts.remove(0).material,
            mean: color,
        });
        Ok(lock().entry(key).or_insert(paint).clone())
    }
}

/// A material that tiles a square of `size` meters with `side` texels a side, from what
/// `texel` gives at a point of the unit square.
fn tile(name: &str, side: u32, size: f32, texel: impl Fn(Vec2) -> Texel + Sync) -> Paint {
    let n = side as usize;
    let texels: Vec<Texel> = (0..n * n)
        .into_par_iter()
        .map(|i| {
            let at = Vec2::new((i % n) as f32, (i / n) as f32) + 0.5;
            texel(at / side as f32)
        })
        .collect();
    let heights: Vec<f32> = texels.iter().map(|t| t.height).collect();
    let step = size / side as f32;
    let normals = height_normals(&heights, n, [step, step], 1.0, true);
    let colors: Vec<Vec3> = texels.iter().map(|t| t.color).collect();
    let rough: Vec<f32> = texels.iter().map(|t| t.rough).collect();
    let mean = colors.iter().sum::<Vec3>() / colors.len() as f32;
    let material = Material {
        name: name.to_owned(),
        base_color: [1.0; 4],
        roughness: 1.0,
        double_sided: false,
        alpha_cutoff: None,
        base_color_texture: Some(Image::albedo(side, &colors, None).to_png()),
        normal_texture: Some(Image::normals(side, &normals).to_png()),
        roughness_texture: Some(Image::grey(side, &rough).to_png()),
    };
    Paint { material, mean }
}
