//! `Ecosystem`: years of forest succession over a terrain (`arbrume-ecosystem`), the
//! pipeline of `arbrume ecosystem` driven from Python.
//!
//! An `Ecosystem` holds a species preset, a terrain with its abiotic maps and a running
//! simulation on the processor or the graphics card. `simulate(years)` advances it
//! without the GIL; calling it repeatedly with fewer years gives the same state as one
//! call, so a caller shows progress or stops between calls. `maps()` and `trees()` copy
//! the grids and the mature trees of the current year into tables that `NumPy` views
//! without copying again (see [`crate::arrays`]); `write` and `grow` write the files of
//! the command line.
//!
//! The simulation sits behind a mutex that is only taken with the GIL released, so a
//! Python thread waiting for it never holds the GIL that the running call needs back. The
//! mutex is taken before entering the thread pool and only the work runs in the pool: a
//! pool worker that waits in `install` may run another queued job, and a job that took
//! the mutex there would wait on the mutex its own worker already holds. `grow` copies
//! the trees and the grids under the mutex and grows them after releasing it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use arbrume_ecosystem::gpu::{GpuBackend, GpuOptions};
use arbrume_ecosystem::pipeline::{load_scene, set_model, write_outputs};
use arbrume_ecosystem::{
    Backend, Buffers, CpuBackend, EcosystemData, EcosystemError, EcosystemSimulation, Ground,
    StandOptions, TreeInfo, example,
};
use arbrume_forest::Terrain;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString};

use crate::arrays::{Arrays, Values, array};
use crate::ecosystem_arrays::{EcosystemMaps, EcosystemTrees, maps, trees};

/// `ValueError` for invalid inputs, `RuntimeError` for files and devices that failed.
pub fn ecosystem_error(error: EcosystemError) -> PyErr {
    match error {
        EcosystemError::Io { .. } | EcosystemError::NoGpu(_) | EcosystemError::Gpu(_) => {
            PyRuntimeError::new_err(error.to_string())
        }
        other => PyValueError::new_err(other.to_string()),
    }
}

/// A simulation on one of the two backends.
#[derive(Debug)]
pub enum Sim {
    /// On the processor.
    Cpu(Box<EcosystemSimulation<CpuBackend>>),
    /// On the graphics card.
    Gpu(Box<EcosystemSimulation<GpuBackend>>),
}

impl Sim {
    /// Simulates `years` years.
    fn simulate(&mut self, years: usize) -> Result<(), EcosystemError> {
        match self {
            Self::Cpu(sim) => sim.simulate_year(years),
            Self::Gpu(sim) => sim.simulate_year(years),
        }
    }

    /// The current year.
    fn year(&self) -> i32 {
        match self {
            Self::Cpu(sim) => sim.settings.year,
            Self::Gpu(sim) => sim.settings.year,
        }
    }

    /// The grids as they are now.
    pub fn state(&mut self) -> Result<&Buffers, EcosystemError> {
        match self {
            Self::Cpu(sim) => sim.backend.state(),
            Self::Gpu(sim) => sim.backend.state(),
        }
    }

    /// The mature trees.
    pub fn trees(&mut self, ecosystem: &EcosystemData) -> Result<Vec<TreeInfo>, EcosystemError> {
        match self {
            Self::Cpu(sim) => sim.get_tree_instances(ecosystem),
            Self::Gpu(sim) => sim.get_tree_instances(ecosystem),
        }
    }
}

/// The simulation of `buffers` where `backend` says (`"auto"`, `"gpu"` or `"cpu"`), and
/// the name of the device.
fn start(
    backend: &str,
    buffers: Buffers,
    pool: Option<&rayon::ThreadPool>,
) -> Result<(Sim, String), EcosystemError> {
    let on_cpu = |buffers: Buffers| {
        let threads = pool.map_or_else(
            rayon::current_num_threads,
            rayon::ThreadPool::current_num_threads,
        );
        let device = format!("processor, {threads} threads");
        (
            Sim::Cpu(Box::new(EcosystemSimulation::new(CpuBackend::new(buffers)))),
            device,
        )
    };
    if backend == "cpu" {
        return Ok(on_cpu(buffers));
    }
    match GpuBackend::new(buffers.clone(), &GpuOptions::default()) {
        Ok(gpu) => {
            let device = gpu.adapter();
            Ok((Sim::Gpu(Box::new(EcosystemSimulation::new(gpu))), device))
        }
        Err(EcosystemError::NoGpu(_)) if backend == "auto" => Ok(on_cpu(buffers)),
        Err(error) => Err(error),
    }
}

