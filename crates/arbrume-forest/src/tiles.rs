//! Forest tiles: the instances cut into square tiles of a fixed side over the terrain,
//! each tile a small binary of quantized transforms, with a JSON index, so that a viewer
//! or an engine streams the tiles near the camera and shares the variant meshes.
//!
//! # Grid
//!
//! Tile `(column, row)` covers `x` from `origin_x + column * size` (included) to
//! `origin_x + (column + 1) * size` (excluded), and the same in `z` with `row`. The grid starts at the terrain origin and is
//! widened by whole tiles if a tree stands outside the terrain, so every tree falls in
//! exactly one tile. Empty tiles have no file.
//!
//! # Tile file (`.bin`, little-endian)
//!
//! A 56-byte header: the magic `ARBTILE1`, the version (`u32`, 1), the record size
//! (`u32`, 12), the tree count (`u32`), the run count (`u32`), the tile origin `x0 y0 z0`
//! (3 `f64`: `x0` its west edge, `y0` its lowest tree base, `z0` its south edge), the
//! tile side (`f32`)
//! and the height step (`f32`). Then one 8-byte run per variant present, in the order of
//! the records: the variant id (`u16`), 2 zero bytes and the tree count (`u32`). Then one
//! 12-byte record per tree, sorted by variant and in the order of the forest within one:
//!
//! | Bytes | Field | Decoded |
//! |---|---|---|
//! | 0-1 | `x` `u16` | `x0 + x * size / 65535` |
//! | 2-3 | `z` `u16` | `z0 + z * size / 65535` |
//! | 4-5 | `y` `u16` | `y0 + y * y_step` |
//! | 6-7 | `yaw` `u16` | `yaw * 2 pi / 65536` radians about `+Y` |
//! | 8-9 | `scale` `u16` | `2^((scale - 32768) / 2048)` |
//! | 10-11 | `tilt` 2 `i8` | `x` and `z` of the trunk axis, `/ 127` |
//!
//! The rotation is the tilt (the shortest arc from `+Y` to the trunk axis) applied after
//! the yaw. The worst errors are half a step: `size / 131070` in `x` and `z` (1.95 mm for
//! 256 m tiles), `y_step / 2` in height, `pi / 65536` radians (0.0027 degrees) of yaw, a
//! factor `2^(1/4096)` (0.017 %) of scale, and `1 / 254` on each tilt component, which
//! keeps the trunk axis within `0.0056 / cos(lean)` radians (0.32 degrees upright).
//! `y_step` is 1 cm, or the largest height range of a tile over 65535 when that is
//! more. The colour factor of the instance tables is not stored.
//!
//! The variant id numbers the variants of the library species by species, then variant;
//! the index lists them with their files.

use arbrume_core::math::DetMath;
use std::f64::consts::TAU;
use std::fs;
use std::io;
use std::path::Path;

use glam::{Quat, Vec3};
use rayon::prelude::*;

use crate::place::Instance;

/// Magic bytes of a tile file.
pub const TILE_MAGIC: &[u8; 8] = b"ARBTILE1";
/// Version of the tile format.
pub const TILE_VERSION: u32 = 1;
/// Bytes of the header of a tile file.
pub const TILE_HEADER_BYTES: usize = 56;
/// Bytes of one run of a tile file.
pub const RUN_BYTES: usize = 8;
/// Bytes of one record of a tile file.
pub const TILE_RECORD_BYTES: usize = 12;
/// Default side of a tile, in meters.
pub const DEFAULT_TILE_SIZE: f32 = 256.0;
/// Smallest height step, in meters.
pub const MIN_Y_STEP: f64 = 0.01;
/// Scale codes per doubling of the scale.
pub const SCALE_STEPS_PER_OCTAVE: f64 = 2048.0;
/// Scale code of scale 1.
pub const SCALE_ZERO: f64 = 32768.0;
/// Tilt code of a unit component.
pub const TILT_UNIT: f32 = 127.0;

/// Smallest side of a tile, in meters.
pub const MIN_TILE_SIZE: f32 = 1.0;
/// Most tiles in a grid, empty ones included.
pub const MAX_TILES: usize = 1 << 22;

/// `size` when it is a finite tile side of at least [`MIN_TILE_SIZE`] meters.
///
/// # Errors
/// A message saying why it is not.
pub fn check_tile_size(size: f32) -> Result<f32, String> {
    if size.is_finite() && size >= MIN_TILE_SIZE {
        Ok(size)
    } else {
        Err(format!(
            "tile side {size} m: expected a finite side of at least {MIN_TILE_SIZE} m"
        ))
    }
}

/// Largest code of a position or height.
const CODE_MAX: f64 = 65535.0;

