//! `fit_image`: fitting a species to the mask of a plant in an image
//! ([`arbrume_fit::fit_image_auto`]).
//!
//! The mask is a path to a PNG (its alpha when it has one, else white on black, or a
//! label image, red for wood and green for foliage) or a two-dimensional sequence or
//! array of coverages in `[0, 1]`, first row at the top, then with an optional `wood`
//! array of the same shape, the coverage of trunk and branches. The function runs
//! without the GIL.

use std::path::PathBuf;

use arbrume_fit::{
    FitError, ImageAutoFit, ImageFitOptions, Leaves, Silhouette, SilhouetteOptions, fit_image_auto,
    silhouette_sheet,
};
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyList, PyString, PyTuple};

use crate::fit::{base_species, to_python, value_error};

/// Keyword settings of `fit_image`.
const KEYS: [&str; 14] = [
    "wood",
    "top",
    "leaves",
    "mask_kind",
    "elevation",
    "height",
    "params",
    "seeds",
    "budget",
    "seed",
    "holdout",
    "max_factor",
    "quality",
    "threads",
];

/// The keyword settings of `fit_image`.
#[derive(Debug)]
struct Settings {
    options: ImageFitOptions,
    wood: Option<Py<PyAny>>,
    top: usize,
    threads: Option<usize>,
}

impl Settings {
    /// Parses the keywords of `fit_image`.
    fn parse(kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        let mut settings = Self {
            options: ImageFitOptions::default(),
            wood: None,
            top: 3,
            threads: None,
        };
        let Some(kwargs) = kwargs else {
            return Ok(settings);
        };
        for (key, value) in kwargs.iter() {
            let key: String = key.extract()?;
            if !KEYS.contains(&key.as_str()) {
                return Err(PyTypeError::new_err(format!(
                    "fit_image() got an unknown keyword `{key}`"
                )));
            }
            settings.set(&key, &value)?;
        }
        Ok(settings)
    }

    /// Sets the keyword `key`.
    fn set(&mut self, key: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let options = &mut self.options;
        match key {
            "wood" => self.wood = (!value.is_none()).then(|| value.clone().unbind()),
            "top" => self.top = value.extract()?,
            "leaves" => options.leaves = leaves(&value.extract::<String>()?)?,
            "mask_kind" => options.silhouette = mask_kind(&value.extract::<String>()?)?,
            "elevation" => options.elevation = value.extract()?,
            "height" => options.height = value.extract()?,
            "params" => options.parameters = value.extract()?,
            "seeds" => options.seeds = value.extract()?,
            "budget" => options.budget = value.extract()?,
            "seed" => options.seed = value.extract()?,
            "holdout" => options.holdout = value.extract()?,
            "max_factor" => options.max_factor = value.extract()?,
            "quality" => options.quality = value.extract()?,
            "threads" => self.threads = value.extract()?,
            _ => {}
        }
        Ok(())
    }
}

/// The leaves setting named `name`.
fn leaves(name: &str) -> PyResult<Leaves> {
    match name {
        "auto" => Ok(Leaves::Auto),
        "on" => Ok(Leaves::On),
        "off" => Ok(Leaves::Off),
        other => Err(PyValueError::new_err(format!(
            "leaves `{other}` is not `auto`, `on` or `off`"
        ))),
    }
}

/// The silhouette settings of the mask kind named `name`.
fn mask_kind(name: &str) -> PyResult<SilhouetteOptions> {
    match name {
        "fine" => Ok(SilhouetteOptions::default()),
        "outline" => Ok(SilhouetteOptions::outline()),
        other => Err(PyValueError::new_err(format!(
            "mask_kind `{other}` is not `fine` or `outline`"
        ))),
    }
}

/// A 2D array argument as its width and its values, row-major.
fn grid(value: &Bound<'_, PyAny>) -> PyResult<(usize, Vec<f32>)> {
    let rows: Vec<Vec<f32>> = value.extract().map_err(|_| {
        PyTypeError::new_err("a mask is a path to a PNG or a 2D array of coverages")
    })?;
    let width = rows.first().map_or(0, Vec::len);
    if rows.iter().any(|row| row.len() != width) {
        return Err(PyValueError::new_err(
            "the rows of the mask differ in length",
        ));
    }
    Ok((width, rows.into_iter().flatten().collect()))
}

/// A mask argument (see the module documentation), framed, with the coverage of the
/// wood `wood` when given.
fn silhouette(
    mask: &Bound<'_, PyAny>,
    wood: Option<&Bound<'_, PyAny>>,
    options: &SilhouetteOptions,
) -> PyResult<Silhouette> {
    let path: Option<PathBuf> = if mask.is_instance_of::<PyString>() {
        Some(mask.extract()?)
    } else {
        mask.call_method0("__fspath__")
            .ok()
            .map(|p| p.extract())
            .transpose()?
    };
    if let Some(path) = path {
        if wood.is_some() {
            return Err(PyValueError::new_err(
                "wood goes with an array mask; a PNG carries its labels",
            ));
        }
        let bytes = std::fs::read(&path)
            .map_err(|e| PyValueError::new_err(format!("{}: {e}", path.display())))?;
        return Silhouette::from_png(&bytes, options).map_err(|e| value_error(&e));
    }
    let (width, values) = grid(mask)?;
    let wood = wood.map(grid).transpose()?;
    if wood.as_ref().is_some_and(|(w, _)| *w != width) {
        return Err(PyValueError::new_err("mask and wood differ in shape"));
    }
    let wood = wood.as_ref().map(|(_, values)| values.as_slice());
    Silhouette::from_masks(width, values.len() / width.max(1), &values, wood, options)
        .map_err(|e| value_error(&e))
}

