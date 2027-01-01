//! Draws a plant whole and hollow, side by side, and prints what was left out.
//!
//! `cargo run --release -p arbrume-lod --example hollow_look -- SPECIES.toml AGE
//! SURROUNDINGS.toml OUT.png [DEPTH...]` writes one row per camera: the whole plant, then
//! the hollow one for each `DEPTH[:GLIMPSE]`. The mean difference is over the pixels of the plant, as
//! a share of white.

use arbrume_core::mesh::PartKind;
use arbrume_gen::{GenParams, Generator, Surroundings};
use arbrume_lod::{HollowOptions, hollow};
use arbrume_raster::{Background, Bounds, Camera, Image, Renderer, ThumbnailOptions};
use std::time::Instant;

const SIDE: u32 = 700;
/// Azimuth, elevation, field of view and enlargement of each camera.
const CAMERAS: [(f32, f32, f32, f32); 4] = [
    (35.0, 5.0, 30.0, 1.0),
    (140.0, 50.0, 30.0, 1.0),
    (35.0, 12.0, 40.0, 5.0),
    (250.0, -10.0, 40.0, 5.0),
];

fn difference(a: &Image, b: &Image) -> f32 {
    let (mut sum, mut count) = (0_u64, 0_u64);
    for (p, q) in a.pixels.chunks(4).zip(b.pixels.chunks(4)) {
        if p[3] > 0 || q[3] > 0 {
            sum += (0..3).map(|k| u64::from(p[k].abs_diff(q[k]))).sum::<u64>();
            count += 3 * 255;
        }
    }
    sum as f32 / count.max(1) as f32
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let read = |path: &str| std::fs::read_to_string(path).unwrap();
    let species = arbrume_core::species::Species::from_toml_str(&read(&args[0])).unwrap();
    let around: Surroundings = toml::from_str(&read(&args[2])).unwrap();
    let params = GenParams::new(1, args[1].parse().unwrap()).with_surroundings(around);
    let plant = Generator::new().generate(&species, &params).unwrap();
    let mut meshes = vec![plant.mesh];
    for depth in &args[4..] {
        let (under, glimpse) = depth.split_once(':').unwrap_or((depth, "1"));
        let options = HollowOptions {
            depth: under.parse().unwrap(),
            glimpse: glimpse.parse().unwrap(),
            ..HollowOptions::default()
        };
        let start = Instant::now();
        meshes.push(hollow(&meshes[0], &options));
        println!("depth {depth}: {:.1} s", start.elapsed().as_secs_f32());
    }
    let bounds = Bounds::of_mesh(&meshes[0]).unwrap();
    let scene = ThumbnailOptions::default().scene(&meshes[0]);
    let mut renderer = Renderer::new();
    let columns = meshes.len() as u32;
    let mut sheet = Image {
        width: SIDE * columns,
        height: SIDE * CAMERAS.len() as u32,
        pixels: vec![0; (SIDE * columns * SIDE * CAMERAS.len() as u32 * 4) as usize],
    };
    for (row, (azimuth, elevation, fov, zoom)) in CAMERAS.into_iter().enumerate() {
        let mut camera = Camera::frame(&bounds, azimuth, elevation, fov);
        if let arbrume_raster::Projection::Perspective { fov } = &mut camera.projection {
            *fov /= zoom;
        }
        let mut whole = None;
        for (column, mesh) in meshes.iter().enumerate() {
            let scene = arbrume_raster::Scene {
                width: SIDE,
                height: SIDE,
                camera,
                background: Background::Transparent,
                ground: None,
                ..scene
            };
            let image = renderer.render(mesh, &scene).to_image();
            let stride = (SIDE * columns * 4) as usize;
            for (y, line) in image.pixels.chunks((SIDE * 4) as usize).enumerate() {
                let at = (row * SIDE as usize + y) * stride + column * line.len();
                sheet.pixels[at..at + line.len()].copy_from_slice(line);
            }
            match &whole {
                None => whole = Some(image),
                Some(whole) => println!(
                    "camera {row} column {column}: mean difference {:.4}",
                    difference(whole, &image)
                ),
            }
        }
    }
    for mesh in &meshes {
        let count = |kind| -> usize {
            let of = mesh.parts.iter().filter(|p| p.kind == kind && !p.is_core());
            of.map(|p| p.buffers.triangle_count()).sum()
        };
        let core = mesh.parts.iter().filter(|p| p.is_core());
        println!(
            "bark {} foliage {} core {} total {}",
            count(PartKind::Bark),
            count(PartKind::Leaf),
            core.map(|p| p.buffers.triangle_count()).sum::<usize>(),
            mesh.triangle_count()
        );
    }
    sheet.write_png(&args[3]).unwrap();
}
