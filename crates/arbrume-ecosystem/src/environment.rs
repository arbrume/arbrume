//! A scene from a terrain alone: abiotic maps and light patterns computed here, for when
//! no measured or painted map is at hand.
//!
//! These are Arbrume's own approximations, not ports: upstream simulates the sunlight with
//! terrain shadows and derives the moisture from a breached flow model.
//!
//! * Sunlight: for the middle of each month, the hours during which the sun is above the
//!   horizon and in front of the slope, from the solar declination and the latitude, times
//!   the clear share of the sky. A map seen from above has east to the right (`+x`) and
//!   north to the top (`-y`).
//! * Moisture: the topographic wetness index `ln(a / tan(slope))` with the upslope area
//!   `a` routed to the steepest lower neighbour, rescaled to `[0, 1]`.
//! * Temperature: the upstream lapse-rate model ([`TemperatureMap::from_heights`]).
//! * Light patterns: a disc of shade as wide as the crown, densest under the trunk
//!   ([`disc_lip`]).

use std::f64::consts::PI;

use arbrume_forest::Terrain;

use crate::buffers::DIM_LIP;
use crate::ecosystem_data::{EcosystemData, Lip};
use crate::error::EcosystemError;
use crate::resource_map::{Climate, ResourceData, ScalarField2, TemperatureMap};

/// Day of the year at the middle of each month.
const MID_MONTH: [f64; 12] = [
    15.0, 46.0, 74.0, 105.0, 135.0, 166.0, 196.0, 227.0, 258.0, 288.0, 319.0, 349.0,
];
/// Steps of the sun over a day.
const SUN_STEPS: usize = 144;
/// Smallest slope tangent of the wetness index, so that flat ground stays finite.
const MIN_TANGENT: f64 = 1e-3;

/// Where and under which sky a terrain lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    /// Latitude, in degrees, positive north.
    pub latitude: f64,
    /// Share of the daylight hours with direct sun, per month, in `[0, 1]`.
    pub clear_sky: [f64; 12],
    /// Monthly temperatures.
    pub climate: Climate,
}

impl Default for Site {
    /// 45 degrees north under a clear sky, with the default climate.
    fn default() -> Self {
        Self {
            latitude: 45.0,
            clear_sky: [1.0; 12],
            climate: Climate::default(),
        }
    }
}

/// Unit vectors `(east, north, up)` to the sun over the day of `month`, above the horizon.
fn sun_directions(latitude: f64, month: usize) -> Vec<[f64; 3]> {
    let phi = latitude.to_radians();
    let declination =
        -23.44_f64.to_radians() * (2.0 * PI * (MID_MONTH[month] + 10.0) / 365.0).cos();
    let steps = (0..SUN_STEPS).map(|k| -PI + 2.0 * PI * (k as f64 + 0.5) / SUN_STEPS as f64);
    let direction = |omega: f64| {
        let up = phi.sin() * declination.sin() + phi.cos() * declination.cos() * omega.cos();
        let north = phi.cos() * declination.sin() - phi.sin() * declination.cos() * omega.cos();
        [-declination.cos() * omega.sin(), north, up]
    };
    steps.map(direction).filter(|d| d[2] > 0.0).collect()
}

/// Hours of sun per day on every 2 m cell for `month`.
fn sunlight(terrain: &Terrain, cells: [usize; 2], site: &Site, month: usize) -> ScalarField2 {
    let suns = sun_directions(site.latitude, month);
    let step_hours = 24.0 / SUN_STEPS as f64 * site.clear_sky[month];
    let [ox, oz] = terrain.origin();
    let mut field = Vec::with_capacity(cells[0] * cells[1]);
    for j in 0..cells[1] {
        for i in 0..cells[0] {
            let (x, z) = (ox + i as f32 * 2.0 + 1.0, oz + j as f32 * 2.0 + 1.0);
            let [gx, gz] = terrain.gradient(x, z);
            let normal = [-f64::from(gx), f64::from(gz), 1.0];
            let facing =
                |s: &&[f64; 3]| normal[0] * s[0] + normal[1] * s[1] + normal[2] * s[2] > 0.0;
            field.push((suns.iter().filter(facing).count() as f64 * step_hours) as f32);
        }
    }
    ScalarField2 {
        nx: cells[0],
        ny: cells[1],
        field,
    }
}

