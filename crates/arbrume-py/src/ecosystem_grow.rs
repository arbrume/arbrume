//! `Ecosystem.grow`: the mature trees grouped by species, height and vigor, the variants
//! of each group grown among their real neighbours, and the forest of the groups
//! (`arbrume ecosystem --grow`).
//!
//! The keyword options and their defaults are those of the command line:
//! `min_height` (0 m), `variants` (1 per group), `age_bands` (4), `vigor_bands` (2),
//! `stand_radius` (6 m), `quality` (1), `lods` (3), `impostor` (`True`), `saplings`
//! (`False`: the young plants under 4 m), `sapling_bands` (3), `sapling_light_bands`
//! (2: bands of the light under the canopy, 0 for the open), `tile` (256 m: the side of
//! the forest tiles) and `whole_files` (`False`: also the instanced `.glb` and the
//! instance tables of the whole terrain). An unknown keyword raises `TypeError`, a tile
//! side under 1 m or a grid of too many tiles `ValueError`.

use std::path::PathBuf;

use arbrume_ecosystem::GrowOptions;
use arbrume_ecosystem::pipeline::grow_forest;
use arbrume_ecosystem::variants::GroupedForest;
use arbrume_export::ExportOptions;
use arbrume_forest::write_forest;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::ecosystem::{Ecosystem, ecosystem_error};

/// Removes `key` from `dict` and extracts it, or gives `default`.
fn take<'py, T: FromPyObjectOwned<'py>>(
    dict: &Bound<'py, PyDict>,
    key: &str,
    default: T,
) -> PyResult<T> {
    let Some(value) = dict.get_item(key)? else {
        return Ok(default);
    };
    dict.del_item(key)?;
    value.extract().map_err(Into::into)
}

/// The grow options of `kwargs`.
fn options(kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<GrowOptions> {
    let defaults = GrowOptions::default();
    let Some(kwargs) = kwargs else {
        return Ok(defaults);
    };
    let dict = kwargs.copy()?;
    let saplings: bool = take(&dict, "saplings", false)?;
    let sapling_bands: usize = take(&dict, "sapling_bands", 3)?;
    let options = GrowOptions {
        min_height: take(&dict, "min_height", defaults.min_height)?,
        variants: take(&dict, "variants", defaults.variants)?,
        age_bands: take(&dict, "age_bands", defaults.age_bands)?,
        vigor_bands: take(&dict, "vigor_bands", defaults.vigor_bands)?,
        stand_radius: take(&dict, "stand_radius", defaults.stand_radius)?,
        quality: take(&dict, "quality", defaults.quality)?,
        lods: take(&dict, "lods", defaults.lods)?,
        impostor: take(&dict, "impostor", defaults.impostor)?,
        saplings: saplings.then_some(sapling_bands),
        sapling_light_bands: take(&dict, "sapling_light_bands", defaults.sapling_light_bands)?,
        tile: take(&dict, "tile", defaults.tile)?,
        whole_files: take(&dict, "whole_files", defaults.whole_files)?,
    };
    if let Some((key, _)) = dict.iter().next() {
        return Err(PyTypeError::new_err(format!(
            "grow() got an unexpected keyword argument {key}"
        )));
    }
    Ok(options)
}

/// Adds what the grouping did to the `report` of `raw`.
fn add_report(raw: &Bound<'_, PyDict>, grouped: &GroupedForest, saplings: usize) -> PyResult<()> {
    let report = raw
        .get_item("report")?
        .ok_or_else(|| PyRuntimeError::new_err("forest result without a report"))?;
    let report = report.cast::<PyDict>()?;
    report.set_item("groups", grouped.groups.len())?;
    report.set_item("sapling_groups", grouped.sapling_groups)?;
    report.set_item("saplings", saplings)?;
    report.set_item("unique_meshes", grouped.unique_meshes())?;
    report.set_item("stand_trees", grouped.stand_trees)?;
    report.set_item(
        "calibration_seconds",
        grouped.calibration_time.as_secs_f64(),
    )?;
    Ok(())
}

/// Groups and grows the trees of `ecosystem`, writes the forest into `out` when given,
/// and returns the raw forest dict of `forest_build`.
pub fn grow<'py>(
    ecosystem: &Ecosystem,
    py: Python<'py>,
    out: Option<PathBuf>,
    kwargs: Option<&Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyDict>> {
    let options = options(kwargs)?;
    options
        .check_tiles(&ecosystem.terrain)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let (trees, state) = ecosystem
        .with_sim(py, |sim| {
            let trees = sim.trees(&ecosystem.preset)?;
            Ok((trees, sim.state()?.clone()))
        })
        .map_err(ecosystem_error)?;
    let (grouped, report) = ecosystem
        .in_pool(py, || {
            grow_forest(
                &trees,
                &ecosystem.preset,
                &ecosystem.terrain,
                &state,
                &ecosystem.base,
                &options,
            )
        })
        .map_err(ecosystem_error)?;
    if let Some(dir) = out {
        let export = ExportOptions::default();
        ecosystem
            .in_pool(py, || {
                write_forest(&grouped.forest, &options.output(), &export, &dir)
            })
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    }
    let raw = crate::forest::result(py, &grouped.forest)?;
    add_report(&raw, &grouped, report.saplings)?;
    Ok(raw)
}
