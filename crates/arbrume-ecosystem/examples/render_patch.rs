//! Renders a patch of a grown ecosystem: simulates the years on the graphics card, grows
//! the variants of each group of trees, and draws the trees of the densest square of
//! `--patch` meters with the young plants under them, at full detail and with textures,
//! on their terrain.
//!
//! ```text
//! cargo run --release -p arbrume-ecosystem --example render_patch -- \
//!     --env <environment folder> --preset <species.json> --lips <patterns folder> \
//!     --model KEY=PRESET ... [--years 700] [--patch 80] --out patch.png
//! ```

use std::path::{Path, PathBuf};

use arbrume_core::mesh::{Material, MeshBuffers, MeshPart, PartKind, TreeMesh};
use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::saplings::{SaplingSettings, instantiate_saplings};
use arbrume_ecosystem::variants::{GroupSettings, GroupedForest, grouped_forest};
use arbrume_ecosystem::young::SaplingGrowth;
use arbrume_ecosystem::{
    Backend, Buffers, Climate, EcosystemData, EcosystemError, EcosystemSimulation, ResourceData,
    Settings,
};
use arbrume_forest::Terrain;
use arbrume_raster::thumbnail::{ThumbnailOptions, render_thumbnail};
use glam::{Mat4, Quat, Vec3};

/// The command line.
#[derive(Debug, Default)]
struct Args {
    env: PathBuf,
    preset: PathBuf,
    lips: Option<PathBuf>,
    models: Vec<(String, String)>,
    years: usize,
    patch: f32,
    out: PathBuf,
}

impl Args {
    fn parse() -> Self {
        let mut args = Self {
            years: 700,
            patch: 80.0,
            ..Self::default()
        };
        let mut words = std::env::args().skip(1);
        while let Some(flag) = words.next() {
            let value = words
                .next()
                .unwrap_or_else(|| panic!("{flag} needs a value"));
            match flag.as_str() {
                "--env" => args.env = value.into(),
                "--preset" => args.preset = value.into(),
                "--lips" => args.lips = Some(value.into()),
                "--years" => args.years = value.parse().expect("--years"),
                "--patch" => args.patch = value.parse().expect("--patch in meters"),
                "--out" => args.out = value.into(),
                "--model" => {
                    let (key, model) = value.split_once('=').expect("--model KEY=PRESET");
                    args.models.push((key.to_owned(), model.to_owned()));
                }
                other => panic!("unknown argument {other}"),
            }
        }
        args
    }
}

/// The lower corner of the square of `side` meters holding the most trees over 10 m.
fn densest(grouped: &GroupedForest, terrain: &Terrain, side: f32) -> [f32; 2] {
    let size = terrain.size();
    let mut best = ([0.0, 0.0], 0);
    let steps = |extent: f32| ((extent - side) / side).max(0.0) as usize;
    for (i, j) in (0..=steps(size[0])).flat_map(|i| (0..=steps(size[1])).map(move |j| (i, j))) {
        let corner = [i as f32 * side, j as f32 * side];
        let tall = |inst: &&arbrume_forest::Instance| {
            let variant = &grouped.forest.library[usize::from(inst.species)].variants
                [usize::from(inst.variant)];
            inside(inst.position, corner, side) && inst.scale * variant.height > 10.0
        };
        let count = grouped.forest.instances.iter().filter(tall).count();
        if count > best.1 {
            best = (corner, count);
        }
    }
    best.0
}

/// Whether `position` is in the square of `side` meters at `corner`.
fn inside(position: [f32; 3], corner: [f32; 2], side: f32) -> bool {
    let (dx, dz) = (position[0] - corner[0], position[2] - corner[1]);
    (0.0..side).contains(&dx) && (0.0..side).contains(&dz)
}

/// Appends `part` moved by `transform` to the part of the same kind in `parts`.
fn append(parts: &mut Vec<MeshPart>, part: &MeshPart, transform: &Mat4) {
    let index = parts
        .iter()
        .position(|p| p.kind == part.kind)
        .unwrap_or_else(|| {
            parts.push(MeshPart {
                buffers: MeshBuffers::default(),
                ..part.clone()
            });
            parts.len() - 1
        });
    let target = &mut parts[index].buffers;
    let first = target.positions.len() as u32;
    let source = &part.buffers;
    let points = source
        .positions
        .iter()
        .map(|p| transform.transform_point3(Vec3::from(*p)).to_array());
    target.positions.extend(points);
    let normals = source.normals.iter().map(|n| {
        transform
            .transform_vector3(Vec3::from(*n))
            .normalize_or_zero()
            .to_array()
    });
    target.normals.extend(normals);
    target
        .indices
        .extend(source.indices.iter().map(|i| i + first));
}

