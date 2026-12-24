//! Pictures of small plants (grasses, flowers) as a game shows them, for tuning by eye.
//!
//! `cargo run --release -p arbrume-gen --example clump_look -- OUT_DIR [PRESET...]` writes
//! `<preset>_clump.png` for each preset, textured. Top row: the plant, a close-up from one
//! meter, then the two coarser levels of detail seen as the first tile. Bottom row: a patch of
//! 24 plants grown from three seeds, seen by someone standing next to it, at each level. The last column shows the highest flowers
//! from close by, at the first two levels. The
//! triangles and the size of every level go to standard output.

use arbrume_core::math::DetMath;
use arbrume_core::mesh::{MeshBuffers, TreeMesh};
use arbrume_gen::{
    GenParams, Generator, LodMesh, LodSettings, TextureCache, TextureOptions, preset,
};
use arbrume_mesh::LodOptions;
use arbrume_raster::{Bounds, Camera, Image, Projection, Renderer, Scene, ThumbnailOptions};
use glam::Vec3;
use std::path::PathBuf;
use std::sync::Arc;

/// Side of one tile, in pixels.
const SIDE: u32 = 560;
/// Plants along each side of a patch.
const PATCH: u32 = 5;
/// Seeds of the plants shown.
const SEEDS: [u64; 3] = [3, 4, 5];

/// Adds `source` to `target`, turned by `turn` radians and moved to `at`.
fn add(target: &mut TreeMesh, source: &TreeMesh, turn: f32, at: Vec3) {
    let (sin, cos) = turn.det_sin_cos();
    let spin = |p: [f32; 3]| Vec3::new(p[0] * cos + p[2] * sin, p[1], p[2] * cos - p[0] * sin);
    if target.parts.is_empty() {
        target.parts.clone_from(&source.parts);
        for part in &mut target.parts {
            part.buffers = MeshBuffers::default();
        }
    }
    for (to, from) in target.parts.iter_mut().zip(&source.parts) {
        let base = to.buffers.positions.len() as u32;
        let (to, from) = (&mut to.buffers, &from.buffers);
        let moved = from.positions.iter().map(|&p| (spin(p) + at).to_array());
        to.positions.extend(moved);
        to.normals
            .extend(from.normals.iter().map(|&n| spin(n).to_array()));
        to.uvs.extend_from_slice(&from.uvs);
        to.colors.extend_from_slice(&from.colors);
        to.indices.extend(from.indices.iter().map(|i| base + i));
    }
}

/// A patch of the plants `grown`, `gap` meters apart, all at level `level`.
fn patch(grown: &[Vec<LodMesh>], level: usize, gap: f32) -> TreeMesh {
    let mut out = TreeMesh::default();
    for index in 0..PATCH * PATCH {
        let (row, column) = (index / PATCH, index % PATCH);
        let shake = |salt: u32| ((index * 97 + salt) % 41) as f32 / 41.0 - 0.5;
        let x = (column as f32 - 2.0 + 0.7 * shake(5)) * gap;
        let z = (row as f32 - 2.0 + 0.7 * shake(23)) * gap;
        let source = &grown[index as usize % grown.len()][level].mesh;
        add(&mut out, source, index as f32 * 2.4, Vec3::new(x, 0.0, z));
    }
    out
}

/// `scene` seen from `eye` towards `target` through a lens of `fov` degrees.
fn seen_from(scene: &Scene, eye: Vec3, target: Vec3, fov: f32) -> Scene {
    let camera = Camera {
        eye,
        target,
        up: Vec3::Y,
        projection: Projection::Perspective {
            fov: fov.to_radians(),
        },
        near: 0.05,
        far: 60.0,
    };
    Scene { camera, ..*scene }
}

/// `scene` seen from close to the highest flowers of `mesh`, if it has any.
fn flower_scene(scene: &Scene, mesh: &TreeMesh) -> Option<Scene> {
    let part = mesh.parts.iter().find(|part| part.is_flowers())?;
    let points = part.buffers.positions.iter().map(|&p| Vec3::from(p));
    let top = points.clone().max_by(|a, b| a.y.total_cmp(&b.y))?;
    let near = |p: &Vec3| p.distance(top) < 0.12;
    let low = points.filter(near).fold(top, Vec3::min);
    let target = top.midpoint(low);
    let away = (2.2 * (top.y - low.y)).max(0.16);
    let eye = target + Vec3::new(0.35, 0.55, 0.8).normalize() * away;
    Some(seen_from(scene, eye, target, 32.0))
}

