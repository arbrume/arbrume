// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! Abiotic maps of a scene: terrain, sunlight, moisture, temperature, mask and wind
//! (`resource_map.h`, and `QteWindow::LoadEnv` of `callback-global-environment.cpp`).
//!
//! Every map is row-major with its first row at the smallest `y`, like the images they
//! come from. The simulation reads them on its grid of 2 m cells, so the monthly, moisture,
//! temperature, mask and wind maps must have `size / 2` samples per axis; the height field
//! may have any resolution.

use arbrume_core::math::DetMath;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use crate::error::EcosystemError;

/// Meters of altitude per degree Celsius lost (`LoadEnv`).
const LAPSE: f64 = -153.8;
/// Monthly mean temperatures of the default climate of `LoadEnv`, in degrees Celsius.
const DEFAULT_TEMPS: [f64; 12] = [
    2.7, 1.9, 4.5, 7.3, 10.8, 14.9, 17.8, 17.6, 13.9, 10.2, 5.4, 3.4,
];
/// Altitude of the station of [`DEFAULT_TEMPS`], in meters.
const DEFAULT_TEMPS_HEIGHT: f64 = 1386.0;

/// A scalar map on a regular grid (`ScalarField2`, values only).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScalarField2 {
    /// Samples along `x`.
    pub nx: usize,
    /// Samples along `y`.
    pub ny: usize,
    /// Values, row-major.
    pub field: Vec<f32>,
}

impl ScalarField2 {
    /// A constant map.
    #[must_use]
    pub fn constant(nx: usize, ny: usize, value: f32) -> Self {
        let field = vec![value; nx * ny];
        Self { nx, ny, field }
    }

    /// Value at column `i`, row `j`.
    #[must_use]
    pub fn at(&self, i: usize, j: usize) -> f32 {
        self.field[i + self.nx * j]
    }

    /// Smallest and largest value (`ScalarField2::GetRange`).
    #[must_use]
    pub fn get_range(&self) -> (f32, f32) {
        let low = self.field.iter().copied().fold(f32::INFINITY, f32::min);
        let high = self.field.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        (low, high)
    }

    /// The map rescaled to `[0, 1]`, or all ones when it is constant
    /// (`ScalarField2::Normalize`).
    #[must_use]
    pub fn normalized(&self) -> Self {
        let (low, high) = self.get_range();
        let scale = |v: &f32| {
            if high > low {
                (v - low) / (high - low)
            } else {
                1.0
            }
        };
        let field = self.field.iter().map(scale).collect();
        Self { field, ..*self }
    }

    /// The map resampled bilinearly to `x * y` samples (`ScalarField2::Resized`).
    #[must_use]
    pub fn resized(&self, x: usize, y: usize) -> Self {
        let step = |n: usize, m: usize| (m.max(2) - 1) as f64 / (n.max(2) - 1) as f64;
        let (sx, sy) = (step(x, self.nx), step(y, self.ny));
        let mut field = Vec::with_capacity(x * y);
        for j in 0..y {
            for i in 0..x {
                field.push(self.bilinear(i as f64 * sx, j as f64 * sy));
            }
        }
        Self {
            nx: x,
            ny: y,
            field,
        }
    }

    /// Bilinear value at the sample coordinates `(tx, ty)`, clamped to the grid.
    fn bilinear(&self, tx: f64, ty: f64) -> f32 {
        let (x0, y0) = (tx.floor() as usize, ty.floor() as usize);
        let (x0, y0) = (x0.min(self.nx - 1), y0.min(self.ny - 1));
        let (x1, y1) = ((x0 + 1).min(self.nx - 1), (y0 + 1).min(self.ny - 1));
        let (u, v) = ((tx - x0 as f64) as f32, (ty - y0 as f64) as f32);
        let low = self.at(x0, y0) * (1.0 - u) + self.at(x1, y0) * u;
        let high = self.at(x0, y1) * (1.0 - u) + self.at(x1, y1) * u;
        low * (1.0 - v) + high * v
    }

    /// Mean absolute slope towards the neighbours of every sample, for samples `cell`
    /// meters apart along each axis (`HeightField::AverageSlope`).
    #[must_use]
    pub fn average_slope(&self, cell: [f64; 2]) -> Self {
        let mut field = Vec::with_capacity(self.field.len());
        for j in 0..self.ny {
            for i in 0..self.nx {
                field.push(self.average_slope_at(i, j, cell));
            }
        }
        Self { field, ..*self }
    }