/// The terrain of the square as a mesh part, one quad per 2 m.
fn ground(terrain: &Terrain, corner: [f32; 2], side: f32) -> MeshPart {
    let mut buffers = MeshBuffers::default();
    let cells = (side / 2.0) as u32;
    for (i, j) in (0..=cells).flat_map(|i| (0..=cells).map(move |j| (i, j))) {
        let (x, z) = (corner[0] + i as f32 * 2.0, corner[1] + j as f32 * 2.0);
        buffers.positions.push([x, terrain.height(x, z), z]);
        let [gx, gz] = terrain.gradient(x, z);
        buffers
            .normals
            .push(Vec3::new(-gx, 1.0, -gz).normalize().to_array());
    }
    for (i, j) in (0..cells).flat_map(|i| (0..cells).map(move |j| (i, j))) {
        let at = |a: u32, b: u32| a * (cells + 1) + b;
        let quad = [
            at(i, j),
            at(i, j + 1),
            at(i + 1, j + 1),
            at(i, j),
            at(i + 1, j + 1),
            at(i + 1, j),
        ];
        buffers.indices.extend(quad);
    }
    let material = Material {
        name: "ground".to_owned(),
        base_color: [0.32, 0.30, 0.22, 1.0],
        roughness: 1.0,
        double_sided: true,
        alpha_cutoff: None,
        base_color_texture: None,
        normal_texture: None,
        roughness_texture: None,
    };
    MeshPart {
        kind: PartKind::Bark,
        material,
        buffers,
    }
}

/// The trees of the square, at full detail, and its terrain.
fn patch_mesh(grouped: &GroupedForest, terrain: &Terrain, corner: [f32; 2], side: f32) -> TreeMesh {
    let mut parts = vec![ground(terrain, corner, side)];
    let mut trees = 0;
    for instance in grouped
        .forest
        .instances
        .iter()
        .filter(|i| inside(i.position, corner, side))
    {
        let variant = &grouped.forest.library[usize::from(instance.species)].variants
            [usize::from(instance.variant)];
        let Some(level) = variant.levels.first() else {
            continue;
        };
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::splat(instance.scale),
            Quat::from_array(instance.rotation),
            Vec3::from(instance.position),
        );
        for part in &level.mesh.parts {
            append(&mut parts, part, &transform);
        }
        trees += 1;
    }
    println!("{trees} trees in the patch");
    TreeMesh {
        parts,
        ..TreeMesh::default()
    }
}

fn main() -> Result<(), EcosystemError> {
    let args = Args::parse();
    let mut ecosystem = EcosystemData::from_path(&args.preset)?;
    if let Some(lips) = &args.lips {
        ecosystem.load_lips(lips)?;
    }
    ecosystem.generate_lips();
    for (key, model) in &args.models {
        if let Some(plant) = ecosystem.plants.iter_mut().find(|p| &p.species == key) {
            plant.model.clone_from(model);
        }
    }
    let resources = ResourceData::load_env(&args.env, &Climate::default())?;
    let hf = &resources.height_field;
    let size = [resources.size[0] as f32, resources.size[1] as f32];
    let terrain = Terrain::from_grid([0.0, 0.0], size, hf.nx, hf.ny, hf.field.clone())
        .map_err(|e| EcosystemError::Environment(e.to_string()))?;
    let backend = GpuBackend::new(
        Buffers::new(&resources, &ecosystem)?,
        &GpuOptions::default(),
    )?;
    let mut sim = EcosystemSimulation::new(backend);
    sim.simulate_year(args.years)?;
    let trees = sim.get_tree_instances(&ecosystem)?;
    let mut settings = GroupSettings::default();
    settings.library.textures = true;
    let mut grouped = grouped_forest(&trees, &ecosystem, &terrain, Path::new("."), &settings)?;
    let saplings = SaplingSettings::default();
    let limit = f64::from(Settings::default().limit);
    let plants = instantiate_saplings(sim.backend.state()?, &ecosystem, limit, &saplings);
    let mut library = settings.library;
    library.lod.lod.levels = 1;
    let growth = SaplingGrowth {
        saplings,
        limit,
        light_bands: 2,
        variants: 2,
        seed: 1,
        library,
    };
    grouped.add_saplings(&plants, &ecosystem, &terrain, &growth)?;
    let corner = densest(&grouped, &terrain, args.patch);
    println!("patch at {corner:?}, {} meshes", grouped.unique_meshes());
    let mesh = patch_mesh(&grouped, &terrain, corner, args.patch);
    let options = ThumbnailOptions {
        width: 1600,
        height: 1000,
        azimuth: 30.0,
        elevation: 14.0,
        supersampling: 2,
        ground: false,
        ..ThumbnailOptions::default()
    };
    let image = render_thumbnail(&mesh, &options);
    image
        .write_png(&args.out)
        .map_err(|e| EcosystemError::io(&args.out, &e))?;
    println!("wrote {}", args.out.display());
    Ok(())
}
