//! Read-only arrays exported to Python through the buffer protocol.
//!
//! # Choice of bridge
//!
//! The `numpy` crate needs the full C API of `NumPy` and `CPython` and is not usable with
//! the stable ABI. The buffer protocol (`bf_getbuffer`, PEP 3118) is part of the limited
//! API since Python 3.11, so an `abi3-py311` wheel can export it, and `numpy.asarray`
//! turns such a buffer into an array without copying: the array's `base` is a
//! `memoryview` whose `obj` is the [`Buffer`], which holds an `Arc` to the tree data.
//! The data stays alive as long as any array or memoryview of it, whatever happens to the
//! `Tree` object. The buffer is read-only, so `NumPy` marks the arrays non-writable;
//! `numpy.array(a)` or `a.copy()` gives a writable copy.
//!
//! The same objects work without `NumPy`: `memoryview(buffer)` and Blender's
//! `foreach_set` accept them directly.
//!
//! A buffer views one array of a tree ([`TreeData`]) or one array of a table of named
//! arrays ([`Arrays`]: the grids and the trees of an ecosystem), with one to three axes.

use std::ffi::c_int;
use std::sync::Arc;

use pyo3::exceptions::PyBufferError;
use pyo3::ffi;
use pyo3::prelude::*;

use crate::arrays::Arrays;
use crate::data::{Field, TreeData, View};

/// Most axes of an exported array.
const MAX_AXES: usize = 3;

/// The data a buffer views.
#[derive(Debug, Clone)]
pub enum Source {
    /// One array of a tree.
    Tree(Arc<TreeData>, Field),
    /// The array with this index in a table.
    Table(Arc<Arrays>, usize),
}

impl Source {
    /// The bytes of the array.
    fn view(&self) -> View<'_> {
        match self {
            Self::Tree(owner, field) => owner.view(*field),
            Self::Table(owner, index) => owner.view(*index),
        }
    }

    /// The extent of each axis.
    fn axes(&self) -> Vec<usize> {
        match self {
            Self::Tree(..) => {
                let view = self.view();
                if view.columns == 1 {
                    vec![view.rows()]
                } else {
                    vec![view.rows(), view.columns]
                }
            }
            Self::Table(owner, index) => owner.shape(*index).to_vec(),
        }
    }
}

/// Read-only buffer over one array of a tree or of an ecosystem.
///
/// Implements the buffer protocol: C-contiguous, one to three axes, native byte order.
/// Get one from the `buffer` method of `MeshPart`, `Skeleton`, `Organs`, `EcosystemMaps`
/// or `EcosystemTrees`; the array properties of those classes are `numpy.asarray` of it.
#[pyclass(frozen, module = "arbrume._arbrume")]
#[derive(Debug)]
pub struct Buffer {
    source: Source,
    ndim: c_int,
    shape: [ffi::Py_ssize_t; MAX_AXES],
    strides: [ffi::Py_ssize_t; MAX_AXES],
}

impl Buffer {
    /// A buffer over `field` of `owner`.
    pub fn new(owner: Arc<TreeData>, field: Field) -> Self {
        Self::of(Source::Tree(owner, field))
    }

    /// A buffer over `source`.
    pub fn of(source: Source) -> Self {
        let item = source.view().element.size().cast_signed();
        let axes = source.axes();
        let mut shape = [0; MAX_AXES];
        let mut strides = [0; MAX_AXES];
        let mut stride = item;
        for (axis, extent) in axes.iter().enumerate().rev() {
            shape[axis] = extent.cast_signed();
            strides[axis] = stride;
            stride *= extent.cast_signed();
        }
        Self {
            source,
            ndim: axes.len().try_into().unwrap_or(0),
            shape,
            strides,
        }
    }

    /// The extents of the axes in use.
    fn axes(&self) -> &[ffi::Py_ssize_t] {
        &self.shape[..self.ndim as usize]
    }

    /// Whether the layout is also Fortran-contiguous (at most one non-trivial axis).
    fn is_fortran_contiguous(&self) -> bool {
        self.axes().iter().filter(|extent| **extent > 1).count() <= 1
    }
}

/// `true` when every bit of `request` is set in `flags`.
const fn wants(flags: c_int, request: c_int) -> bool {
    flags & request == request
}

#[pymethods]
impl Buffer {
    /// Fills `view` for a consumer; refuses writable and Fortran-order requests that
    /// the layout cannot satisfy.
    ///
    /// # Safety
    ///
    /// `view` is the `Py_buffer` passed by the interpreter to `bf_getbuffer`. Every
    /// pointer stored in it (data, format, shape, strides) stays valid as long as
    /// `view.obj`, a new reference to this buffer, is alive: the data and the shape
    /// arrays live in the buffer object or in the `Arc` it holds, and are never mutated.
    unsafe fn __getbuffer__(
        slf: &Bound<'_, Self>,
        view: *mut ffi::Py_buffer,
        flags: c_int,
    ) -> PyResult<()> {
        if view.is_null() {
            return Err(PyBufferError::new_err("null Py_buffer"));
        }
        let this = slf.get();
        if wants(flags, ffi::PyBUF_WRITABLE) {
            return Err(PyBufferError::new_err("arbrume arrays are read-only"));
        }
        if wants(flags, ffi::PyBUF_F_CONTIGUOUS) && !this.is_fortran_contiguous() {
            return Err(PyBufferError::new_err("arbrume arrays are C-contiguous"));
        }
        let data = this.source.view();
        let format = if wants(flags, ffi::PyBUF_FORMAT) {
            data.element.format().as_ptr().cast_mut()
        } else {
            std::ptr::null_mut()
        };
        let shape = if wants(flags, ffi::PyBUF_ND) {
            this.shape.as_ptr().cast_mut()
        } else {
            std::ptr::null_mut()
        };
        let strides = if wants(flags, ffi::PyBUF_STRIDES) {
            this.strides.as_ptr().cast_mut()
        } else {
            std::ptr::null_mut()
        };
        // SAFETY: `view` is non-null and points to a `Py_buffer` owned by the caller;
        // see the safety section above for the lifetime of the stored pointers.
        unsafe {
            (*view).buf = data.bytes.as_ptr().cast_mut().cast();
            (*view).len = data.bytes.len().cast_signed();
            (*view).itemsize = data.element.size().cast_signed();
            (*view).readonly = 1;
            (*view).ndim = this.ndim;
            (*view).format = format;
            (*view).shape = shape;
            (*view).strides = strides;
            (*view).suboffsets = std::ptr::null_mut();
            (*view).internal = std::ptr::null_mut();
            (*view).obj = slf.clone().into_any().into_ptr();
        }
        Ok(())
    }

    /// Shape of the array: `(rows,)`, `(rows, columns)` or three axes.
    #[getter]
    fn shape(&self) -> Vec<isize> {
        self.axes().to_vec()
    }

    /// Struct-module format character of the elements.
    #[getter]
    fn format(&self) -> String {
        let view = self.source.view();
        view.element.format().to_string_lossy().into_owned()
    }

    fn __len__(&self) -> usize {
        self.shape[0] as usize
    }

    fn __repr__(&self) -> String {
        let name = match &self.source {
            Source::Tree(_, field) => format!("{field:?}"),
            Source::Table(owner, index) => owner.name(*index).to_owned(),
        };
        format!("<arbrume.Buffer {name} shape={:?}>", self.shape())
    }
}
