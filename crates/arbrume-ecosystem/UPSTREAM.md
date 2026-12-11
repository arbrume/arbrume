# Upstream: GPUEcosys

This crate is a port of the authors' implementation of

> Célian Louis-Itty, Adrien Peytavie, James Gain, Eric Guérin, Oscar Argudo and Eric Galin.
> *Interactive Control of Large-Scale Ecosystem Simulation.* ACM Transactions on Graphics
> 45(6), 2026. <https://doi.org/10.1145/3842499>

| | |
|---|---|
| Upstream repository | GPUEcosys, application `AppGPUEcoSim` |
| Ported commit | `0c4b8f35b3408ee7e486a45508f5477fe769ac31` (2026-10-19) |
| Upstream licence | MIT, Copyright (c) 2026 Arches Research Group (`shaders/LICENSE`, `THIRD_PARTY.md`) |

The port is organised so that an upstream change can be carried over file by file: every
upstream shader is kept as a file, every pass has one module per backend under the
upstream name, and the uniforms, images and buffers keep their upstream names.

## How to port an upstream change

1. Diff the upstream repository between the commit above and the new one.
2. For each changed file, find its row below.
   - A shader under `Shaders/`: copy the new file over `shaders/<same path>`, keeping the
     first line (the licence line this crate adds). The graphics backend picks it up as it
     is. Then apply the same change to the processor module of the row, line for line.
   - `ecosystem-simulation-gpu.cpp`: each upstream method is one method of `GpuBackend`
     with the same `SetUniform` names; new images or buffers go in `texture_table` and
     `Buffers`, under the name the shaders use.
   - `ecosystem-simulation.cpp`, `ecosystem-data.cpp`: see the function table.
3. Run `cargo test -p arbrume-ecosystem`: `tests/gpu.rs` compares every pass of the two
   backends texel by texel, so a processor module that was not updated fails there. If a
   patch of `gpu/shader.rs` no longer finds its line, the shader test says which.
4. Update the commit in this file.

## Shaders

The files under `shaders/` are byte-for-byte the upstream files (line endings normalised),
after one added first line naming the licence and the upstream path.

| Upstream `AppGPUEcoSim/Shaders/` | Kept as | Processor port | Graphics pass |
|---|---|---|---|
| `compute_canopy.glsl` | `shaders/compute_canopy.glsl` | `src/cpu/compute_canopy.rs` | `GpuBackend::compute_canopy_height` |
| `compute_stamp.glsl` | `shaders/compute_stamp.glsl` | `src/cpu/compute_stamp.rs` | `GpuBackend::compute_stamp` |
| `compute_lif.glsl` | `shaders/compute_lif.glsl` | `src/cpu/compute_lif.rs` | `GpuBackend::compute_lif` |
| `compute_regenLayers.glsl` | `shaders/compute_regenLayers.glsl` | `src/cpu/compute_regen_layers.rs` | `GpuBackend::step_regen_layers` |
| `compute_individuals.glsl` | `shaders/compute_individuals.glsl` | `src/cpu/compute_individuals.rs` (`compute_individuals`, `compute_individuals_season`) | `GpuBackend::step_individuals` |
| `compute_seeding.glsl` | `shaders/compute_seeding.glsl` | `src/cpu/compute_seeding.rs` | `GpuBackend::seeding` |
| `compute_seedsource.glsl` | `shaders/compute_seedsource.glsl` | `src/cpu/compute_seedsource.rs` | `GpuBackend::compute_seed_source` |
| `compute_sprob.glsl` | `shaders/compute_sprob.glsl` | `src/cpu/compute_sprob.rs` | `GpuBackend::compute_seed_prob` |
| `compute_fire.glsl` | `shaders/compute_fire.glsl` | `src/cpu/compute_fire.rs` | `GpuBackend::step_fire` |
| `include/common.glsl` | `shaders/include/common.glsl` | `src/include/common.rs` | included |
| `include/data.glsl` | `shaders/include/data.glsl` | `src/data.rs` (`SpeciesParams`) | included |
| `include/encoding.glsl` | `shaders/include/encoding.glsl` | `src/include/encoding.rs` | included |
| `include/lip.glsl` | `shaders/include/lip.glsl` | `src/include/lip.rs` | included |
| `include/random.glsl` | `shaders/include/random.glsl` | `src/include/random.rs` | included |
| `include/species.glsl` | `shaders/include/species.glsl` | `src/include/species.rs` | included |
| `include/vigor.glsl` | `shaders/include/vigor.glsl` | `src/include/vigor.rs` | included |
| `compute_visu.glsl`, `compute_debug.glsl`, `compute_mask.glsl` | not ported (display and painting tools of the application) | | |
| `heightfield_*.glsl`, `pbr_terrain.glsl`, `mesh.glsl`, `skybox.glsl`, `simple.glsl`, `boundingBox.glsl` | not ported (rendering) | | |

### What the graphics backend changes in a shader at load time

`src/gpu/shader.rs` (`assemble`, `PassShader::new`) applies these mechanical edits; the
files themselves are never edited.