/// The square tiles over a rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileGrid {
    /// West and south edges of tile `(0, 0)`, in meters.
    pub origin: [f64; 2],
    /// Side of a tile, in meters.
    pub size: f64,
    /// Tiles along `x`.
    pub columns: usize,
    /// Tiles along `z`.
    pub rows: usize,
}

impl TileGrid {
    /// The grid of tiles of side `size` from `origin` over `extent`, widened to hold
    /// every tree of `trees`.
    ///
    /// # Errors
    /// When the side fails [`check_tile_size`] or the grid would have more than
    /// [`MAX_TILES`] tiles.
    pub fn covering(
        origin: [f32; 2],
        extent: [f32; 2],
        size: f32,
        trees: &[Instance],
    ) -> Result<Self, String> {
        let size = f64::from(check_tile_size(size)?);
        let base = [f64::from(origin[0]), f64::from(origin[1])];
        let end = [
            base[0] + f64::from(extent[0]),
            base[1] + f64::from(extent[1]),
        ];
        let mut low = base;
        let mut high = [f64::NEG_INFINITY; 2];
        for tree in trees {
            let p = [f64::from(tree.position[0]), f64::from(tree.position[2])];
            for axis in 0..2 {
                low[axis] = low[axis].min(p[axis]);
                high[axis] = high[axis].max(p[axis]);
            }
        }
        let start = [0, 1].map(|a| base[a] + ((low[a] - base[a]) / size).floor().min(0.0) * size);
        let count = [0, 1].map(|a| {
            let terrain = ((end[a] - start[a]) / size).ceil();
            let trees = ((high[a] - start[a]) / size).floor() + 1.0;
            terrain.max(trees).max(1.0)
        });
        if count[0] * count[1] > MAX_TILES as f64 {
            return Err(format!(
                "{} x {} tiles of {size} m: more than {MAX_TILES}, use larger tiles",
                count[0], count[1]
            ));
        }
        Ok(Self {
            origin: start,
            size,
            columns: count[0] as usize,
            rows: count[1] as usize,
        })
    }

    /// Column and row of the tile holding the point `(x, z)`.
    #[must_use]
    pub fn cell(&self, x: f32, z: f32) -> (usize, usize) {
        let index = |v: f32, o: f64, n: usize| {
            let k = ((f64::from(v) - o) / self.size).floor();
            (k.max(0.0) as usize).min(n - 1)
        };
        (
            index(x, self.origin[0], self.columns),
            index(z, self.origin[1], self.rows),
        )
    }

    /// West and south edges of tile `(column, row)`.
    #[must_use]
    pub fn corner(&self, column: usize, row: usize) -> [f64; 2] {
        [
            self.origin[0] + column as f64 * self.size,
            self.origin[1] + row as f64 * self.size,
        ]
    }
}

/// The trees of one tile.
#[derive(Debug, Clone, PartialEq)]
pub struct TileMembers {
    /// Column of the tile.
    pub column: usize,
    /// Row of the tile.
    pub row: usize,
    /// Lowest and highest tree base, in meters.
    pub y_range: [f32; 2],
    /// Variant id and instance index of each tree, sorted by variant id, then index.
    pub trees: Vec<(u16, u32)>,
}

impl TileMembers {
    /// Trees per variant id, in the order of the records.
    #[must_use]
    pub fn runs(&self) -> Vec<(u16, u32)> {
        let mut runs: Vec<(u16, u32)> = Vec::new();
        for &(variant, _) in &self.trees {
            match runs.last_mut() {
                Some((last, count)) if *last == variant => *count += 1,
                _ => runs.push((variant, 1)),
            }
        }
        runs
    }
}

/// Cuts `trees` into the non-empty tiles of `grid`, row by row then column by column.
/// `variant_id` gives the id of a tree, or `None` to leave it out.
#[must_use]
pub fn split(
    trees: &[Instance],
    grid: &TileGrid,
    variant_id: impl Fn(usize, &Instance) -> Option<u16>,
) -> Vec<TileMembers> {
    let mut cells: Vec<Vec<(u16, u32)>> = vec![Vec::new(); grid.columns * grid.rows];
    for (index, tree) in trees.iter().enumerate() {
        let Some(id) = variant_id(index, tree) else {
            continue;
        };
        let (column, row) = grid.cell(tree.position[0], tree.position[2]);
        cells[row * grid.columns + column].push((id, index as u32));
    }
    cells
        .into_iter()
        .enumerate()
        .filter(|(_, members)| !members.is_empty())
        .map(|(cell, mut members)| {
            members.sort_unstable();
            let heights = members.iter().map(|&(_, i)| trees[i as usize].position[1]);
            let y_range = heights.fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], y| {
                [lo.min(y), hi.max(y)]
            });
            TileMembers {
                column: cell % grid.columns,
                row: cell / grid.columns,
                y_range,
                trees: members,
            }
        })
        .collect()
}

