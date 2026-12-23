//! `arbrume floor`: rocks, stumps, fallen trunks and mushrooms of the forest floor.
//!
//! Parameters are `field=value` pairs of the parameter structs of `arbrume-floor`, with
//! TOML values; a bare word is a string. One thing is made per seed: a `.glb` with all its
//! levels when `--out` is given, a row of the picture when `--sheet` is.

use std::path::{Path, PathBuf};

use arbrume_core::species::Species;
use arbrume_floor::{BracketParams, Floor, LogParams, MushroomParams, RockParams, StumpParams};
use arbrume_gen::{LodKind, LodMesh};
use arbrume_raster::{Background, Bounds, Camera, Ground, Image, Lighting, Renderer, Scene};
use clap::{Args, ValueEnum};
use glam::Vec3;
use rayon::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::json;
use toml::{Table, Value};

use crate::error::CliError;
use crate::lods::{LodConfig, write_chain_file};
use crate::sheet::paste;
use crate::source::resolve;

/// The things that can be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Thing {
    /// A boulder, block, slab or cobble.
    Rock,
    /// The stump of a felled or broken tree.
    Stump,
    /// A trunk lying on the ground.
    Log,
    /// A group of mushrooms on the ground.
    Mushrooms,
    /// Bracket fungi for the trunk of a standing tree.
    Brackets,
}

/// Arguments of `arbrume floor`.
#[derive(Debug, Args)]
pub struct FloorArgs {
    /// What to make.
    thing: Thing,
    /// Parameters, such as `size=0.8 moss=0.5` (see docs/floor.md).
    #[arg(value_name = "FIELD=VALUE")]
    set: Vec<String>,
    /// Species of a stump or a log: a preset, a species of a pack or a file.
    #[arg(long, default_value = "spruce_like")]
    species: String,
    /// Number of things, with seeds from that of the parameters on.
    #[arg(long, default_value_t = 1)]
    count: u64,
    /// Directory for one .glb per thing, with all its levels.
    #[arg(long, value_name = "DIR", required_unless_present = "sheet")]
    out: Option<PathBuf>,
    /// PNG file showing each thing from two sides, close, and at its coarser levels.
    #[arg(long, value_name = "FILE")]
    sheet: Option<PathBuf>,
    /// Side of a picture of the sheet, in pixels.
    #[arg(long, default_value_t = 420)]
    size: u32,
}

/// The table of the `field=value` pairs.
fn table(pairs: &[String]) -> Result<Table, CliError> {
    let mut table = Table::new();
    for pair in pairs {
        let (field, value) = pair
            .split_once('=')
            .ok_or_else(|| CliError::usage(format!("`{pair}` is not FIELD=VALUE")))?;
        let parsed = toml::from_str::<Table>(&format!("v = {value}"))
            .ok()
            .and_then(|mut t| t.remove("v"));
        let value = parsed.unwrap_or_else(|| Value::String(value.to_owned()));
        table.insert(field.trim().to_owned(), value);
    }
    Ok(table)
}

/// Parameters read from `table`, with the seed moved on by `index`.
fn read<T: DeserializeOwned>(table: &Table, index: u64) -> Result<T, CliError> {
    let mut table = table.clone();
    let first = table.get("seed").and_then(Value::as_integer).unwrap_or(1);
    let seed = first.saturating_add_unsigned(index);
    table.insert("seed".to_owned(), Value::Integer(seed));
    table.try_into().map_err(CliError::usage)
}

/// Makes the thing number `index`.
fn make(
    floor: &Floor,
    args: &FloorArgs,
    species: &Species,
    index: u64,
) -> Result<Vec<LodMesh>, CliError> {
    let table = table(&args.set)?;
    match args.thing {
        Thing::Rock => floor.rock(&read::<RockParams>(&table, index)?),
        Thing::Log => floor.log(species, &read::<LogParams>(&table, index)?),
        Thing::Mushrooms => floor.mushrooms(&read::<MushroomParams>(&table, index)?),
        Thing::Brackets => floor.brackets(&read::<BracketParams>(&table, index)?),
        Thing::Stump => floor.stump(species, &read::<StumpParams>(&table, index)?),
    }
    .map_err(CliError::usage)
}

/// The light of the sheet: the occlusion of the vertices stands for that of the renderer.
fn scene(camera: Camera, size: u32, reach: f32) -> Scene {
    Scene {
        camera,
        width: size,
        height: size,
        supersampling: 3,
        lighting: Lighting {
            sky_occlusion: 0.0,
            occlusion_cells: 0,
            exposure: 1.0,
            ..Lighting::default()
        },
        background: Background::Gradient {
            top: [0.55, 0.62, 0.68],
            bottom: [0.30, 0.32, 0.30],
        },
        ground: Some(Ground {
            height: 0.0,
            center: glam::Vec2::ZERO,
            radius: 6.0 * reach,
            color: [0.085, 0.065, 0.042],
        }),
    }
}

