//! Cuts one cove and writes its meshes and maps for a viewer.
//!
//! `cargo run --release -p arbrume-geology --example cove -- OUT [SEED] [CELL] [REGION]`
//!
//! `rock.bin` and `sand.bin` hold, little endian: counts of points and indices (`u32`); then,
//! each as one array over all points (`f32`), places, normals, colours with the share of soil,
//! and heights in the stack with the share of fill; then the indices (`u32`). `plan.bin` holds
//! the size of the maps (`u32`), then ground, cliff, water, roof, floor and sand (`f32`).
//! `scrub.bin` holds `x`, `y`, `z` and the distance to the edge (`f32`) of each place for
//! scrub, without a count.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Instant;

use arbrume_geology::{Cliffs, Coast, Region, Rock, Surface};
use glam::{Vec2, Vec3};
use rayon::prelude::*;

const SIZE: Vec2 = Vec2::new(340.0, 280.0);
const SHORE: f32 = 190.0;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |i: usize, other: &str| args.get(i).map_or(other.to_owned(), Clone::clone);
    let out = word(0, "cove");
    let (seed, cell): (u64, f32) = (word(1, "1").parse()?, word(2, "0.25").parse()?);
    let region = Region::named(&word(3, "algarve_like"))?;
    fs::create_dir_all(&out)?;
    let out = Path::new(&out);

    let clock = Instant::now();
    let rock = Rock::new(&region, seed)?;
    let coast = Coast::cut(&rock, Vec2::ZERO, SIZE, 0.5, |at| at.y > SHORE)?;
    println!("coast {:.1} s", clock.elapsed().as_secs_f32());
    fs::write(out.join("plan.bin"), plan(&coast))?;
    let cliffs = Cliffs::new(rock, coast)?;
    if cell > 0.0 {
        let high = region.ground.height + 3.0 * region.ground.relief + 4.0;
        let low = Vec3::new(4.0, -10.0, 4.0);
        let high = Vec3::new(SIZE.x - 4.0, high, SIZE.y - 4.0);
        let whole = Surface::joined(&cliffs.mesh(low, high, cell), 8.0);
        fs::write(out.join("rock.bin"), bytes(&whole))?;
        let sand = cliffs.sand(Vec2::splat(4.0), SIZE - 4.0, 0.5);
        fs::write(out.join("sand.bin"), bytes(&sand))?;
        fs::write(out.join("scrub.bin"), scrub(&cliffs, high.y))?;
        println!(
            "mesh {:.1} s, {} triangles of rock, {} of sand, {} blocks",
            clock.elapsed().as_secs_f32(),
            whole.triangles.len() / 3,
            sand.triangles.len() / 3,
            cliffs.blocks().len()
        );
    }
    Ok(())
}

/// Places for scrub on the level ground: `x`, `y`, `z` and the distance to the edge.
fn scrub(cliffs: &Cliffs, high: f32) -> Vec<u8> {
    let step = 1.1;
    let [nx, nz] = [SIZE.x, SIZE.y].map(|s| (s / step) as usize);
    let place = |i: usize| {
        let draw = |k: u64| arbrume_core::rng::mix64((i as u64) << 8 | k) as u16;
        let jitter = Vec2::new(f32::from(draw(1)), f32::from(draw(2))) / 65536.0;
        let at = (Vec2::new((i % nx) as f32, (i / nx) as f32) + jitter) * step;
        let far = cliffs.coast().cliff.at(at);
        if far < 0.6 || at.min_element() < 6.0 {
            return None;
        }
        let mut y = high;
        while y > 2.0 && cliffs.distance(Vec3::new(at.x, y, at.y)) > 0.0 {
            y -= 0.1;
        }
        let near = |x: f32, z: f32| cliffs.distance(Vec3::new(at.x + x, y - 0.35, at.y + z));
        let level = near(0.5, 0.0)
            .max(near(-0.5, 0.0))
            .max(near(0.0, 0.5))
            .max(near(0.0, -0.5));
        (y > 6.0 && level < 0.25).then_some([at.x, y, at.y, far])
    };
    let found: Vec<[f32; 4]> = (0..nx * nz).into_par_iter().filter_map(place).collect();
    found
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}

fn plan(coast: &Coast) -> Vec<u8> {
    let mut out: Vec<u8> = (coast.ground.size.iter())
        .flat_map(|n| (*n as u32).to_le_bytes())
        .collect();
    for map in [
        &coast.ground,
        &coast.cliff,
        &coast.water,
        &coast.roof,
        &coast.floor,
        &coast.sand,
    ] {
        out.extend(map.data.iter().flat_map(|v| v.to_le_bytes()));
    }
    out
}

fn bytes(surface: &Surface) -> Vec<u8> {
    let counts = [surface.points.len(), surface.triangles.len()];
    let mut out: Vec<u8> = counts
        .iter()
        .flat_map(|n| (*n as u32).to_le_bytes())
        .collect();
    let mut put = |values: &mut dyn Iterator<Item = f32>| {
        values.for_each(|v| out.extend(v.to_le_bytes()));
    };
    put(&mut surface.points.iter().flat_map(glam::Vec3::to_array));
    put(&mut surface.normals.iter().flat_map(glam::Vec3::to_array));
    put(&mut (surface.skins.iter()).flat_map(|s| [s.color[0], s.color[1], s.color[2], s.soil]));
    put(&mut surface.skins.iter().flat_map(|s| [s.stratum, s.fill]));
    out.extend(surface.triangles.iter().flat_map(|i| i.to_le_bytes()));
    out
}
