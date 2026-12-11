//! The grids and the mature trees of an ecosystem as read-only arrays: `EcosystemMaps`
//! and `EcosystemTrees`.
//!
//! Grids are row-major with the rows along `z` (the second terrain axis) and the columns
//! along `x`: cell `(row, column)` of the 2 m grid covers `x` from `2 * column` to
//! `2 * column + 2` meters from the terrain origin. Grids with one layer per species or
//! per resource put that axis first.

use std::sync::Arc;

use arbrume_ecosystem::data::MAX_SPECIES;
use arbrume_ecosystem::ecosystem_simulation::jitter;
use arbrume_ecosystem::include::encoding::decode_species;
use arbrume_ecosystem::stand::ground_position;
use arbrume_ecosystem::{Buffers, EcosystemData, StandOptions, TreeInfo};
use arbrume_forest::Terrain;
use pyo3::prelude::*;

use crate::arrays::{Arrays, Values, array, buffer};
use crate::buffer::Buffer;

/// Species code of a cell without a mature tree.
pub const NO_TREE: u8 = 255;

/// The extent of a grid side.
fn side(cells: i32) -> usize {
    usize::try_from(cells).unwrap_or(0)
}

/// The species, height, age and carbon of the mature tree of every 2 m cell.
fn tree_maps(buffers: &Buffers, ecosystem: &EcosystemData, table: &mut Arrays) {
    let shape = [side(buffers.dims.ny2), side(buffers.dims.nx2)];
    let plant = |i: usize| {
        let s = decode_species(buffers.species[i]);
        let age = buffers.age[i];
        let found = (s < MAX_SPECIES && age >= 0.0).then_some(s as usize);
        found.and_then(|s| ecosystem.plants.get(s).map(|p| (s, p, age)))
    };
    let cells = 0..buffers.species.len();
    let species = cells
        .clone()
        .map(|i| plant(i).map_or(NO_TREE, |(s, ..)| s as u8));
    table.push("species", Values::U8(species.collect()), &shape);
    let height = |i: usize| plant(i).map_or(0.0, |(_, p, a)| p.growth_function(f64::from(a)));
    let heights = cells.map(|i| height(i) as f32);
    table.push("height", Values::F32(heights.collect()), &shape);
    table.push("age", Values::F32(buffers.age.clone()), &shape);
    table.push("carbon", Values::F32(buffers.carbon_pool.clone()), &shape);
    table.push("light", Values::F32(buffers.lif.clone()), &shape);
}

/// The grids of `buffers`, copied.
pub fn maps(buffers: &Buffers, ecosystem: &EcosystemData) -> Arrays {
    let d = buffers.dims;
    let species = buffers.nb_species;
    let (ny2, nx2) = (side(d.ny2), side(d.nx2));
    let mut table = Arrays::default();
    tree_maps(buffers, ecosystem, &mut table);
    let canopy = buffers.canopy.as_flattened().to_vec();
    table.push(
        "canopy",
        Values::F32(canopy),
        &[side(d.ny10), side(d.nx10), 2],
    );
    let regeneration = Values::F32(buffers.regen_layers.clone());
    table.push("regeneration", regeneration, &[species, ny2, nx2]);
    let seeds = Values::F32(buffers.s_probs.clone());
    table.push(
        "seed_probability",
        seeds,
        &[species, side(d.ny20), side(d.nx20)],
    );
    let resources = Values::F32(buffers.resources.clone());
    table.push("resources", resources, &[buffers.resource_layers, ny2, nx2]);
    table
}

/// The mature trees of `list` at least `min_height` meters tall, standing on `terrain`.
pub fn trees(list: &[TreeInfo], terrain: &Terrain, min_height: f64) -> Arrays {
    let kept: Vec<&TreeInfo> = list.iter().filter(|t| t.h >= min_height).collect();
    let n = kept.len();
    let options = StandOptions::default();
    let column = |f: fn(&TreeInfo) -> f64| Values::F32(kept.iter().map(|t| f(t) as f32).collect());
    let mut table = Arrays::default();
    let species = kept.iter().map(|t| t.s as u16).collect();
    table.push("species", Values::U16(species), &[n]);
    let positions = kept.iter().flat_map(|t| {
        let [x, z] = ground_position(t, terrain, &options);
        [x, terrain.height(x, z), z]
    });
    table.push("positions", Values::F32(positions.collect()), &[n, 3]);
    let yaw = |t: &TreeInfo| jitter(t.cx, t.cy, 2) * std::f64::consts::PI;
    table.push("yaws", column(yaw), &[n]);
    table.push("heights", column(|t| t.h), &[n]);
    table.push("dbh", column(|t| t.dbh), &[n]);
    table.push("ages", column(|t| t.age), &[n]);
    table.push("carbon", column(|t| t.c), &[n]);
    let cells = kept.iter().flat_map(|t| [t.cx, t.cy]);
    table.push("cells", Values::I32(cells.collect()), &[n, 2]);
    table
}