/// The part of a mesh above the ground.
fn visible(level: &LodMesh) -> Bounds {
    let whole = Bounds::of_mesh(&level.mesh).unwrap_or(Bounds {
        min: Vec3::ZERO,
        max: Vec3::ONE,
    });
    Bounds {
        min: whole.min.max(Vec3::new(f32::MIN, 0.0, f32::MIN)),
        max: whole.max,
    }
}

/// The pictures of one thing: from two sides, from close, and its other mesh levels.
fn row(levels: &[LodMesh], size: u32) -> Vec<Image> {
    let bounds = visible(&levels[0]);
    let extent = bounds.size();
    let reach = extent.max_element();
    let close = {
        // The upper front of the thing at arm's length.
        let half = (0.28 * reach).clamp(0.04, 0.25);
        let target = bounds.center() + extent * Vec3::new(-0.08, 0.18, 0.22);
        let part = Bounds {
            min: target - half,
            max: target + half,
        };
        Camera::frame(&part, 10.0, 28.0, 35.0)
    };
    let mut views = vec![
        (0, Camera::frame(&bounds, 25.0, 22.0, 30.0)),
        (0, Camera::frame(&bounds, 160.0, 14.0, 30.0)),
        (0, close),
    ];
    if extent.x > 2.5 * extent.z.max(extent.y) {
        // Both ends of a long thing.
        for (side, turn) in [(-1.0, -50.0), (1.0, 50.0)] {
            let half = 0.62 * extent.y;
            let target = bounds.center() + Vec3::X * side * (0.5 * extent.x - half);
            let end = Bounds {
                min: target - half,
                max: target + half,
            };
            views.push((0, Camera::frame(&end, turn, 18.0, 35.0)));
        }
    }
    let meshes = levels.iter().filter(|l| l.kind == LodKind::Mesh).count();
    views.extend((1..meshes).map(|k| (k, Camera::frame(&bounds, 25.0, 22.0, 30.0))));
    views
        .into_iter()
        .map(|(k, camera)| {
            let scene = scene(camera, size, reach);
            Renderer::new().render(&levels[k].mesh, &scene).to_image()
        })
        .collect()
}

/// Writes one thing to `dir` and reports its levels.
fn write(dir: &Path, name: &str, levels: &[LodMesh]) -> Result<(), CliError> {
    let extras = json!({ "arbrume": env!("CARGO_PKG_VERSION"), "floor": name });
    write_chain_file(
        dir,
        &format!("{name}.glb"),
        extras,
        levels,
        LodConfig::default(),
    )
    .map(|_| ())
    .map_err(CliError::failed)
}

/// Runs `arbrume floor`.
pub fn run(args: &FloorArgs) -> Result<(), CliError> {
    if args.size == 0 || args.count == 0 {
        return Err(CliError::usage("--size and --count must be at least 1"));
    }
    if let Some(dir) = &args.out {
        std::fs::create_dir_all(dir)
            .map_err(|e| CliError::failed(format!("{}: {e}", dir.display())))?;
    }
    let source = resolve(&args.species, Path::new(""))?;
    let mut species = Species::from_toml_str(&source.text).map_err(CliError::usage)?;
    species.asset_dir.clone_from(&source.asset_dir);
    let floor = Floor::new();
    let label = args
        .thing
        .to_possible_value()
        .map_or_else(String::new, |v| v.get_name().to_owned());
    let mut rows = Vec::new();
    for index in 0..args.count {
        let levels = make(&floor, args, &species, index)?;
        let name = format!("{label}_{index}");
        let triangles: Vec<String> = levels.iter().map(|l| l.triangles.to_string()).collect();
        let bounds = visible(&levels[0]).size();
        println!(
            "{name}: {} triangles, {:.2} x {:.2} x {:.2} m, {:.0} + {:.0} ms",
            triangles.join(" / "),
            bounds.x,
            bounds.y,
            bounds.z,
            levels[0].time.as_secs_f64() * 1e3,
            levels.last().map_or(0.0, |l| l.time.as_secs_f64()) * 1e3,
        );
        if let Some(dir) = &args.out {
            write(dir, &name, &levels)?;
        }
        rows.push(levels);
    }
    let Some(path) = &args.sheet else {
        return Ok(());
    };
    let rows: Vec<Vec<Image>> = rows.par_iter().map(|l| row(l, args.size)).collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1) as u32;
    let (width, height) = (columns * args.size, rows.len() as u32 * args.size);
    let mut sheet = Image {
        width,
        height,
        pixels: vec![255; 4 * width as usize * height as usize],
    };
    for (j, row) in rows.iter().enumerate() {
        for (i, tile) in row.iter().enumerate() {
            paste(&mut sheet, tile, i as u32 * args.size, j as u32 * args.size);
        }
    }
    sheet
        .write_png(path)
        .map_err(|e| CliError::failed(format!("{}: {e}", path.display())))
}