/// The topographic wetness index of a height grid with samples `cell` meters apart,
/// rescaled to `[0, 1]`.
#[must_use]
pub fn wetness_index(heights: &ScalarField2, cell: f64) -> ScalarField2 {
    let (nx, ny) = (heights.nx as i64, heights.ny as i64);
    let mut order: Vec<usize> = (0..heights.field.len()).collect();
    order.sort_by(|a, b| heights.field[*b].total_cmp(&heights.field[*a]));
    let mut area = vec![cell * cell; heights.field.len()];
    let mut tangent = vec![MIN_TANGENT; heights.field.len()];
    for index in order {
        let (i, j) = (index as i64 % nx, index as i64 / nx);
        let mut steepest: Option<(f64, usize)> = None;
        for (di, dj) in (-1..=1).flat_map(|di| (-1..=1).map(move |dj| (di, dj))) {
            let (x, y) = (i + di, j + dj);
            if (di == 0 && dj == 0) || x < 0 || y < 0 || x >= nx || y >= ny {
                continue;
            }
            let lower = (x + nx * y) as usize;
            let drop = f64::from(heights.field[index] - heights.field[lower]);
            let slope = drop / (cell * (di as f64).hypot(dj as f64));
            if slope > steepest.map_or(0.0, |(s, _)| s) {
                steepest = Some((slope, lower));
            }
        }
        if let Some((slope, lower)) = steepest {
            area[lower] += area[index];
            tangent[index] = slope.max(MIN_TANGENT);
        }
    }
    let index = area
        .iter()
        .zip(&tangent)
        .map(|(a, t)| ((a / cell) / t).ln() as f32);
    let field = index.collect();
    ScalarField2 { field, ..*heights }.normalized()
}

impl ResourceData {
    /// The scene of a terrain: sunlight, moisture and temperature computed from its shape
    /// (see the module), nothing masked, no wind.
    ///
    /// # Errors
    /// [`EcosystemError::Environment`] for a terrain smaller than 20 m.
    pub fn from_terrain(terrain: &Terrain, site: &Site) -> Result<Self, EcosystemError> {
        let size = terrain.size();
        if size[0] < 20.0 || size[1] < 20.0 {
            return Err(EcosystemError::Environment(format!(
                "a terrain of {} x {} m, the simulation needs 20 m",
                size[0], size[1]
            )));
        }
        let size = [f64::from(size[0]).floor(), f64::from(size[1]).floor()];
        let cells = [(size[0] / 2.0) as usize, (size[1] / 2.0) as usize];
        let [ox, oz] = terrain.origin();
        let mut ground = Vec::with_capacity(cells[0] * cells[1]);
        for j in 0..cells[1] {
            for i in 0..cells[0] {
                ground.push(terrain.height(ox + i as f32 * 2.0 + 1.0, oz + j as f32 * 2.0 + 1.0));
            }
        }
        let ground = ScalarField2 {
            nx: cells[0],
            ny: cells[1],
            field: ground,
        };
        let [columns, rows] = terrain.samples();
        let height_field = ScalarField2 {
            nx: columns,
            ny: rows,
            field: terrain.heights().to_vec(),
        };
        Ok(Self {
            size,
            sun_map: (0..12).map(|m| sunlight(terrain, cells, site, m)).collect(),
            moist_map: wetness_index(&ground, 2.0),
            temp_map: TemperatureMap::from_heights(
                &height_field,
                cells[0],
                cells[1],
                &site.climate,
            ),
            mask_map: ScalarField2::constant(cells[0], cells[1], 0.0),
            wind_map: None,
            height_field,
        })
    }
}