| # | Edit | Why |
|---|---|---|
| 1 | `#include <include/x.glsl>` replaced by the file | upstream `GLShader::InitializeWithIncludes` did the same |
| 2 | `#version 430 core` becomes `#version 450`, with `#define COMPUTE_SHADER` and `#define nbSpecies N` | naga reads GLSL 4.40 to 4.60; the defines are the ones upstream injects |
| 3 | loose `uniform int/float name;` gathered into one block `Uniforms` (set 2, binding 0) | Vulkan has no loose uniforms; the host fills the block by name, like `SetUniform` |
| 4 | images get `set = 0`, storage buffers `set = 1` | OpenGL numbers image units and buffer bindings separately |
| 5 | lines patched: `return 0;` in `getLIP`, `return 1;` in `layerResponse` and `windResponse` become `0.0` and `1.0` | naga does not convert an integer literal in a `return` (`PATCHES`) |
| 6 | in `compute_fire.glsl`, `encodeBurnFlag(uv, BURNED);` and `encodeSpecies(uv, 63);` become one `imageStore` of `BURNED << 6 \| 63` | FXC, the Direct3D 12 compiler wgpu falls back to, loses the first of the two stores to the same texel; the stored value is the same (`PATCHES`) |
| 7 | on Direct3D 12 only, the `readonly` and `writeonly` qualifiers of images are dropped | wgpu 31 puts a barrier between two passes on Direct3D 12 only after a read-write use, so `compute_sprob.glsl` read the `seedCount` of the previous year (`ImageAccess`) |
| 8 | after parsing, every `barrier()` is narrowed to work group memory | naga lowers it to a barrier that needs the subgroup capability |

Work group sizes (8 x 8) and dispatch shapes (ceiling of the grid over 8) are upstream's.

## Buffers

`src/buffers.rs` holds every upstream texture and storage buffer in its layout; the
graphics backend uploads and downloads them texel for texel.

| Upstream (`EcosystemSimulationGPU`) | Format | `Buffers` field | Name in the shaders |
|---|---|---|---|
| `gpu_sParams` | `SpeciesParams[]`, 96 bytes each | `s_params` | `sParams` |
| `gpu_tempBounds` | `float[18]` | `temp_bounds` | `tempBounds` |
| `gpu_lipRadius` | `int[]` | `lip_radius` | `lipRadius` |
| `gpu_resources` | `R16F` array, 2 m | `resources` | `ressources` |
| `gpu_boost` | `R16F` array, 10 m | `boost` | `boost` |
| `gpu_mask` | `R16F`, 2 m | `mask` | `mask` |
| `gpu_regenLayers` | `R32F` array, 2 m | `regen_layers` | `regenLayers` |
| `gpu_species` | `R8UI`, 2 m | `species` | `species` |
| `gpu_age` | `R32F`, 2 m | `age` | `age` |
| `gpu_carbonPool` | `R32F`, 2 m | `carbon_pool` | `carbonPool` |
| `gpu_sProbs` | `R32F` array, 20 m | `s_probs` | `sProbs` |
| `gpu_seedCount` | `R32F` array, 20 m | `seed_count` | `seedCount` |
| `gpu_seedHeight` | `R32F` array, 20 m | `seed_height` | `seedHeight` |
| `gpu_canopy` | `RG32F`, 10 m | `canopy` | `canopy` |
| `gpu_lif` | `R32F`, 2 m | `lif` | `lif` |
| `gpu_stamp` | `RG32F`, 2 m | `stamp` | `stamp` |
| `gpu_lips` | `R32F` array, 41 wide | `lips` | `lips` |
| `gpu_colors`, `gpu_terrainShaded`, `gpu_albedo`, `gpu_debug` | display only | not ported | |

## Functions