    /// The sample `(di, dj)` away from `(i, j)`, when it is on the grid.
    #[must_use]
    pub fn neighbour(&self, i: usize, j: usize, di: isize, dj: isize) -> Option<(usize, usize)> {
        let x = i.checked_add_signed(di).filter(|x| *x < self.nx)?;
        let y = j.checked_add_signed(dj).filter(|y| *y < self.ny)?;
        Some((x, y))
    }

    /// [`Self::average_slope`] of one sample.
    fn average_slope_at(&self, i: usize, j: usize, cell: [f64; 2]) -> f32 {
        let here = f64::from(self.at(i, j));
        let (mut sum, mut count) = (0.0, 0.0);
        for (di, dj) in NEIGHBOURS {
            let Some((x, y)) = self.neighbour(i, j, di, dj) else {
                continue;
            };
            let distance = (di as f64 * cell[0]).det_hypot(dj as f64 * cell[1]);
            sum += (here - f64::from(self.at(x, y))).abs() / distance;
            count += 1.0;
        }
        if count > 0.0 {
            (sum / count) as f32
        } else {
            0.0
        }
    }

    /// A map from a PNG: gray 0 is `a` and white is `b` (`ScalarField2(box, image, a, b)`).
    ///
    /// # Errors
    /// [`EcosystemError::Io`] when the file cannot be read or decoded.
    pub fn from_png(path: &Path, a: f64, b: f64) -> Result<Self, EcosystemError> {
        let (nx, ny, gray) = read_gray_png(path)?;
        let field = gray.iter().map(|t| (a + (b - a) * t) as f32).collect();
        Ok(Self { nx, ny, field })
    }
}

/// Offsets of the eight neighbours of a sample.
pub(crate) const NEIGHBOURS: [(isize, isize); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// Width, height and gray levels in `[0, 1]` of a PNG, like `QImage` reads them: 16-bit
/// gray as it is, anything else through `qGray` on 8 bits.
pub(crate) fn read_gray_png(path: &Path) -> Result<(usize, usize, Vec<f64>), EcosystemError> {
    let fail = |e: &dyn std::fmt::Display| EcosystemError::io(path, e);
    let file = File::open(path).map_err(|e| fail(&e))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(|e| fail(&e))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| fail(&"image too large"))?;
    let mut bytes = vec![0; size];
    let info = reader.next_frame(&mut bytes).map_err(|e| fail(&e))?;
    let channels = info.color_type.samples();
    let wide = info.bit_depth == png::BitDepth::Sixteen;
    let pixel = channels * if wide { 2 } else { 1 };
    let level = |p: &[u8]| -> f64 {
        if wide && channels <= 2 {
            return f64::from(u16::from_be_bytes([p[0], p[1]])) / 65535.0;
        }
        let sample = |c: usize| u32::from(p[c * pixel / channels]);
        let gray = if channels <= 2 {
            sample(0)
        } else {
            (sample(0) * 11 + sample(1) * 16 + sample(2) * 5) / 32
        };
        f64::from(gray) / 255.0
    };
    let gray = bytes.chunks_exact(pixel).map(level).collect();
    Ok((info.width as usize, info.height as usize, gray))
}

/// Temperature of a scene (`TemperatureMap`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TemperatureMap {
    /// Position of every cell between the coldest and the warmest of the month, in `[0, 1]`.
    pub map: ScalarField2,
    /// Temperature at 0 for each month, in degrees Celsius.
    pub min_temps: [f64; 12],
    /// Temperature at 1 for each month, in degrees Celsius.
    pub max_temps: [f64; 12],
}

/// Monthly temperatures at a reference altitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Climate {
    /// Mean temperature of each month at `height`, in degrees Celsius.
    pub temps: [f64; 12],
    /// Altitude of the measurements, in meters.
    pub height: f64,
}

impl Default for Climate {
    /// The default climate of `LoadEnv`.
    fn default() -> Self {
        Self {
            temps: DEFAULT_TEMPS,
            height: DEFAULT_TEMPS_HEIGHT,
        }
    }
}