/// The height step that holds the height range of every tile, as stored (`f32`).
#[must_use]
pub fn y_step(tiles: &[TileMembers]) -> f64 {
    let widest = tiles
        .iter()
        .map(|t| f64::from(t.y_range[1]) - f64::from(t.y_range[0]))
        .fold(0.0, f64::max);
    let step = MIN_Y_STEP.max(widest / CODE_MAX);
    let stored = step as f32;
    f64::from(if f64::from(stored) < widest / CODE_MAX {
        stored.next_up()
    } else {
        stored
    })
}

/// Where the codes of a tile start and how far one step goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileFrame {
    /// West edge, lowest base and south edge, in meters.
    pub origin: [f64; 3],
    /// Side of the tile, in meters.
    pub size: f64,
    /// Height step, in meters.
    pub y_step: f64,
}

/// A tree decoded from a tile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileTree {
    /// Variant id.
    pub variant: u16,
    /// Base of the trunk, in meters.
    pub position: [f64; 3],
    /// Yaw about `+Y`, in radians, in `[0, 2 pi)`.
    pub yaw: f64,
    /// `x` and `z` of the trunk axis.
    pub tilt: [f32; 2],
    /// Uniform scale.
    pub scale: f64,
}

impl TileTree {
    /// The rotation as a unit quaternion `[x, y, z, w]`.
    #[must_use]
    pub fn rotation(&self) -> [f32; 4] {
        let [x, z] = self.tilt;
        let y = (1.0 - x * x - z * z).max(0.0).sqrt();
        let axis = Vec3::new(x, y, z).normalize_or(Vec3::Y);
        let swing = Quat::from_rotation_arc(Vec3::Y, axis);
        (swing * Quat::from_rotation_y(self.yaw as f32))
            .normalize()
            .to_array()
    }
}

/// The yaw (radians) and the trunk axis of a rotation `[x, y, z, w]`: the rotation is
/// the shortest arc from `+Y` to the axis after the yaw.
#[must_use]
pub fn yaw_and_axis(rotation: [f32; 4]) -> (f64, Vec3) {
    let q = Quat::from_array(rotation).normalize();
    let axis = q * Vec3::Y;
    let twist = Quat::from_rotation_arc(Vec3::Y, axis).inverse() * q;
    let yaw = 2.0 * f64::from(twist.y).det_atan2(f64::from(twist.w));
    (yaw.rem_euclid(TAU), axis)
}

/// Rounds `value / step` to a code in `[0, 65535]`.
fn code(value: f64, step: f64) -> u16 {
    (value / step).round().clamp(0.0, CODE_MAX) as u16
}

/// The 12-byte record of `tree` in the tile of `frame`.
#[must_use]
pub fn encode(tree: &Instance, frame: &TileFrame) -> [u8; TILE_RECORD_BYTES] {
    let p = tree.position.map(f64::from);
    let step = frame.size / CODE_MAX;
    let x = code(p[0] - frame.origin[0], step);
    let y = code(p[1] - frame.origin[1], frame.y_step);
    let z = code(p[2] - frame.origin[2], step);
    let (yaw, axis) = yaw_and_axis(tree.rotation);
    let yaw = ((yaw / TAU * 65536.0).round() as u32 % 65536) as u16;
    let octaves = f64::from(tree.scale.max(f32::MIN_POSITIVE)).det_log2();
    let scale = (octaves * SCALE_STEPS_PER_OCTAVE + SCALE_ZERO)
        .round()
        .clamp(0.0, CODE_MAX) as u16;
    let tilt = |v: f32| (v * TILT_UNIT).round().clamp(-TILT_UNIT, TILT_UNIT) as i8;
    let mut bytes = [0u8; TILE_RECORD_BYTES];
    for (k, value) in [x, z, y, yaw, scale].into_iter().enumerate() {
        bytes[2 * k..2 * k + 2].copy_from_slice(&value.to_le_bytes());
    }
    bytes[10] = tilt(axis.x).to_le_bytes()[0];
    bytes[11] = tilt(axis.z).to_le_bytes()[0];
    bytes
}

