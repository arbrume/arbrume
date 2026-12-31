//! `size_curve` and `preset_info`: the size of a plant at several ages, without meshing
//! it (`arbrume_gen::sizes`), and the sizes a preset reaches over its range of ages and
//! scales.

use arbrume_gen::{GenParams, Size, preset, sizes, textured_species};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::convert::{gen_error, json_to_py};
use crate::job::{Options, SpeciesCache, age, params, species_text};

/// `size` as a dict.
fn size_dict<'py>(py: Python<'py>, size: &Size) -> PyResult<Bound<'py, PyAny>> {
    let value = serde_json::to_value(size).map_err(|e| PyValueError::new_err(e.to_string()))?;
    json_to_py(py, &value)
}

/// Height, spread and crown base of the plant of `species` at each age of `ages`,
/// grown without meshing, its roots left out.
///
/// Takes the keyword options of `generate`: `scale`, `quality`, `leaves`, `textures`,
/// `surroundings`, `water`, `guides`, `roots`, `soil`, `snow` and overrides change the sizes,
/// `junctions` does not. Returns one dict per age, in the order of `ages`: `age`,
/// `height`, `width` (along X and Z), `spread` (the larger width) and `crown_base` (the
/// lowest leaf point, `None` without leaves), in meters. The leaves are placed as the
/// mesh places them, so the sizes are those of the mesh within a fraction of a branch
/// radius. Raises `ValueError` for an invalid species, age or parameter.
#[pyfunction]
#[pyo3(signature = (species, ages, seed=0, **options))]
pub fn size_curve<'py>(
    py: Python<'py>,
    species: &Bound<'py, PyAny>,
    ages: Vec<i64>,
    seed: i128,
    options: Option<&Bound<'py, PyDict>>,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let text = species_text(species)?;
    let options = Options::parse(options)?;
    let species = SpeciesCache::default().get(text, &options.overrides)?;
    let species = if options.textures {
        textured_species(&species).into_owned()
    } else {
        species.as_ref().clone()
    };
    let ages = ages
        .into_iter()
        .map(|value| age(Some(value)))
        .collect::<PyResult<Vec<u16>>>()?;
    let base = params(crate::job::seed(seed)?, 0, &options);
    let grown = py.detach(|| sizes(&species, &base, &ages));
    let grown = grown.map_err(|e| gen_error(&e))?;
    grown.iter().map(|size| size_dict(py, size)).collect()
}

/// The range of ages and scales of the preset `name` (its `[variation]` table) and the
/// size of the plant of seed 0 at both ends: youngest at the smallest scale and oldest
/// at the largest. Returns a dict with `name`, `ages`, `scales`, `smallest` and
/// `largest` (dicts as those of `size_curve`). Raises `ValueError` for an unknown
/// preset.
#[pyfunction]
pub fn preset_info<'py>(py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyDict>> {
    let species =
        preset(name).ok_or_else(|| PyValueError::new_err(format!("no preset named `{name}`")))?;
    let variation = &species.variation;
    let [young, old] = variation.age;
    let [small, large] = variation.scale;
    let ends = py.detach(|| {
        let at = |plant_age, scale| arbrume_gen::size(&species, &end_params(plant_age, scale));
        Ok::<_, arbrume_gen::GenError>((at(young, small)?, at(old, large)?))
    });
    let (smallest, largest) = ends.map_err(|e| gen_error(&e))?;
    let info = PyDict::new(py);
    info.set_item("name", name)?;
    info.set_item("ages", (young, old))?;
    info.set_item("scales", (small, large))?;
    info.set_item("smallest", size_dict(py, &smallest)?)?;
    info.set_item("largest", size_dict(py, &largest)?)?;
    Ok(info)
}

/// Parameters of the plant of seed 0 at `plant_age` and `scale`.
fn end_params(plant_age: u16, scale: f32) -> GenParams {
    GenParams::new(0, plant_age).with_scale(scale)
}