/// The species preset of `species` and the directory its model files are relative to.
fn read_species(species: &Bound<'_, PyAny>) -> PyResult<(EcosystemData, PathBuf)> {
    let here = PathBuf::from(".");
    if let Ok(text) = species.cast::<PyString>() {
        let text = text.to_str()?;
        if text == "example" {
            return Ok((example::ecosystem(), here));
        }
        if text.trim_start().starts_with('{') {
            let data = EcosystemData::from_json(text).map_err(ecosystem_error)?;
            return Ok((data, here));
        }
    }
    let path: PathBuf = species.extract().map_err(|_| {
        PyTypeError::new_err("species must be \"example\", JSON text or the path of a preset")
    })?;
    let data = EcosystemData::from_path(&path).map_err(ecosystem_error)?;
    let base = path.parent().map_or(here, Path::to_path_buf);
    Ok((data, base))
}

/// The ground of `terrain`: a side of hills, a heightmap dict or an environment folder.
fn read_ground(terrain: &Bound<'_, PyAny>) -> PyResult<Ground> {
    if let Ok(dict) = terrain.cast::<PyDict>() {
        let item = |key: &str| {
            dict.get_item(key)?
                .ok_or_else(|| PyValueError::new_err(format!("terrain dict has no `{key}`")))
        };
        let pair = |key: &str| -> PyResult<[f32; 2]> {
            let values: Vec<f32> = item(key)?.extract()?;
            values
                .try_into()
                .map_err(|_| PyValueError::new_err(format!("terrain `{key}` is not 2 numbers")))
        };
        return Ok(Ground::Heightmap {
            path: item("heightmap")?.extract()?,
            size: pair("size")?,
            heights: pair("heights")?,
        });
    }
    if !terrain.is_instance_of::<PyString>()
        && let Ok(side) = terrain.extract::<f32>()
    {
        return Ok(Ground::Hills(side));
    }
    terrain.extract::<PathBuf>().map(Ground::Env).map_err(|_| {
        PyTypeError::new_err("terrain must be a number, a heightmap dict or an environment folder")
    })
}

/// A pool of `threads` threads, or `None` for the global pool.
fn pool(threads: Option<i64>) -> PyResult<Option<rayon::ThreadPool>> {
    let Some(count) = threads else {
        return Ok(None);
    };
    let count = usize::try_from(count)
        .ok()
        .filter(|count| *count > 0)
        .ok_or_else(|| PyValueError::new_err(format!("threads {count} is not >= 1")))?;
    rayon::ThreadPoolBuilder::new()
        .num_threads(count)
        .build()
        .map(Some)
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

/// Forest succession over a terrain: a species preset, a terrain with its abiotic maps
/// and a simulation on the processor or the graphics card.
#[pyclass(frozen, module = "arbrume._arbrume")]
#[derive(Debug)]
pub struct Ecosystem {
    pub(crate) preset: EcosystemData,
    pub(crate) terrain: Terrain,
    pub(crate) base: PathBuf,
    device: String,
    pub(crate) pool: Option<rayon::ThreadPool>,
    pub(crate) sim: Mutex<Sim>,
    heights: Arc<Arrays>,
}

impl Ecosystem {
    /// Runs `work` on the simulation, without the GIL and on the pool of the ecosystem.
    pub(crate) fn with_sim<T: Send>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(&mut Sim) -> T + Send,
    ) -> T {
        py.detach(|| {
            let mut guard = self.sim.lock().unwrap_or_else(PoisonError::into_inner);
            let sim: &mut Sim = &mut guard;
            match &self.pool {
                Some(pool) => pool.install(|| work(sim)),
                None => work(sim),
            }
        })
    }

    /// Runs `work` without the GIL on the pool of the ecosystem, without the simulation.
    pub(crate) fn in_pool<T: Send>(&self, py: Python<'_>, work: impl FnOnce() -> T + Send) -> T {
        py.detach(|| match &self.pool {
            Some(pool) => pool.install(work),
            None => work(),
        })
    }

    /// The mature trees of the current year.
    fn tree_list(&self, py: Python<'_>) -> PyResult<Vec<TreeInfo>> {
        self.with_sim(py, |sim| sim.trees(&self.preset))
            .map_err(ecosystem_error)
    }
}