/// The tree of a 12-byte record of the tile of `frame`.
#[must_use]
pub fn decode(record: &[u8], frame: &TileFrame, variant: u16) -> TileTree {
    let word = |k: usize| f64::from(u16::from_le_bytes([record[2 * k], record[2 * k + 1]]));
    let step = frame.size / CODE_MAX;
    let tilt = |b: u8| f32::from(i8::from_le_bytes([b])) / TILT_UNIT;
    TileTree {
        variant,
        position: [
            frame.origin[0] + word(0) * step,
            frame.origin[1] + word(2) * frame.y_step,
            frame.origin[2] + word(1) * step,
        ],
        yaw: word(3) * TAU / 65536.0,
        tilt: [tilt(record[10]), tilt(record[11])],
        scale: ((word(4) - SCALE_ZERO) / SCALE_STEPS_PER_OCTAVE).det_exp2(),
    }
}

/// The frame of `tile` in `grid`.
#[must_use]
pub fn frame(grid: &TileGrid, tile: &TileMembers, y_step: f64) -> TileFrame {
    let [x0, z0] = grid.corner(tile.column, tile.row);
    TileFrame {
        origin: [x0, f64::from(tile.y_range[0]), z0],
        size: grid.size,
        y_step,
    }
}

/// The bytes of the tile file of `tile`.
#[must_use]
pub fn tile_bytes(trees: &[Instance], tile: &TileMembers, frame: &TileFrame) -> Vec<u8> {
    let runs = tile.runs();
    let total = TILE_HEADER_BYTES + RUN_BYTES * runs.len() + TILE_RECORD_BYTES * tile.trees.len();
    let mut bytes = Vec::with_capacity(total);
    bytes.extend_from_slice(TILE_MAGIC);
    bytes.extend_from_slice(&TILE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(TILE_RECORD_BYTES as u32).to_le_bytes());
    bytes.extend_from_slice(&(tile.trees.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(runs.len() as u32).to_le_bytes());
    for value in frame.origin {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&(frame.size as f32).to_le_bytes());
    bytes.extend_from_slice(&(frame.y_step as f32).to_le_bytes());
    for (variant, count) in runs {
        bytes.extend_from_slice(&variant.to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(&count.to_le_bytes());
    }
    for &(_, index) in &tile.trees {
        bytes.extend_from_slice(&encode(&trees[index as usize], frame));
    }
    bytes
}

/// The frame and the trees of a tile file written by [`tile_bytes`].
///
/// # Errors
/// When the bytes are not a tile file of this version.
pub fn read_tile(bytes: &[u8]) -> io::Result<(TileFrame, Vec<TileTree>)> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "not an Arbrume tile file");
    if bytes.len() < TILE_HEADER_BYTES || &bytes[..8] != TILE_MAGIC {
        return Err(invalid());
    }
    let u32_at =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let f64_at = |at: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&bytes[at..at + 8]);
        f64::from_le_bytes(b)
    };
    let f32_at = |at: usize| f64::from(f32::from_bits(u32_at(at)));
    let (count, runs) = (u32_at(16) as usize, u32_at(20) as usize);
    let records = TILE_HEADER_BYTES + RUN_BYTES * runs;
    if u32_at(8) != TILE_VERSION || bytes.len() != records + TILE_RECORD_BYTES * count {
        return Err(invalid());
    }
    let frame = TileFrame {
        origin: [f64_at(24), f64_at(32), f64_at(40)],
        size: f32_at(48),
        y_step: f32_at(52),
    };
    let mut trees = Vec::with_capacity(count);
    for run in 0..runs {
        let at = TILE_HEADER_BYTES + RUN_BYTES * run;
        let variant = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        for _ in 0..u32_at(at + 4) {
            let start = records + TILE_RECORD_BYTES * trees.len();
            let record = bytes
                .get(start..start + TILE_RECORD_BYTES)
                .ok_or_else(invalid)?;
            trees.push(decode(record, &frame, variant));
        }
    }
    Ok((frame, trees))
}

/// File name of tile `(column, row)` in the tile folder.
#[must_use]
pub fn tile_file_name(column: usize, row: usize) -> String {
    format!("c{column:03}_r{row:03}.bin")
}

/// Writes the file of every tile of `tiles` into `dir`, in parallel; returns the bytes
/// of each.
///
/// # Errors
/// When a file cannot be written.
pub fn write_tile_files(
    trees: &[Instance],
    grid: &TileGrid,
    tiles: &[TileMembers],
    y_step: f64,
    dir: &Path,
) -> io::Result<Vec<u64>> {
    fs::create_dir_all(dir)?;
    tiles
        .par_iter()
        .map(|tile| {
            let bytes = tile_bytes(trees, tile, &frame(grid, tile, y_step));
            fs::write(dir.join(tile_file_name(tile.column, tile.row)), &bytes)?;
            Ok(bytes.len() as u64)
        })
        .collect()
}