| Upstream | Here |
|---|---|
| `EcosystemSimulation::EcosystemSimulation` (grid sizes) | `Dimensions::new` |
| `EcosystemSimulation::Load` (pattern radii) | `LipRadii::new` in `buffers.rs` |
| `EcosystemSimulation::Load` (slope) | `ResourceData::slope` |
| `EcosystemSimulationGPU::Init`, `LoadParams`, `LoadResources` | `Buffers::new`, `Buffers::load_resources`, `GpuBackend::new` |
| `EcosystemSimulationGPU::CompileShaders` | `GpuBackend::new`, `GpuShader::new` |
| `EcosystemSimulationGPU::LoadEcosystem` | `Buffers::set_tree`, `Buffers::set_boost`, `Backend::load_state` |
| `EcosystemSimulation::SimulateYear` | `EcosystemSimulation::simulate_year` |
| `EcosystemSimulation::SimulateFire`, `StartFire` | `simulate_fire`, `start_fire` |
| `SetTempChange`, `SetMoistChange`, `SetWind`, `SetLimit`, `enableDeath`, `enableWind` | `set_temp_change`, `set_moist_change`, fields of `Settings` |
| `ComputeCanopyHeight`, `ComputeLIF`, `StepRegenLayers`, `StepIndividuals`, `Seeding`, `ComputeSeedProb`, `StepFire`, `SyncEndOfYear` | the methods of the `Backend` trait, same names in snake case |
| `DispatchCompute` | `GpuShader::dispatch` |
| `GLShader::SetUniform` | `GpuShader::set_uniforms` |
| `GPUBarrier` | not needed: wgpu orders the passes of an encoder |
| `GPUSync` | `Backend::sync` |
| `GPUTimer` (`gpu-timer.h`) | `gpu/gpu_timer.rs`, timestamp queries per compute pass |
| `GLTexture2D`, `GLTexture2DArray` (`gpu-texture.*`) | `gpu/gpu_texture.rs` |
| `ComputeTreeInstances`, `GetNbTrees` | `compute_tree_instances`, `get_nb_trees` |
| `EcosystemSimulation::Hash` and the jitter of `DrawSymbolicDisk` | `jitter` |
| `SpeciesParam`, `Allometry` scalars, `PlantData::LoadSpeciesParam`/`SaveSpeciesParam` | `PlantData` (serde, upstream keys) |
| `SpeciesParam::GrowthFunction`, `Allometry::InvGrowthFn`, `GetAllomAge`, `GetDBH`, `GetCanopyRadius`, `GetNumTreesPer4m2` | methods of `PlantData` |
| `EcosystemData::LoadSpeciesParam`, `LoadLIPs` | `EcosystemData::from_path`, `load_lips` |
| `SpeciesParamGPU::SpeciesParamGPU` | `impl From<&PlantData> for SpeciesParams` |
| `QteWindow::LoadEnv`, `ComputeTemperature` | `ResourceData::load_env`, `TemperatureMap::from_heights` |
| `ScalarField2` (image constructor, `Resized`, `Normalize`), `HeightField::AverageSlope` | `resource_map::ScalarField2` |

## Deviations

- **Fire on the processor** reads the burn states from before the step, so fire advances
  one cell per step whatever the order of execution. The upstream shader, and the
  graphics backend that runs it, lets a cell ignited early in a dispatch burn out in the
  same dispatch. `GetDensity` is not evaluated on the processor: its two factors are
  commented out of the upstream burn probability.
- **Seeding** on the processor skips a cell when its first draw is not under the largest
  seed probability of the cell, which bounds `maxV` since a vigor is at most 1: the same
  outcome without evaluating the vigors.
- **Synchronisation**: upstream waits for the device after every year. The graphics
  backend lets up to `GpuOptions::years_in_flight` years (default 4) run while it records
  the next one, and `Backend::sync` waits for all of them; 0 gives the upstream behaviour.
- **Runtime checks**: the shaders are compiled without the bounds and loop checks of
  wgpu, as OpenGL runs them (`GpuOptions::runtime_checks` turns them on).
- **Default wind of the fire** is direction `(1, 0)` at speed 0; upstream leaves both
  uninitialised until `SetWind` is called.
- **Before the first year** the regeneration layers and seed counts are zero and the seed
  probability is 0.1 (`Init`); upstream then uploads the fields of the editor.
- **Allometry tables** (`allometryFile` of a preset) are not read: only the slopes stored
  in the preset are used, as in the upstream simulation and statistics.

## Not ported

The Qt application and its editors, the rendering shaders, the statistics charts, the
sapling count estimate (`GetSaplings`, `GetSaplingsCount`), and the generators of abiotic
maps (`SunlightSimulator`, `Moisture::ProxySMI`): `src/environment.rs` has simpler
generators of our own for a terrain without maps. No upstream terrain, map, pattern or
allometry file is in this repository; `ResourceData::load_env` and
`EcosystemData::load_lips` read them from a user's copy.

The instantiation of the paper (section 7) is not in the upstream code: its application
draws each tree as a disc (`DrawSymbolicDisk`). `src/variants.rs` is Arbrume's own take on
section 7.1, the mature trees, and `src/saplings.rs` of section 7.2, the young plants.

## How the processor modules differ from their shader

Each processor module computes what its shader computes, with the same names, but four of
them are organised for a processor rather than transcribed. `tests/gpu.rs` holds them to
the shaders texel by texel.

| Module | Difference | Effect on the values |
|---|---|---|
| `compute_lif.rs` | scatters each tree's pattern row by row into the cells it reaches, from per-row lists of the shading trees, instead of gathering 41 x 41 cells per cell | the factors of a cell are multiplied by rows then columns: last-digit rounding |
| `compute_individuals.rs` | `compute_individuals_season` runs the nine months of a cell in a row (the dispatches commute: a tree reads only its own cell and grids the pass does not write); the crown light is reused while the tree has not grown, and summed along rows; the trees of a row run eight at a time so that their responses of a month fill one vector | none, but the rounding of the crown sum |
| `compute_regen_layers.rs`, `compute_seeding.rs` | the terms of `ComputeVigor` that do not depend on the month or the species are computed once (`CellClimate`, `shadow`, `vigor_of` in `include/vigor.rs`), and the responses evaluated eight at a time | none |
| `compute_sprob.rs` | sums the kernel along the rows of the count grid, per species | last-digit rounding |
| `include/vigor.rs`, `response.rs` | `pow(x, 4.5)` is `x^4 * sqrt(x)`; `exp` is the Cephes `expf` polynomial, eight lanes at a time | last-digit rounding |