/// Copies `image` into `sheet` at tile `(column, row)`.
fn blit(sheet: &mut Image, image: &Image, (column, row): (u32, u32)) {
    for y in 0..image.height {
        for x in 0..image.width {
            let to = 4 * ((row * SIDE + y) * sheet.width + column * SIDE + x) as usize;
            sheet.pixels[to..to + 4].copy_from_slice(&image.pixel(x, y));
        }
    }
}

/// The levels of the preset `name` for every seed.
fn grow(generator: &mut Generator, name: &str) -> Vec<Vec<LodMesh>> {
    let species = preset(name).expect("preset");
    let [young, old] = species.variation.age;
    let settings = LodSettings {
        lod: LodOptions {
            levels: 3,
            triangle_ratio: 0.3,
            ..LodOptions::default()
        },
        ..LodSettings::default()
    };
    SEEDS
        .iter()
        .map(|&seed| {
            let params = GenParams::new(seed, young.midpoint(old));
            let plant = generator.generate(&species, &params).expect("plant");
            generator
                .lod_chain(&plant, &species, &settings)
                .expect("levels")
        })
        .collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("usage: clump_look OUT_DIR [PRESET...]"));
    std::fs::create_dir_all(&out).expect("output directory");
    let mut generator = Generator::new();
    generator.set_textures(Some(Arc::new(TextureCache::new(TextureOptions::default()))));
    let mut renderer = Renderer::new();
    let options = ThumbnailOptions {
        width: SIDE,
        height: SIDE,
        azimuth: 20.0,
        ..Default::default()
    };
    for name in args {
        let grown = grow(&mut generator, &name);
        let mut sheet = Image {
            width: 5 * SIDE,
            height: 2 * SIDE,
            pixels: vec![255; (5 * 2 * SIDE * SIDE * 4) as usize],
        };
        let whole = options.scene(&grown[0][0].mesh);
        let size = Bounds::of_mesh(&grown[0][0].mesh).expect("bounds").size();
        for (k, level) in grown[0].iter().enumerate() {
            let image = renderer.render(&level.mesh, &whole).to_image();
            blit(
                &mut sheet,
                &image,
                (if k == 0 { 0 } else { k as u32 + 1 }, 0),
            );
            let parts: Vec<usize> = level
                .mesh
                .parts
                .iter()
                .map(|p| p.buffers.triangle_count())
                .collect();
            println!("{name} level {k}: {} triangles {parts:?}", level.triangles);
        }
        println!("{name}: {size:.2} m");
        let top = Vec3::Y * (0.8 * size.y);
        let near = seen_from(&whole, top + Vec3::new(0.35, 0.45, 0.8), top, 28.0);
        let image = renderer.render(&grown[0][0].mesh, &near).to_image();
        blit(&mut sheet, &image, (1, 0));
        for (row, level) in grown[0].iter().take(2).enumerate() {
            if let Some(scene) = flower_scene(&whole, &level.mesh) {
                let image = renderer.render(&level.mesh, &scene).to_image();
                blit(&mut sheet, &image, (4, row as u32));
            }
        }
        let gap = 0.55 * size.x.max(size.z);
        for (k, column) in [(0, 0), (1, 2), (2, 3)] {
            let mesh = patch(&grown, k, gap);
            let far = 2.6 * gap;
            let eye = Vec3::new(0.0, (size.y + 0.5).max(1.5), far + 1.2);
            let scene = seen_from(
                &options.scene(&mesh),
                eye,
                Vec3::new(0.0, 0.5 * size.y, 0.0),
                40.0,
            );
            blit(
                &mut sheet,
                &renderer.render(&mesh, &scene).to_image(),
                (column, 1),
            );
            if k == 0 {
                let eye = Vec3::new(0.0, size.y + 0.4, 2.0 * gap + 0.7);
                let scene = seen_from(&scene, eye, Vec3::new(0.0, 0.6 * size.y, 1.2 * gap), 45.0);
                blit(
                    &mut sheet,
                    &renderer.render(&mesh, &scene).to_image(),
                    (1, 1),
                );
            }
        }
        let path = out.join(format!("{name}_clump.png"));
        std::fs::write(&path, sheet.to_png().expect("png")).expect("write");
    }
}
