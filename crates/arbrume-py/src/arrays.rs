//! A table of named arrays built once outside the GIL and never changed afterwards: the
//! grids and the trees of an ecosystem at one moment. Python views its arrays through
//! [`crate::buffer::Buffer`] without copying them.

use std::sync::Arc;

use bytemuck::cast_slice;
use pyo3::exceptions::PyKeyError;
use pyo3::prelude::*;

use crate::buffer::{Buffer, Source};
use crate::data::{Element, View};

/// The values of one array.
#[derive(Debug, Clone, PartialEq)]
pub enum Values {
    /// `float32`.
    F32(Vec<f32>),
    /// `int32`.
    I32(Vec<i32>),
    /// `uint16`.
    U16(Vec<u16>),
    /// `uint8`.
    U8(Vec<u8>),
}

impl Values {
    /// The bytes and the element type.
    fn bytes(&self) -> (&[u8], Element) {
        match self {
            Self::F32(values) => (cast_slice(values), Element::F32),
            Self::I32(values) => (cast_slice(values), Element::I32),
            Self::U16(values) => (cast_slice(values), Element::U16),
            Self::U8(values) => (values.as_slice(), Element::U8),
        }
    }

    /// Number of elements.
    fn len(&self) -> usize {
        match self {
            Self::F32(values) => values.len(),
            Self::I32(values) => values.len(),
            Self::U16(values) => values.len(),
            Self::U8(values) => values.len(),
        }
    }
}

/// One named array, C-contiguous over `shape`.
#[derive(Debug, Clone, PartialEq)]
struct Array {
    name: &'static str,
    values: Values,
    shape: Vec<usize>,
}

/// Named arrays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arrays {
    arrays: Vec<Array>,
}

impl Arrays {
    /// Adds the array `name` of `shape`.
    ///
    /// # Panics
    /// When the shape does not hold exactly the values: a bug of the caller.
    pub fn push(&mut self, name: &'static str, values: Values, shape: &[usize]) {
        assert_eq!(
            values.len(),
            shape.iter().product::<usize>(),
            "array {name}"
        );
        self.arrays.push(Array {
            name,
            values,
            shape: shape.to_vec(),
        });
    }

    /// The bytes of array `index`, one element per row.
    pub fn view(&self, index: usize) -> View<'_> {
        let (bytes, element) = self.arrays[index].values.bytes();
        View {
            bytes,
            element,
            columns: 1,
        }
    }

    /// The shape of array `index`.
    pub fn shape(&self, index: usize) -> &[usize] {
        &self.arrays[index].shape
    }

    /// The name of array `index`.
    pub fn name(&self, index: usize) -> &'static str {
        self.arrays[index].name
    }

    /// The names of the arrays, in order.
    pub fn names(&self) -> Vec<&'static str> {
        self.arrays.iter().map(|array| array.name).collect()
    }
}

/// The raw buffer of the array `name` of `table`; `KeyError` when there is none.
pub fn buffer(table: &Arc<Arrays>, name: &str) -> PyResult<Buffer> {
    let index = table
        .arrays
        .iter()
        .position(|array| array.name == name)
        .ok_or_else(|| PyKeyError::new_err(format!("no array named `{name}`")))?;
    Ok(Buffer::of(Source::Table(Arc::clone(table), index)))
}

/// `numpy.asarray` of the array `name` of `table`.
pub fn array<'py>(py: Python<'py>, table: &Arc<Arrays>, name: &str) -> PyResult<Bound<'py, PyAny>> {
    let buffer = Bound::new(py, buffer(table, name)?)?;
    py.import("numpy")?.call_method1("asarray", (buffer,))
}