/// Loads everything an [`Ecosystem`] needs, without the GIL.
fn build(
    mut ecosystem: EcosystemData,
    ground: &Ground,
    latitude: f64,
    lips: Option<PathBuf>,
    backend: &str,
    pool: Option<&rayon::ThreadPool>,
) -> Result<(EcosystemData, Terrain, Sim, String), EcosystemError> {
    if let Some(dir) = lips {
        ecosystem.load_lips(&dir)?;
    }
    ecosystem.generate_lips();
    let (terrain, resources) = load_scene(ground, latitude)?;
    let buffers = Buffers::new(&resources, &ecosystem)?;
    let (sim, device) = start(backend, buffers, pool)?;
    Ok((ecosystem, terrain, sim, device))
}

#[pymethods]
impl Ecosystem {
    /// Loads a species preset and a terrain and starts a simulation at year 0.
    ///
    /// `species` is `"example"` (three species of our own), the JSON text of a preset or
    /// the path of a preset file. `terrain` is a number (the side in meters of a square
    /// of procedural hills), a dict `{"heightmap": path, "size": [x, z], "heights":
    /// [low, high]}` (a grayscale PNG, its size in meters and the altitudes of black and
    /// white) or the path of an environment folder in the upstream format. `latitude`
    /// sets the sunlight of hills and heightmaps. `lips` is a folder of light patterns,
    /// generated from the crowns when absent; `models` maps a species key to the Arbrume
    /// species (preset or file) of its trees. `backend` is `"auto"` (the graphics card
    /// when there is one, else the processor), `"gpu"` or `"cpu"`; `threads` sets the
    /// worker threads of the processor work. Raises `ValueError` for an invalid preset,
    /// terrain or option, `RuntimeError` when a file cannot be read or the graphics card
    /// fails.
    #[new]
    #[pyo3(signature = (species, terrain, *, latitude=45.0, lips=None, models=None, backend="auto", threads=None))]
    fn new(
        species: &Bound<'_, PyAny>,
        terrain: &Bound<'_, PyAny>,
        latitude: f64,
        lips: Option<PathBuf>,
        models: Option<HashMap<String, String>>,
        backend: &str,
        threads: Option<i64>,
    ) -> PyResult<Self> {
        if !matches!(backend, "auto" | "gpu" | "cpu") {
            return Err(PyValueError::new_err(format!(
                "backend `{backend}` is not \"auto\", \"gpu\" or \"cpu\""
            )));
        }
        let (mut ecosystem, base) = read_species(species)?;
        let mut models: Vec<_> = models.unwrap_or_default().into_iter().collect();
        models.sort();
        for (key, model) in &models {
            set_model(&mut ecosystem, key, model).map_err(ecosystem_error)?;
        }
        let ground = read_ground(terrain)?;
        let pool = pool(threads)?;
        let (ecosystem, terrain, sim, device) = species
            .py()
            .detach(|| build(ecosystem, &ground, latitude, lips, backend, pool.as_ref()))
            .map_err(ecosystem_error)?;
        let mut heights = Arrays::default();
        let [columns, rows] = terrain.samples();
        let values = Values::F32(terrain.heights().to_vec());
        heights.push("heights", values, &[rows, columns]);
        Ok(Self {
            preset: ecosystem,
            terrain,
            base,
            device,
            pool,
            sim: Mutex::new(sim),
            heights: Arc::new(heights),
        })
    }

    /// Simulates `years` more years, without the GIL.
    fn simulate(&self, py: Python<'_>, years: usize) -> PyResult<()> {
        self.with_sim(py, |sim| sim.simulate(years))
            .map_err(ecosystem_error)
    }

    /// Years simulated so far.
    #[getter]
    fn year(&self, py: Python<'_>) -> i32 {
        self.with_sim(py, |sim| sim.year())
    }

    /// The device of the simulation: the graphics adapter, or the processor and its
    /// threads.
    #[getter]
    fn device(&self) -> &str {
        &self.device
    }