/// A light pattern for a tree of `height` meters with a crown of `radius` meters that lets
/// `transparency` of the light through under the trunk: shade falls off linearly to the
/// edge of the crown.
#[must_use]
pub fn disc_lip(height: f64, radius: f64, transparency: f64) -> Lip {
    let reach = ((radius / 2.0).ceil() as usize).min(DIM_LIP as usize / 2);
    let size = 2 * reach + 1;
    let mut values = Vec::with_capacity(size * size);
    for (row, column) in (0..size).flat_map(|r| (0..size).map(move |c| (r, c))) {
        let (dx, dy) = (column as f64 - reach as f64, row as f64 - reach as f64);
        let distance = 2.0 * dx.hypot(dy);
        let shade = (1.0 - transparency) * (1.0 - distance / (radius + 2.0)).max(0.0);
        values.push(shade as f32);
    }
    Lip {
        height,
        size,
        values,
    }
}

impl EcosystemData {
    /// Gives every species without a light pattern ten of them, one per 5 m of height up
    /// to 50 m, from its crown slope and transparency ([`disc_lip`]).
    pub fn generate_lips(&mut self) {
        for plant in self.plants.iter_mut().filter(|p| p.lips.is_empty()) {
            let heights = (0..10).map(|bucket| 5.0 * f64::from(bucket) + 2.5);
            let lip = |h: f64| disc_lip(h, plant.get_canopy_radius(h), plant.ct);
            plant.lips = heights.map(lip).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_at_the_equinox_lasts_twelve_hours_on_flat_ground() {
        let terrain = Terrain::flat([0.0, 0.0], [40.0, 40.0], 100.0);
        let scene = ResourceData::from_terrain(&terrain, &Site::default()).unwrap();
        let march = scene.sun_map[2].at(3, 3);
        assert!((march - 12.0).abs() < 0.5, "{march}");
        assert!(scene.sun_map[5].at(3, 3) > 15.0);
        assert!(scene.sun_map[11].at(3, 3) < 9.0);
        scene.validate().unwrap();
    }

    #[test]
    fn a_north_slope_sees_less_sun_than_a_south_slope() {
        let ridge: Vec<f32> = (0..3)
            .flat_map(|j| [0.0, 0.0].map(|h: f32| h + 80.0 * (j % 2) as f32))
            .collect();
        let terrain = Terrain::from_grid([0.0, 0.0], [80.0, 160.0], 2, 3, ridge).unwrap();
        let scene = ResourceData::from_terrain(&terrain, &Site::default()).unwrap();
        let (north, south) = (scene.sun_map[11].at(10, 20), scene.sun_map[11].at(10, 60));
        assert!(north < south, "{north} {south}");
    }

    #[test]
    fn water_gathers_at_the_bottom_of_a_valley() {
        let (nx, ny) = (21, 21);
        let field = (0..nx * ny).map(|k| ((k % nx) as f32 - 10.0).abs() + (k / nx) as f32 * 0.1);
        let valley = ScalarField2 {
            nx,
            ny,
            field: field.collect(),
        };
        let wet = wetness_index(&valley, 2.0);
        assert!(wet.at(10, 15) > wet.at(2, 15));
        assert_eq!(wet.get_range(), (0.0, 1.0));
    }

    #[test]
    fn a_disc_pattern_is_densest_under_the_trunk_and_fits_its_slot() {
        let lip = disc_lip(30.0, 9.0, 0.2);
        assert_eq!(lip.size, 11);
        assert_eq!(lip.values[5 * 11 + 5], 0.8);
        assert!(lip.values[0] < 0.2);
        assert!(disc_lip(50.0, 90.0, 0.0).size <= DIM_LIP as usize);
    }
}