/// The grids of an ecosystem at one year, copied from the simulation.
///
/// 2 m grids are `(rows, columns)`; `canopy` is `(rows10, columns10, 2)` over 10 m
/// cells; `regeneration` is `(species, rows, columns)`; `seed_probability` is
/// `(species, rows20, columns20)` over 20 m cells; `resources` is `(layers, rows,
/// columns)`.
#[pyclass(frozen, module = "arbrume._arbrume")]
#[derive(Debug, Clone)]
pub struct EcosystemMaps {
    table: Arc<Arrays>,
}

impl EcosystemMaps {
    /// Wraps a table built by [`maps`].
    pub fn new(table: Arrays) -> Self {
        Self {
            table: Arc::new(table),
        }
    }
}

#[pymethods]
impl EcosystemMaps {
    /// Species index of the mature tree of each 2 m cell, uint8, 255 for none.
    #[getter]
    fn species<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "species")
    }

    /// Height in meters of the mature tree of each 2 m cell, float32, 0 for none.
    #[getter]
    fn height<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "height")
    }

    /// Nominal age of the mature tree of each 2 m cell, float32 (the argument of the
    /// growth function); meaningless where `species` is 255.
    #[getter]
    fn age<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "age")
    }

    /// Carbon pool of the mature tree of each 2 m cell, float32: at most 1, under 0 for a
    /// stressed tree.
    #[getter]
    fn carbon<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "carbon")
    }

    /// Light interference field of each 2 m cell, float32: the share of light that
    /// reaches the ground under the crowns, 1 in the open.
    #[getter]
    fn light<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "light")
    }

    /// Tallest and mean mature tree height of each 10 m cell, `(rows10, columns10, 2)`
    /// float32, meters.
    #[getter]
    fn canopy<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "canopy")
    }

    /// Nominal age of the mean sapling of each species in each 2 m cell, `(species,
    /// rows, columns)` float32.
    #[getter]
    fn regeneration<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "regeneration")
    }

    /// Seed probability of each species in each 20 m cell, `(species, rows20,
    /// columns20)` float32.
    #[getter]
    fn seed_probability<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "seed_probability")
    }

    /// Abiotic maps of each 2 m cell, `(layers, rows, columns)` float32: sunlight of
    /// months 2 to 10 (hours per day), moisture, temperature, slope, and wind when the
    /// scene has one.
    #[getter]
    fn resources<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "resources")
    }

    /// The raw buffer of an array, by property name.
    fn buffer(&self, name: &str) -> PyResult<Buffer> {
        buffer(&self.table, name)
    }

    /// The names of the arrays.
    fn keys(&self) -> Vec<&'static str> {
        self.table.names()
    }

    fn __repr__(&self) -> String {
        format!("<arbrume.EcosystemMaps {:?}>", self.table.shape(0))
    }
}

/// The mature trees of an ecosystem at one year, one row per tree, copied from the
/// simulation.
#[pyclass(frozen, module = "arbrume._arbrume")]
#[derive(Debug, Clone)]
pub struct EcosystemTrees {
    table: Arc<Arrays>,
}

impl EcosystemTrees {
    /// Wraps a table built by [`trees`].
    pub fn new(table: Arrays) -> Self {
        Self {
            table: Arc::new(table),
        }
    }
}

#[pymethods]
impl EcosystemTrees {
    /// Species index of each tree, `(n,)` uint16, into `Ecosystem.species`.
    #[getter]
    fn species<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "species")
    }

    /// Base of each trunk on the terrain, `(n, 3)` float32, meters, Y up: the center of
    /// its cell moved by up to one meter, as in `trees.csv`.
    #[getter]
    fn positions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "positions")
    }

    /// Turn of each tree about the vertical axis, `(n,)` float32, radians, as in the
    /// instance tables.
    #[getter]
    fn yaws<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "yaws")
    }

    /// Height of each tree, `(n,)` float32, meters.
    #[getter]
    fn heights<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "heights")
    }

    /// Diameter at breast height of each tree, `(n,)` float32, meters.
    #[getter]
    fn dbh<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "dbh")
    }

    /// Nominal age of each tree, `(n,)` float32: the argument of the growth function.
    #[getter]
    fn ages<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "ages")
    }

    /// Carbon pool of each tree, `(n,)` float32: at most 1, under 0 under stress.
    #[getter]
    fn carbon<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "carbon")
    }

    /// Column and row of the 2 m cell of each tree, `(n, 2)` int32.
    #[getter]
    fn cells<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        array(py, &self.table, "cells")
    }

    /// The raw buffer of an array, by property name.
    fn buffer(&self, name: &str) -> PyResult<Buffer> {
        buffer(&self.table, name)
    }

    fn __len__(&self) -> usize {
        self.table.shape(0)[0]
    }

    fn __repr__(&self) -> String {
        format!("<arbrume.EcosystemTrees trees={}>", self.__len__())
    }
}