/// The base species of `species`: `None` or `"auto"` for every preset but the rooted
/// copies, one species (preset name, path or TOML text) or a list of them.
fn bases(species: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<(String, String)>> {
    let auto = || {
        arbrume_gen::presets()
            .iter()
            .filter(|(name, _)| !name.ends_with("_rooted"))
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect()
    };
    let Some(species) = species.filter(|s| !s.is_none()) else {
        return Ok(auto());
    };
    if species.extract::<String>().is_ok_and(|name| name == "auto") {
        return Ok(auto());
    }
    let one = |item: &Bound<'_, PyAny>| base_species(item).map(|(text, label)| (label, text));
    let many: Option<Vec<Bound<'_, PyAny>>> = match species.cast::<PyList>() {
        Ok(list) => Some(list.iter().collect()),
        Err(_) => species.cast::<PyTuple>().ok().map(|t| t.iter().collect()),
    };
    if let Some(items) = many {
        let mut bases = items.iter().map(one).collect::<PyResult<Vec<_>>>()?;
        for at in 0..bases.len() {
            if bases[..at].iter().any(|(label, _)| *label == bases[at].0) {
                bases[at].0 = format!("{}_{}", bases[at].0, at + 1);
            }
        }
        return Ok(bases);
    }
    Ok(vec![one(species)?])
}

/// The result of `fit_image` as a dict.
fn result<'py>(
    py: Python<'py>,
    target: &Silhouette,
    fit: &ImageAutoFit,
) -> PyResult<Bound<'py, PyDict>> {
    let best = &fit.fits[0];
    let out = PyDict::new(py);
    out.set_item("toml", &best.toml)?;
    out.set_item("species", &best.label)?;
    out.set_item("age", best.fitted.age)?;
    out.set_item("scale", best.fitted.scale)?;
    out.set_item("leaves", best.leaves)?;
    let factors = PyDict::new(py);
    for (name, factor) in &best.fitted.factors {
        factors.set_item(name, factor)?;
    }
    out.set_item("factors", factors)?;
    out.set_item("report", to_python(py, &best.report)?)?;
    let ranking =
        serde_json::to_value(&fit.ranking).map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    out.set_item("ranking", to_python(py, &ranking)?)?;
    let fits = PyList::empty(py);
    for other in &fit.fits {
        let entry = PyDict::new(py);
        entry.set_item("species", &other.label)?;
        entry.set_item("toml", &other.toml)?;
        entry.set_item("report", to_python(py, &other.report)?)?;
        fits.append(entry)?;
    }
    out.set_item("fits", fits)?;
    let mut row = vec![target];
    row.extend(best.silhouettes.iter());
    let sheet = silhouette_sheet(&row)
        .to_png()
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    out.set_item("sheet", PyBytes::new(py, &sheet))?;
    Ok(out)
}

/// Fits a species to the mask of a plant in an image.
///
/// `mask` is a path to a PNG or a 2D array of coverages (see the module documentation),
/// `species` the base species: `None` or `"auto"` for every preset but the rooted
/// copies, a preset name, a species file or TOML text, or a list of them. Several are
/// screened against the mask and the `top` closest fitted. Keyword settings, with the
/// defaults of `arbrume fit-image`: `wood` (with an array mask), `top` (3), `leaves` (`"auto"`, `"on"`, `"off"`),
/// `mask_kind` (`"fine"` or `"outline"`), `elevation` (0.0 degrees), `height` (meters,
/// sets the scale), `params` (list of `"age"` and jitterable names), `seeds` (4),
/// `budget` (600 candidates per fitted species), `seed` (0), `holdout` (16),
/// `max_factor`, `quality` (1.0) and `threads` (default: the global pool). Returns a
/// dict: `toml` (the fitted species file of the best fit), `species` (its base), `age`,
/// `scale`, `leaves`, `factors`, `report`, `ranking` (every screened species, closest
/// first), `fits` (every fit, best first) and `sheet` (PNG bytes: the target silhouette,
/// then plants of the fitted species). The result does not depend on the number of
/// threads.
#[pyfunction]
#[pyo3(signature = (mask, species=None, **options))]
pub fn fit_image<'py>(
    py: Python<'py>,
    mask: &Bound<'py, PyAny>,
    species: Option<&Bound<'py, PyAny>>,
    options: Option<&Bound<'py, PyDict>>,
) -> PyResult<Bound<'py, PyDict>> {
    let settings = Settings::parse(options)?;
    let wood = settings.wood.as_ref().map(|wood| wood.bind(py));
    let target = silhouette(mask, wood, &settings.options.silhouette)?;
    let bases = bases(species)?;
    let run = || fit_image_auto(&target, &bases, settings.top, &settings.options);
    let fit = py.detach(|| match settings.threads {
        Some(threads) => rayon::ThreadPoolBuilder::new()
            .num_threads(threads.max(1))
            .build()
            .map_err(|e| FitError::Io(e.to_string()))
            .and_then(|pool| pool.install(run)),
        None => run(),
    });
    let fit = fit.map_err(|e| value_error(&e))?;
    result(py, &target, &fit)
}