impl TemperatureMap {
    /// The temperature over a terrain: the normalised altitude, and the monthly range from
    /// a lapse rate (`QteWindow::ComputeTemperature` and the end of `LoadEnv`).
    #[must_use]
    pub fn from_heights(heights: &ScalarField2, nx: usize, ny: usize, climate: &Climate) -> Self {
        let (min_h, max_h) = heights.get_range();
        let delta = |h: f32| (f64::from(h) - climate.height) / LAPSE;
        Self {
            map: heights.normalized().resized(nx, ny),
            min_temps: climate.temps.map(|t| delta(min_h) + t),
            max_temps: climate.temps.map(|t| delta(max_h) + t),
        }
    }
}

/// The abiotic maps of a scene (`ResourceData`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceData {
    /// Width and depth of the terrain, in meters.
    pub size: [f64; 2],
    /// Heights of the terrain, in meters.
    pub height_field: ScalarField2,
    /// Hours of sun per day for each month.
    pub sun_map: Vec<ScalarField2>,
    /// Moisture index.
    pub moist_map: ScalarField2,
    /// Temperature.
    pub temp_map: TemperatureMap,
    /// Cells where nothing may grow: any value other than 0.
    pub mask_map: ScalarField2,
    /// Exposure to wind in `[0, 1]`, when the scene has it.
    pub wind_map: Option<ScalarField2>,
}

impl ResourceData {
    /// Cells of 2 m along each axis.
    #[must_use]
    pub fn cells(&self) -> [usize; 2] {
        [(self.size[0] / 2.0) as usize, (self.size[1] / 2.0) as usize]
    }

    /// Slope angle of the terrain in radians on the grid of 2 m cells
    /// (`EcosystemSimulation::Load`).
    #[must_use]
    pub fn slope(&self) -> ScalarField2 {
        let hf = &self.height_field;
        let cell = [
            self.size[0] / (hf.nx.max(2) - 1) as f64,
            self.size[1] / (hf.ny.max(2) - 1) as f64,
        ];
        let [nx, ny] = self.cells();
        let mut slope = hf.average_slope(cell).resized(nx, ny);
        slope.field.iter_mut().for_each(|s| *s = s.det_atan());
        slope
    }

    /// Checks that every map has the size the simulation reads.
    ///
    /// # Errors
    /// [`EcosystemError::Environment`] naming the first map of the wrong size.
    pub fn validate(&self) -> Result<(), EcosystemError> {
        let [nx, ny] = self.cells();
        let check = |name: &str, map: &ScalarField2| {
            if map.nx == nx && map.ny == ny && map.field.len() == nx * ny {
                return Ok(());
            }
            let found = format!("{name} is {} x {}", map.nx, map.ny);
            Err(EcosystemError::Environment(format!(
                "{found}, the grid of 2 m cells is {nx} x {ny}"
            )))
        };
        if self.sun_map.len() != 12 {
            let count = self.sun_map.len();
            return Err(EcosystemError::Environment(format!(
                "{count} sunlight maps instead of 12"
            )));
        }
        self.sun_map
            .iter()
            .try_for_each(|m| check("a sunlight map", m))?;
        check("the moisture map", &self.moist_map)?;
        check("the temperature map", &self.temp_map.map)?;
        check("the mask", &self.mask_map)?;
        self.wind_map
            .as_ref()
            .map_or(Ok(()), |m| check("the wind map", m))
    }