    /// The species of the preset, in order: dicts of `species` (key), `name`, `color`,
    /// `model` (the Arbrume species of its trees) and `model_height` (meters).
    #[getter]
    fn species<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let list = PyList::empty(py);
        for plant in &self.preset.plants {
            let dict = PyDict::new(py);
            dict.set_item("species", &plant.species)?;
            dict.set_item("name", &plant.name)?;
            dict.set_item("color", &plant.color)?;
            dict.set_item("model", &plant.model)?;
            let height = if plant.h_model > 0.0 {
                plant.h_model
            } else {
                plant.hmax
            };
            dict.set_item("model_height", height)?;
            list.append(dict)?;
        }
        Ok(list)
    }

    /// The terrain: `origin` and `size` (meters, `x` then `z`), `samples` (columns,
    /// rows) and `heights`, a read-only `(rows, columns)` float32 array.
    #[getter]
    fn terrain<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new(py);
        dict.set_item("origin", self.terrain.origin())?;
        dict.set_item("size", self.terrain.size())?;
        dict.set_item("samples", self.terrain.samples())?;
        dict.set_item("heights", array(py, &self.heights, "heights")?)?;
        Ok(dict)
    }

    /// The grids of the current year (see `EcosystemMaps`).
    fn maps(&self, py: Python<'_>) -> PyResult<EcosystemMaps> {
        let table = self
            .with_sim(py, |sim| sim.state().map(|state| maps(state, &self.preset)))
            .map_err(ecosystem_error)?;
        Ok(EcosystemMaps::new(table))
    }

    /// The mature trees of the current year at least `min_height` meters tall (see
    /// `EcosystemTrees`).
    #[pyo3(signature = (*, min_height=0.0))]
    fn trees(&self, py: Python<'_>, min_height: f64) -> PyResult<EcosystemTrees> {
        let list = self.tree_list(py)?;
        let table = py.detach(|| trees(&list, &self.terrain, min_height));
        Ok(EcosystemTrees::new(table))
    }

    /// Writes the files of `arbrume ecosystem` without `--grow` into `out`: `trees.csv`,
    /// `instances.bin`, `instances.csv`, `ecosystem.json`, `terrain.json` and
    /// `terrain.f32`. Trees under `min_height` meters are left out; the instances are
    /// spread over `variants` variants per species.
    #[pyo3(signature = (out, *, min_height=0.0, variants=1))]
    fn write(&self, py: Python<'_>, out: PathBuf, min_height: f64, variants: u16) -> PyResult<()> {
        let (list, year) = self
            .with_sim(py, |sim| {
                sim.trees(&self.preset).map(|list| (list, sim.year()))
            })
            .map_err(ecosystem_error)?;
        let years = usize::try_from(year).unwrap_or(0);
        let options = StandOptions {
            min_height,
            variants: variants.max(1),
            jitter: true,
        };
        let shown = out.display().to_string();
        py.detach(move || write_outputs(&out, years, &self.preset, &self.terrain, &list, &options))
            .map_err(|e| PyRuntimeError::new_err(format!("{shown}: {e}")))
    }

    /// Groups the mature trees, grows the variants of each group among their neighbours
    /// and returns them as an `arbrume.Forest`; with `out`, also writes the forest files
    /// of `arbrume ecosystem --grow` there. The keyword options and defaults are those of
    /// `--grow`: `min_height` (0), `variants` (1), `age_bands` (4), `vigor_bands` (2),
    /// `stand_radius` (6.0), `quality` (1.0), `lods` (3), `impostor` (`True`), `saplings`
    /// (`False`), `sapling_bands` (3) and `sapling_light_bands` (2); an unknown keyword
    /// raises `TypeError`.
    #[pyo3(signature = (out=None, **options))]
    fn grow<'py>(
        &self,
        py: Python<'py>,
        out: Option<PathBuf>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let raw = crate::ecosystem_grow::grow(self, py, out, options)?;
        py.import("arbrume.forest")?
            .getattr("_forest_of")?
            .call1((raw,))
    }

    fn __repr__(&self, py: Python<'_>) -> String {
        let size = self.terrain.size();
        format!(
            "<arbrume.Ecosystem species={} terrain={}x{} m year={} device={:?}>",
            self.preset.plants.len(),
            size[0],
            size[1],
            self.year(py),
            self.device
        )
    }
}
