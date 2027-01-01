//! Snow from Python: the `snow` keyword.
//!
//! `snow` is the snow resting on a level surface under the open sky in kg/m² (a number),
//! or a dict of `load` (the same) and `young_modulus` (of the branches, in Pa). See
//! `docs/snow.md`.

use arbrume_gen::Snow;
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::convert::py_to_json;

/// The snow of `value`: `None`, a number (the load) or a dict.
pub fn parse(value: &Bound<'_, PyAny>) -> PyResult<Option<Snow>> {
    if value.is_none() {
        return Ok(None);
    }
    let snow = if let Ok(load) = value.extract::<f64>() {
        Snow::new(load as f32)
    } else if value.cast::<PyDict>().is_ok() {
        serde_json::from_value(py_to_json(value)?)
            .map_err(|error| PyValueError::new_err(format!("snow: {error}")))?
    } else {
        return Err(PyTypeError::new_err(
            "`snow` must be a number (kg/m²) or a dict",
        ));
    };
    let fail = |reason| PyValueError::new_err(format!("snow: {reason}"));
    snow.validate().map_err(fail)?;
    Ok(Some(snow))
}