    /// The scene of an upstream environment folder: `info.txt`, `heightField.png`,
    /// `mask.png`, `sunlight_0.png` to `sunlight_11.png`, `moisture.png` and an optional
    /// `wind.png` (`QteWindow::LoadEnv`).
    ///
    /// # Errors
    /// [`EcosystemError::Io`] for a missing or unreadable file,
    /// [`EcosystemError::Environment`] for an `info.txt` without its three sections or maps
    /// of the wrong size.
    pub fn load_env(dir: &Path, climate: &Climate) -> Result<Self, EcosystemError> {
        let info_path = dir.join("info.txt");
        let text =
            std::fs::read_to_string(&info_path).map_err(|e| EcosystemError::io(&info_path, &e))?;
        let info = Info::parse(&text)?;
        let png = |name: &str, a: f64, b: f64| ScalarField2::from_png(&dir.join(name), a, b);
        let height_field = png("heightField.png", info.heights[0], info.heights[1])?;
        let mut sun_map = Vec::with_capacity(12);
        for (month, [low, high]) in info.sunlight.iter().enumerate() {
            sun_map.push(png(&format!("sunlight_{month}.png"), *low, *high)?);
        }
        let moist_map = png("moisture.png", info.moisture[0], info.moisture[1])?;
        let (nx, ny) = (moist_map.nx, moist_map.ny);
        let wind_path = dir.join("wind.png");
        let wind_map = if wind_path.exists() {
            Some(ScalarField2::from_png(&wind_path, 0.0, 1.0)?)
        } else {
            None
        };
        let resources = Self {
            size: info.size,
            temp_map: TemperatureMap::from_heights(&height_field, nx, ny, climate),
            height_field,
            sun_map,
            moist_map,
            mask_map: png("mask.png", 0.0, 1.0)?,
            wind_map,
        };
        resources.validate()?;
        Ok(resources)
    }
}

/// The contents of the `info.txt` of an environment folder.
#[derive(Debug, Default)]
struct Info {
    size: [f64; 2],
    heights: [f64; 2],
    sunlight: [[f64; 2]; 12],
    moisture: [f64; 2],
}

impl Info {
    /// Parses `heightField: x y min max`, `sunlight:` with 12 `min max` lines and
    /// `moisture:` with one.
    fn parse(text: &str) -> Result<Self, EcosystemError> {
        let fail = || EcosystemError::Environment("info.txt is not complete".to_owned());
        let numbers = |line: &str| -> Vec<f64> {
            let words = line.split_whitespace();
            words.filter_map(|w| w.parse().ok()).collect()
        };
        let pair = |line: Option<&str>| -> Result<[f64; 2], EcosystemError> {
            let values = numbers(line.ok_or_else(fail)?);
            Ok([
                *values.first().ok_or_else(fail)?,
                *values.get(1).ok_or_else(fail)?,
            ])
        };
        let mut info = Self::default();
        let mut seen = 0;
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("heightField:") {
                let values = numbers(rest);
                let four: [f64; 4] = values.try_into().map_err(|_| fail())?;
                info.size = [four[0], four[1]];
                info.heights = [four[2], four[3]];
            } else if line.starts_with("sunlight:") {
                for month in &mut info.sunlight {
                    *month = pair(lines.next())?;
                }
            } else if line.starts_with("moisture:") {
                info.moisture = pair(lines.next())?;
            } else {
                continue;
            }
            seen += 1;
        }
        if seen == 3 { Ok(info) } else { Err(fail()) }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    #[test]
    fn slope_of_a_ramp_is_its_angle_inside() {
        let (nx, ny) = (9, 9);
        let field = (0..nx * ny).map(|k| (k % nx) as f32 * 2.0).collect();
        let ramp = ScalarField2 { nx, ny, field };
        let slope = ramp.average_slope([2.0, 2.0]);
        let expected = (2.0 * 1.0 + 4.0 * 2.0_f64.sqrt().recip()) / 8.0;
        assert!((f64::from(slope.at(4, 4)) - expected).abs() < 1e-6);
    }

    #[test]
    fn resizing_keeps_corners_and_interpolates() {
        let map = ScalarField2 {
            nx: 2,
            ny: 2,
            field: vec![0.0, 1.0, 2.0, 3.0],
        };
        let big = map.resized(3, 3);
        assert_eq!(big.at(0, 0), 0.0);
        assert_eq!(big.at(2, 2), 3.0);
        assert_eq!(big.at(1, 1), 1.5);
    }

    #[test]
    fn info_file_is_parsed() {
        let mut text = String::from("heightField: 40 60 100 200\nsunlight: \n");
        for month in 0..12 {
            writeln!(text, "  {month} 10").unwrap();
        }
        text.push_str("moisture: \n  0.25 1\n");
        let info = Info::parse(&text).unwrap();
        assert_eq!(info.size, [40.0, 60.0]);
        assert_eq!(info.heights, [100.0, 200.0]);
        assert_eq!(info.sunlight[11], [11.0, 10.0]);
        assert_eq!(info.moisture, [0.25, 1.0]);
        assert!(Info::parse("heightField: 1 2 3 4").is_err());
    }
}
