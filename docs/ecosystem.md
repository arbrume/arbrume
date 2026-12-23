# Ecosystems

`arbrume-ecosystem` simulates decades to centuries of forest succession over a landscape:
which species settles where, how tall its trees grow, where the canopy closes and where
it stays open. Its result is a list of trees (species, position, height, diameter, age)
that the [forest](forest.md) tools can instance.

It is a port of GPUEcosys, the implementation of Louis-Itty, Peytavie, Gain, Guérin,
Argudo and Galin, *Interactive Control of Large-Scale Ecosystem Simulation* (ACM
Transactions on Graphics, 2026), released under the MIT licence (`THIRD_PARTY.md`). The
port has two backends that run the same passes on the same grids: the upstream GLSL
compute shaders on the graphics card through wgpu, and a Rust translation on the
processor with rayon. `crates/arbrume-ecosystem/UPSTREAM.md` maps every upstream file and
function to this crate and says how to carry an upstream change over.

```sh
arbrume ecosystem --species crates/arbrume-ecosystem/data/example_species.json \
    --hills 1000 --years 200 --out out/ecosystem
```

```rust
use arbrume_ecosystem::{CpuBackend, EcosystemSimulation, example};

let terrain = example::terrain([200.0, 200.0])?;
let mut sim = EcosystemSimulation::new(CpuBackend::new(example::buffers(&terrain)?));
sim.simulate_year(50)?;
let trees = sim.get_tree_instances(&example::ecosystem())?;
# Ok::<(), arbrume_ecosystem::EcosystemError>(())
```

| Piece | Entry point |
|---|---|
| species preset (upstream JSON) | `EcosystemData::from_path`, `PlantData` |
| light interference patterns | `EcosystemData::load_lips`, `generate_lips` |
| terrain and abiotic maps | `ResourceData::load_env` (upstream folder), `ResourceData::from_terrain` |
| the grids | `Buffers::new` |
| processor backend | `CpuBackend::new(buffers)` |
| graphics backend | `gpu::GpuBackend::new(buffers, &GpuOptions::default())` |
| years, fire, climate change | `EcosystemSimulation::simulate_year`, `simulate_fire`, `set_temp_change` |
| trees | `get_tree_instances`, `stand::instances`, `stand::write_trees_csv` |

## The model

The ground is a grid of 2 m cells. A cell holds at most one **mature tree** (a species, a
nominal age, a carbon pool) and, for each species, the **saplings** of the cell as one
mean plant (the regeneration layer). The height of a plant follows the growth function of
its species from its nominal age; a sapling that outgrows 4 m becomes the mature tree of
its cell if the cell is free.

A year is eight passes, in this order:

| Pass | Grid | What it does |
|---|---|---|
| Canopy | 10 m | tallest and mean mature tree of each block |
| Stamp | 2 m | per tree, its shade scale and height bucket |
| LIF | 2 m | light interference field: the product, over the trees within 40 m, of the light each lets through, read from the pattern of its species and height |
| RegenLayers | 2 m | saplings grow by their mean vigor over the growth season, are browsed, die, or become a mature tree |
| Individuals | 2 m, nine months | each tree averages the light over its crown without its own shade, gains carbon by its vigor, grows when the pool is full, and may die of age or stress at the end of the season |
| Seeding | 2 m | a seed may start the saplings of one species, drawn by vigor and seed probability |
| SeedSource | 20 m | mature trees per species |
| SeedProb | 20 m | seed probability: the trees within 240 m weighted by the dispersal kernel of the species |

The **vigor** of a species in a cell and a month is the smallest of its responses to
sunlight (under the shade), temperature, moisture, slope and wind, plus a painted boost.
Random draws are hashes of the cell, the year and a draw index: there is no seed and no
state, so a run is reproducible and the two backends draw the same numbers.

A **fire** is a separate pass: a burning cell burns out, loses its tree and saplings, and
ignites each flammable neighbour with a probability that grows with the canopy height,
the upward slope and the wind.

## Inputs

### Species

A preset is the JSON file of the upstream application, `{"ObjectsCollection": [...]}`
with one object per species; every upstream key is read under its name.
`crates/arbrume-ecosystem/data/example_species.json` holds three species of our own (a
pioneer broadleaf, a shade-tolerant conifer, a shrub).

| Key | Meaning |
|---|---|
| `species`, `name`, `color` | key (the folder of its light patterns), display name, display colour |
| `hmax`, `q`, `a_max` | largest height in meters, growth function parameter, largest age |
| `c_s`, `r_s` | optimum and range of the sunlight, in hours of sun per day |
| `c_m`, `r_m` | optimum and range of the moisture index, in `[0, 1]` |
| `c_t`, `r_t` | optimum and range of the temperature, in degrees Celsius |
| `c_sl`, `r_sl` | optimum and range of the slope, in radians |
| `a` | floor of a response: a vigor can go down to `-a` |
| `k1`, `k2`, `k3` | seed dispersal: short and long distance in meters, share of the long one |
| `pa_max` | share of the trees that reach `a_max` |
| `p_b` | probability that the saplings of a cell are browsed in a year |
| `ct` | crown transparency |
| `longGrowthSeason` | nine months of growth instead of six |
| `enabled` | takes part in the simulation |
| `radSlope`, `dbhSlope`, `qVal`, `sdi` | allometry: crown radius per meter of height, diameter per year, growth parameter of the allometric age, stand density index |
| `model`, `hModel` | the Arbrume species to instance for a tree, and the height of that model at scale 1 (`hmax` when 0) |

**Light interference patterns** are square images of the share of light a tree removes
around itself, one per 5 m of height, at most 41 cells wide. `--lips DIR` reads them from
`DIR/<species>/lip_<height>_*.png` like upstream; without them a disc as wide as the crown
is generated from `radSlope` and `ct`.

### Terrain and abiotic maps

`--env DIR` reads an upstream environment folder: `info.txt`, `heightField.png`,
`mask.png`, `sunlight_0.png` to `sunlight_11.png`, `moisture.png` and an optional
`wind.png`, all but the height field on the grid of 2 m cells.

`--heightmap` (or `ResourceData::from_terrain`) needs only the terrain and computes the
maps with simple models of our own, not ports of the upstream generators:

- sunlight: for the middle of each month, the hours the sun is above the horizon and in
  front of the slope, from the latitude and the solar declination, without the shadows
  hills cast on one another;
- moisture: the topographic wetness index `ln(a / tan(slope))`, the upslope area routed
  to the steepest lower neighbour, rescaled to `[0, 1]`;
- temperature: the upstream lapse-rate model from monthly temperatures at a reference
  altitude (`Climate`).

East is to the right of the heightmap and north to its top.

## Outputs

`arbrume ecosystem` writes to `--out`:

| File | Content |
|---|---|
| `trees.csv` | one line per mature tree: `species,name,x,y,z,height,dbh,age,carbon`; meters, `y` up on the terrain; `age` is the nominal age of the growth function, `carbon` the carbon pool (1 is healthy, under 0 is stress) |
| `instances.bin`, `instances.csv` | the same trees as [instance tables](forest.md) of the forest tools: position, yaw, scale `height / hModel`, species index, variant |
| `ecosystem.json` | years, terrain size, and per species its `model`, model height and tree count |
| `terrain.json`, `terrain.f32` | the terrain heightmap: origin, size in meters, sample columns and rows, and the heights as little-endian 32-bit floats, row by row |

A tree stands at the center of its cell, moved by up to one meter and turned by a fixed
hash of the cell, so that the grid does not show.

## Viewing the output

`tools/ecosystem_viewer` shows a `--grow` output in a browser with three.js: the
terrain with a 10 m grid, every tree and young plant as an instance of its variant at
the level of detail its screen height calls for, a red 1.8 m figure and a 10 m pole banded
every meter, and a scale bar. It streams the forest tiles (`forest_tiles.json`): every
250 ms it loads, nearest first and six at a time, the tiles whose box is within `radius`
meters of the camera (500 by default), with a ground mesh at 2 m for each, and drops the
tiles farther than 1.2 times the radius; a coarse mesh of the whole terrain lies behind.
The variant files are loaded the first time a tile needs them; a tile or a variant file
that cannot be read is reported in the console and skipped. The trees of a variant in a
tile whose nearest point is far enough for all of them to be at the coarsest level go
whole into separate meshes, refilled only when that set of tiles changes; the other trees
choose their level one by one on every camera move. On the 2 km scene seen from 450 m up
with 63 tiles (2.44 million plants) loaded, a small camera move then takes 3 ms to choose
the levels and 5 ms to draw the next frame, against 160 ms and 80 ms when every instance
is refilled, with the same count at each level. A small local server
serves the folder and cuts heights out of the heightmap:

    uv run --no-project --with numpy python tools/ecosystem_viewer/serve.py OUT --open

then `http://127.0.0.1:8765/?x=1260&z=100&size=100` aims the camera at the 100 m square
whose corner is 1260 m east and 100 m south of the terrain origin (the figure and the pole
stand at the middle of its near edge); `&view=overview|edge|ground` picks the camera, keys
1, 2, 3 switch it, and `&radius=` sets the streaming distance. The panel counts the tiles
and trees loaded and the trees drawn at each kind of level. Key L colours the trees by level (blue level 0,
yellow reduced meshes, magenta impostors; `&lodcolors=1` starts with it), and `[` `]`
scale the switch distances. `screenshots.py URL DIR` saves the three views with headless
Chrome (Playwright), once the tiles near the camera are loaded and the antialiasing has
converged. `lods.js` holds what an engine needs to draw the levels and can be
reused alone: loading the levels of a variant with their `extras` and the mip chains baked
in the file ([Levels of detail](lod.md#mipmaps)), building coverage-preserving mipmaps
for a file that has none, and the impostor shader. `probe.html` measures the
coverage and mean colour of each level of one variant against level 0 rendered at four
times the resolution, from a given distance.

**Temporal antialiasing** (`taa.js`, off with `&taa=0`). While the camera and the scene
are still, each frame is drawn as usual with the camera moved by a sub-pixel offset of
the Halton (2, 3) sequence and the impostor dither moved by 5.588 pixels per frame
(Jimenez 2014), and folded into a running mean in linear light; after 32 frames the mean
is only shown. Any camera move or change of the drawn trees restarts the mean, so a moving
view is the plain frame and nothing ghosts; there is no reprojection. Still frames lose the
grain of the dithered impostors and of the alpha-tested leaves; the mean colour in linear
light of the overview, edge and ground views is that of the frames without it to within
0.1 of 255. Headless Chrome on a desktop graphics card, waiting for each frame with a
one-pixel read, at the views of the URL above: a frame takes 20, 45 and 64 ms (overview,
edge, ground) without it, the same while it accumulates, and 1.5 ms once it has converged.

**Load time.** With the mip chains baked in the variant files, the overview of the URL
above (14 tiles, 0.61 million plants) is ready, tiles and variants loaded, 5.6 to 6.4 s
after navigation in headless Chrome, against 24 s when `lods.js` built the mipmaps of every
leaf texture and impostor atlas in JavaScript.

## Levels of detail

Each variant carries three mesh levels and an octahedral impostor
([Levels of detail](lod.md)). Level 0 is the full tree. Levels 1 and 2 keep the
branches that matter at their distance and a random share of the leaves, the kept leaves
enlarged so that the leaf area is unchanged: the stochastic simplification of Cook et al.
(2007), which keeps the density and the silhouette of the crown where fewer, larger cards
would. The impostor is baked from level 0 with the CPU rasterizer as `frames x frames`
views over the hemisphere (Brucks 2018) and drawn as one quad; billboard clouds (Décoret
et al. 2003, adapted to trees by Fuhrmann et al. 2005) remain available with
`[library] billboard`. Each level records `max_screen_height` in its `extras` and in the
manifest: the viewer draws the coarsest level whose limit is at least the tree's height
on screen in pixels, switching back to a finer one only at 1.15 times the limit, so trees
do not flicker on a boundary. Weber and Penn (1995) degrade leaves and branches with
distance in the same spirit; Bruneton and Neyret (2012) go further for whole forests,
prefiltering the canopy into a shader that keeps its reflectance at any distance, which a
renderer could add beyond the impostors.

Later work points to what the chain still lacks. Reshadable impostors (Wu et al. 2025)
store a G-buffer per view, as our frames do, and filter the normals instead of
renormalizing them. Neural billboards (Olajos and Doggett 2026) fit the ambient term of a
diffuse billboard to path-traced references and learn a residual. Appearance aggregation
(Zhou et al. 2025), neural prefiltering (Bako et al. 2023, Weier et al. 2023) and
directional voxels (Dos Santos Brito et al. 2023) replace far trees with filtered volumes,
like the voxels of Nanite Foliage. Hasselgren et al. (2021) fit meshes and textures to
reference images by differentiable rendering. Van Antwerpen et al. (2026) path-trace
forests and dither the opacity of far foliage: thresholding it had raised
coverage by 11 % and dimmed the trees.

Far trees first lost their leaves because of filtering, not geometry: alpha-tested leaf
cards with ordinary mipmaps average the alpha of small leaves under the cutoff, and a
broadleaf crown at 150 to 400 m kept 40 % of its pixels (the reduced levels themselves kept
their area). The variant files carry coverage-preserving mipmaps (Castaño 2010), each level's
alpha scaled so that the share of texels above the cutoff stays that of level 0; the
crowns then cover 0.8 to 1.3 times the reference. Engines have such an option at import
(Unity's "mip maps preserve coverage"). The impostor frames dither their coverage instead,
and so do the mipmaps of their atlas: their texels mix leaves and bark, and scaling the
alpha would keep the bark. Every level also has the colour of its filled texels bled into
the transparent ones, so that bilinear filtering does not darken the edges
([Levels of detail](lod.md#mipmaps)). Alpha to coverage, with the
cutoff 0.5 as the reference, lowered the coverage by another quarter and is not used.

On the 300 m tile at (1200, 60) of the Pyrenees 2 km run (10 188 mature trees, 70 342
young plants), the median frame in Chrome on a desktop graphics card went from 115 to 135
ms with three mesh levels to 8 to 21 ms with the impostors, and the overview draws 0.7
million triangles. The 106 variant files grow from 831 to 917 MB (measured before the
variant files carried their mip chains).

The files stay usable in engines that do their own levels: level 0 is an ordinary
alpha-masked mesh that Nanite (Unreal 5.7) can take with its foliage voxelization for far
views, and the impostor level without its shader is a single billboard.

## Arbrume trees for the simulated trees

With `--grow` (`variants::grouped_forest` in Rust), the mature trees become Arbrume trees
shaped by the stand they grew in, and `arbrume ecosystem` also writes the files of
[`arbrume forest`](forest.md): one `.glb` per variant, the forest tiles
`forest_tiles.json` and `forest_tiles/` (below), and the manifest `forest.json`. With
`--whole-files` it also writes, for the whole terrain, `forest_instanced.glb` with every
tree as an instance of its variant at each level of detail and the instance tables
`forest_instances.csv` and `.bin`.

```sh
arbrume ecosystem --species fixSun_v18.json --lips Lips --env Pyrennees_2km --years 700 \
    --grow --variants 2 --model Fir=spruce_like --model Beech=forest_grown_broadleaf ... \
    --out out/pyrenees
```

1. **Groups.** The trees of each species are cut into `--age-bands` bands of height and
   `--vigor-bands` bands of carbon pool, at the quantiles of that species, so that the
   bands hold as many trees each. A group is a species, a height band and a vigor band.
2. **Age.** The `model` of an ecosystem species (or `--model KEY=SPECIES`) names its
   Arbrume preset or species file. It is grown once, and a group's variants are grown to
   the cycle at which the Arbrume tree is closest to the group's median height, so that
   leaves, needles and branching keep the size of a tree that tall. A preset that stops
   growing below that height is scaled up from its tallest form, and looks thinner.
3. **Stand.** Each variant is a real tree of the group, the one closest to the median
   height, grown with [`grow_coupled`](forest.md) together with the mature trees that
   surround it in the simulation within `--stand-radius` meters, at their positions and
   heights. Its crown takes the room its actual neighbours leave it; this is how the
   distance to the neighbours sets the crown (the upstream paper does it with a crown
   radius from the mean distance to the neighbours).
4. **Instances.** Every tree takes a variant of its group, by a hash of its cell, scaled
   to its own height.

The number of meshes is bounded by `species x age bands x vigor bands x variants`,
whatever the size of the landscape. On the three upstream scenes, with five species and
the defaults (4 height bands, 2 vigor bands) and 2 variants per group:

| Scene | Mature trees | Groups | Meshes | Trees grown in stands | Grouping and calibration | Growing | Writing the files | `forest_instanced.glb` |
|---|---|---|---|---|---|---|---|---|
| 2 km | 0.30 M | 39 | 76 | 1 245 | 0.16 s | 0.67 s | 1.8 s | 443 MB |
| 4 km | 1.36 M | 39 | 77 | 1 408 | 0.47 s | 0.72 s | 5.1 s | 619 MB |
| 8 km | 5.03 M | 40 | 80 | 1 276 | 1.5 s | 2.5 s | 17 s | 1.26 GB |

Growing costs the same at every size, since it grows a sample of stands; the instanced
file grows with the number of trees, one transform per tree and level of detail.

### Young plants

With `--saplings` as well (`saplings::instantiate_saplings`, then
`GroupedForest::add_saplings`), the plants under 4 m join the forest. The simulation
keeps them as one mean tree per species and cell; each cell is turned into the plants it
stands for, as section 7.2 of the paper describes:

1. A species whose mean tree is at least 1.5 m tall (the threshold of the upstream
   sapling statistics) stands for the plants the self-thinning law of Reineke gives from
   its stand density index and diameter (`PlantData::get_num_trees_per_4m2`).
2. The cell holds as many plants as its densest species, a fraction being a draw.
3. Each plant takes a species by a draw weighted by those counts, and the height of that
   species' mean tree.
4. The plants are spread over the cell by dart throwing, no two closer than the crown
   radius of either; after 30 rejections in a row the cell is full.
5. Every draw is a hash of the cell, so a cell whose mean trees do not change keeps its
   plants.

Their variants are grown under the canopy (`young::GroupedForest::add_saplings`), with
one level of detail:

1. **Light.** Each plant keeps the light of its cell: the light interference field of
   the last simulated year, the share of the open-sky light the crowns around let
   through.
2. **Groups.** The plants of a species are cut into `--sapling-bands` bands of height (3
   by default, between 1.5 m and 4 m) and `--sapling-light-bands` bands of light (2 by
   default), the light at the quantiles of that species. A group is a species, a band of
   height and a band of light, and grows `--variants` variants.
3. **Growth under shade.** A group's variants are grown with `canopy_light` (see
   [Surroundings](growth.md#surroundings)) set to the median light of its band, so every
   bud of the self-organizing model sees that much less light: the plant makes fewer
   shoots and sheds more of its shaded branches. The growth model has a compensation
   point (a bud makes `floor(alpha * Q)` metamers, so with the usual coefficients a
   seedling grows nothing under half the open light), so the light is not applied as is:
   the resource of a single-stem seedling above the one metamer it needs is the share of
   the light of what it is in the open. Species with the priority split
   (`excurrent_conifer`) respond weakly and not monotonically to it.
4. **Age.** The height curve of the species is grown again under that light, and the
   variants are grown to the cycle at which it is closest to the middle of the height
   band: a shaded plant is older than an open one of the same height. A group whose
   curve, or any of whose variants (grown with their own seeds and coefficients), stops
   below the bottom of its height band under that light is grown in the open instead,
   rather than scaled up from a stalled seedling.
5. **Parametric species** (`pine_like`, `oak_like`) do not read light: they keep one band,
   grown in the open. `--sapling-light-bands 0` grows every species in the open.

The canopy is not grown with the plant as the stand of a mature tree is: the shadow of a
metamer reaches only `shadow_depth` voxels below it, at scale 1 about 1.3 m for
`forest_grown_broadleaf`, 1.0 m for `excurrent_conifer` and 0.5 m for `thicket_shrub`, so
crowns several meters above a young plant would cast it no shade. There are at most
`species x height bands x light bands x variants` meshes.

On the 2 km scene (700 years, presets `Boxwood=thicket_shrub`, `Pine=pine_like`,
`Fir=excurrent_conifer`, `Oak=oak_like`, `Beech=forest_grown_broadleaf`, 2 variants), the
median light of the bands is 0.047 and 0.211 for boxwood, 0.244 and 0.371 for fir, 0.187
and 0.304 for beech. The young plants take 24 groups instead of 15 and 124 meshes instead
of 106. Their variants, at the band ages the calibration picks (leaf triangles of level 0,
mean of the two variants; height and crown width at scale 1):

| Group | Open: age, height, crown, leaf triangles | Shaded: light, age, height, crown, leaf triangles |
|---|---|---|
| Fir, 1.5 to 2.3 m | 3, 1.89 m, 1.17 m, 418 | 0.244: 4, 2.27 m, 1.42 m, 779 |
| Fir, 3.2 to 4 m | 6, 3.70 m, 2.19 m, 2 413 | 0.244: 6, 3.64 m, 2.00 m, 1 777 |
| Beech, 3.2 to 4 m | 5, 3.46 m, 0.79 m, 297 | 0.187: 9, 3.54 m, 0.78 m, 162 |

The same individual grown open and under the same light, with `arbrume gen
--surroundings` and `canopy_light` (seed 1):

These rows date from sparser presets: the plants now have about twice the metamers and three times the
leaves, and crowns about 0.75 times as wide.

| Preset, light | Age | Metamers | Leaves | Height | Crown width |
|---|---|---|---|---|---|
| `thicket_shrub`, open | 17 | 1 982 | 2 158 | 2.64 m | 3.25 m |
| `thicket_shrub`, 0.211 | 17 | 187 | 209 | 1.43 m | 1.61 m |
| `excurrent_conifer`, open | 12 | 420 | 617 | 7.22 m | 4.82 m |
| `excurrent_conifer`, 0.244 | 12 | 337 | 487 | 7.37 m | 4.53 m |
| `forest_grown_broadleaf`, open | 30 | 7 060 | 9 045 | 21.5 m | 13.5 m |
| `forest_grown_broadleaf`, 0.187 | 30 | 250 | 285 | 15.5 m | 4.4 m |

The shrub under shade is a few sparse stems instead of a dense dome, the broadleaf a
thin pole with a narrow crown; the conifer, whose leader takes the resource first, keeps
its height and loses a fifth of its shoots. At band heights the broadleaf preset is a
single stem in the open as well, so its young plants change little, and the fir groups
differ little from open ones. Near the compensation point the model is irregular, since
a bud whose share falls under one metamer stops: boxwood stops at 0.4 to 0.6 m at 0.047
and at 1.0 to 1.6 m at 0.211, below the bottoms of its bands, so all six of its groups
fall back to the open; on this scene only fir and beech are grown under shade.

The table below was measured with the variants grown in the open, as
`--sapling-light-bands 0` grows them:

| Scene | Young plants | Drawn in | Their groups | All meshes | Writing the files | `forest_instanced.glb` | `forest_instances.bin` |
|---|---|---|---|---|---|---|---|
| 2 km | 2.17 M | 0.10 s | 15 | 106 | 5.7 s | 585 MB | 99 MB |
| 4 km | 10.1 M | 0.49 s | 15 | 107 | 24 s | 1.10 GB | 459 MB |
| 8 km | 37.5 M | 2.0 s | 15 | 110 | 109 s | 3.17 GB | 1.70 GB |

Upstream counts 5.10 M, 23.6 M and 92.9 M saplings on the same scenes (its
`GetSaplingsCount`, which does not space the plants); the crowns that may not overlap
here keep about 40 % of them. At 8 km the files, not the computation, are the cost: the
instanced file holds one transform per plant and level of detail. The two tables above
were measured before the forest tiles, with three mesh levels and no impostor, when the
whole-terrain files were always written.

### Forest tiles

`--grow` cuts the trees and young plants into square tiles of `--tile` meters (256 by
default) over the terrain: per tile, one file of 12-byte records (position from the tile
corner, height, yaw, scale and lean, each quantized to 16 or 8 bits) grouped by variant,
and one index, `forest_tiles.json`, with each tile's bounds, file, tree count and trees
per variant, the variants and their files, and the quantization constants. The variant
meshes stay in their own files, shared by every tile. [Forests](forest.md#files) gives
the format and the worst error of each field: 1.95 mm in `x` and `z` for 256 m tiles,
5 mm in height, 0.0027 degrees of yaw and 0.017 % of scale.

The whole-terrain files are written only with `--whole-files`. A viewer or an engine
streaming the landscape needs the tiles, not one transform list of the whole terrain,
and `forest_instanced.glb` stops working first: on the 8 km scene it would be 5.96 GB,
over the 4 GiB limit of the `.glb` format, and the command fails. `--whole-files` is for
small scenes, to open the forest in a tool that reads `EXT_mesh_gpu_instancing` or the
instance tables. The mature trees alone stay in `instances.bin` and `instances.csv`.

The same scenes with young plants as above and the current levels (three mesh levels and
an impostor), on the machine of [What it costs](#what-it-costs). "Before" is the
command writing the whole-terrain files, as it did before the tiles; "tiles" is the default.
Writing includes the variant files (932 MB at 2 km, 1.08 GB at 8 km), the same in both.
The sizes and writing times of this table were measured before the variant files carried
their mip chains; with them, the 124 variant files of the 2 km scene of the load time
above are 1.05 GB and take 1.9 s to write.

| Scene | Trees and young plants | Before: `forest_instanced.glb` | Before: `forest_instances.bin` / `.csv` | Before: writing | Tiles: files | Tiles: bytes | Index | Tiles: writing |
|---|---|---|---|---|---|---|---|---|
| 2 km | 2.47 M | 1.12 GB | 99 MB / 188 MB | 17.5 s | 64 | 29.7 MB | 70 KB | 5.0 s |
| 8 km | 42.6 M | fails: 5.96 GB over the 4 GiB limit | not reached | | 1 024 | 511 MB | 0.93 MB | 5.1 s |

A tile holds 21 000 to 69 000 trees and young plants at 2 km (257 to 831 KB), 1 200 to
83 000 at 8 km (15 KB to 1.0 MB). The forest tiles are 12 bytes per plant against 40 for
the binary table.

Presets that stop growing well under the `hmax` of their species are stretched to
reach it: `cypress_like` reaches about 15 m at age 50 and would look sparse as a 25 m tree, where
`spruce_like` and `excurrent_conifer` reach 23 to 26 m at age 50.

## From Python

The Python package runs the same pipeline with `arbrume.Ecosystem` (see
[Python bindings](python.md#ecosystems), which also has a Blender script that instances
the trees on the terrain):

```python
import arbrume

eco = arbrume.Ecosystem("example", 1000.0, backend="cpu")  # the example preset, --hills 1000
eco.simulate(200)  # --years 200; may be called in steps
trees = eco.trees()  # positions, heights, species, ... as NumPy arrays
maps = eco.maps()  # species, height, light, canopy, regeneration, ... grids
eco.write("out/ecosystem")  # the files of the command line, without --grow
forest = eco.grow("out/ecosystem", saplings=True)  # --grow --saplings
```

The terrain is a side of hills, a heightmap dict or an environment folder; the options
of `grow` are those of `--grow` with the same defaults. The files `write` gives equal
those of the command line for the same inputs on the processor backend. The steps around
the simulation that both share (the scene, the models, the files, the grouped forest)
are in `arbrume_ecosystem::pipeline`.

## Backends and equivalence

Both backends work on `Buffers`, which holds every grid in the layout of the upstream
textures; the graphics backend uploads and reads them back texel for texel. Maps that the
textures store as 16-bit floats are rounded once, for both.

The graphics backend parses the upstream GLSL with the front end of naga after a few
mechanical edits (include expansion, a uniform block for the loose uniforms, binding
sets; `UPSTREAM.md` lists them) and keeps the upstream work group sizes and dispatch
shapes. The state stays on the card from year to year: nothing is read back until the
trees or the timings are asked for. It needs a card and driver (Vulkan, Direct3D 12 or
Metal through wgpu) that bind `R8UI`, `R16F`, `R32F` and `RG32F` storage images with the
access each pass declares: `species` (`R8UI`) and `age`, `carbonPool` and `regenLayers`
(`R32F`) read-write, the others read-only or write-only, and on Direct3D 12 all of them
read-write. A Metal card of read-write tier 1 cannot write and read `R8UI`. Without
such a card, `--backend auto` uses the processor.

The processor backend computes the same quantities in `f32`, in parallel over rows, and is
organised for a processor where that pays (`UPSTREAM.md` lists how each module differs
from its shader); its result does not depend on the thread count. On the test scene the
two backends agree on every texel after each pass, and hold the same forest after a
century (`tests/gpu.rs`); differences can only come from the rounding of `exp`, `pow` and
the trigonometric functions, and from the order of a few sums and products. The fire is the exception, documented in
`cpu/compute_fire.rs`: the processor reads the state from before the step, the shader
lets fire run ahead within a step.

### Graphics interfaces

wgpu looks for a card on Vulkan, Direct3D 12 and Metal. The environment variable
`WGPU_BACKEND` (`vulkan`, `dx12`, `metal`, or a comma list) restricts the search, for the
command line, the examples and the tests alike; in code, set `GpuOptions::backends`. On
Direct3D 12, wgpu compiles the shaders with DXC when it finds `dxcompiler.dll` on the
`PATH` (the Windows SDK ships one in `bin\<version>\x64`), and with the older FXC
otherwise; `WGPU_DX12_COMPILER=fxc` or `dxc` forces one. OpenGL is not built in. A
`WGPU_BACKEND` that names none of `vulkan`, `dx12` and `metal` (a typing error, or `gl`)
is an error, also with `--backend auto`, rather than a reason to fall back to the
processor.

To test one interface, name it: with `WGPU_BACKEND` set, a missing card fails the tests
instead of skipping them.

```sh
WGPU_BACKEND=dx12 cargo test --release -p arbrume-ecosystem --test gpu -- --nocapture
```

Tested on 2026-12-11 on an NVIDIA GeForce RTX 5070 (driver 610.88), Windows 11 build
26200, wgpu 31.0.1, with `tests/gpu.rs`:

| Interface | Shader compiler | Texels that differ after each pass | Century: trees per species (processor 4805, 4022, 1) | Cells holding another species | Cells on fire (processor 359) |
|---|---|---|---|---|---|
| Vulkan | SPIR-V from naga | 0 | 4805, 4022, 1 | 0 of 11 875 | 359 |
| Direct3D 12 | FXC | 0 | 4805, 4022, 1 | 0 of 11 875 | 359 |
| Direct3D 12 | DXC (Windows SDK 10.0.26100) | 0 | 4805, 4022, 1 | 0 of 11 875 | 359 |

Direct3D 12 needs two adaptations, without which the same test failed there (`UPSTREAM.md`
lists both):

- wgpu 31 puts a barrier between two passes that use the same storage image on Direct3D 12
  only when the first pass binds it read-write. `compute_seedsource.glsl` writes
  `seedCount` write-only and `compute_sprob.glsl` reads it read-only, so the seed pass read
  the counts of the previous year: 65.9 % of the `sProbs` texels differed after the pass,
  and 1 095 of 11 875 cells held another species after a century. On Direct3D 12 every
  image is therefore bound read-write; Vulkan and Metal keep the access the shaders declare.
- FXC loses the first of the two stores that turn a burning cell into a burned, empty one
  in `compute_fire.glsl`, and the cell stayed burning. One store of the same value
  replaces them on every interface.

Not tested: Metal, which needs a Mac; Linux, because this machine has no WSL2
distribution installed. Under Linux the graphics backend uses Vulkan, through the
vendor driver or a software one such as lavapipe.

Speed on the same card, which another job kept 97 % busy during these runs: the times
are higher than in the tables below and only compare the interfaces with each other.
Milliseconds per simulated year, upstream 2 km scene, 100 warm-up years then 100
measured years, two runs each, interleaved:

| | Vulkan | Direct3D 12, DXC | Direct3D 12, FXC |
|---|---|---|---|
| Wall clock | 7.44, 7.54 | 7.84, 8.08 | 16.78, 17.80 |
| Passes | 7.34, 7.45 | 7.22, 7.44 | 15.98, 16.97 |
| LIF pass | 5.23, 5.32 | 5.05, 5.38 | 14.12, 15.04 |
| Mature trees at year 200 | 231 267 | 231 262 | 231 265 |

On the 8 km scene (20 warm-up years, 20 measured, one run) a year takes 76.2 ms on
Vulkan, 90.0 ms on Direct3D 12 with DXC and 105.2 ms with FXC, the light pass 56.8, 65.5
and 85.3 ms; the three hold the same 766 026 mature trees. Vulkan is the fastest here,
and on Direct3D 12 DXC is worth putting on the `PATH`: FXC makes the light pass up to
2.8 times slower.

### Continuous integration

The GitHub runners of `.github/workflows/ci.yml` have no graphics card. There
`tests/gpu.rs` prints `skipped` and passes, so CI tests the processor backend and the
translation of the shaders (they must parse and validate with naga, `src/gpu/shader.rs`),
not the graphics backend itself. Run `tests/gpu.rs` on a machine with a card, once per
interface, before changing a shader, `src/gpu/` or the version of wgpu.

## What it costs

Measured on one machine: NVIDIA GeForce RTX 5070 (12 GB, driver 610.88), AMD Ryzen 7
9700F (8 cores, 16 threads), 32 GB, Windows 11. The scenes are the three "Timings" scenes
of the upstream application (its Pyrenees terrains of 2, 4 and 8 km with its five-species
preset and light patterns, read from an upstream checkout), with the upstream protocol:
100 warm-up years, then the mean over 600 measured years.

- **Upstream** is the original application at the ported commit, built with MSVC 19.44
  and Qt 6.10.3 and driven by its own timing functions (OpenGL 4.6, `GL_TIME_ELAPSED`
  queries around each dispatch).
- **Graphics** is `GpuBackend` on Vulkan through wgpu 31, with a timestamp at the
  beginning and the end of each compute pass.
- **Processor** is `CpuBackend` on the 16 threads, timed around each pass, over 50, 20 and 8
  measured years.

Reproduce with `cargo run --release -p arbrume-ecosystem --example bench -- --env
<Environments/Pyrennees_8km> --preset <Presets/fixSun_v18.json> --lips <Lips>
[--backend cpu]`.

### Per simulated year

Milliseconds per simulated year; each graphics figure is the mean of two runs that agree
within 2 %.

| Scene | Cells | Mature trees | Upstream, passes | Graphics, passes | Upstream, wall | Graphics, wall | Processor, wall |
|---|---|---|---|---|---|---|---|
| 2 km | 1000 x 1000 | 0.30 M | 5.29 | 4.13 | 6.24 | 4.18 | 38 |
| 4 km | 2000 x 2000 | 1.36 M | 21.08 | 16.65 | 22.42 | 16.70 | 176 |
| 8 km | 4000 x 4000 | 5.03 M | 82.54 | 65.61 | 83.41 | 65.66 | 635 |

The wall clock is the time of the measured years divided by their number. Upstream waits
for the card after every year; the graphics backend lets four years queue
(`GpuOptions::years_in_flight`), which is why its wall clock equals its pass time.
Waiting after every year like upstream (`years_in_flight: 0`), its wall clock is 5.7, 18.3
and 68.1 ms.

The mature tree counts differ from upstream by less than 0.1 % (301 062 against 301 136
at 2 km, 5 029 668 against 5 031 451 at 8 km): the transcendental functions of the two
graphics interfaces round differently, and the temperature map is not rounded through a
16-bit image on the way in.

### Per pass

Milliseconds per simulated year.

| Pass | 2 km upstream | 2 km graphics | 4 km upstream | 4 km graphics | 8 km upstream | 8 km graphics | 8 km processor |
|---|---|---|---|---|---|---|---|
| Canopy | 0.015 | 0.013 | 0.036 | 0.030 | 0.142 | 0.126 | 6.1 |
| Stamp | 0.017 | 0.015 | 0.054 | 0.048 | 0.336 | 0.316 | 7.1 |
| LIF | 3.270 | 2.828 | 13.619 | 11.639 | 52.974 | 45.764 | 63 |
| RegenLayers | 0.593 | 0.424 | 2.346 | 1.671 | 9.067 | 6.450 | 190 |
| Individuals | 1.031 | 0.557 | 4.011 | 2.540 | 16.271 | 10.328 | 164 |
| Seeding | 0.131 | 0.068 | 0.517 | 0.301 | 2.040 | 1.154 | 179 |
| SeedSource | 0.050 | 0.040 | 0.080 | 0.069 | 0.282 | 0.270 | 8.0 |
| SeedProb | 0.185 | 0.188 | 0.422 | 0.355 | 1.428 | 1.203 | 18 |
| Total | 5.290 | 4.131 | 21.084 | 16.652 | 82.537 | 65.609 | 635 |

The graphics backend is faster than upstream on every pass but one: `SeedProb` at 2 km,
where the two are within 2 % of each other (3 microseconds on a pass of a fifth of a
millisecond over a grid of 100 x 100 cells).

Two choices make the graphics backend this fast:

- The shaders are compiled without the bounds and loop checks wgpu adds by default
  (`GpuOptions::runtime_checks`), as OpenGL runs them. With the checks the light pass is
  a quarter slower (14.5 ms against 11.6 ms at 4 km) and falls behind upstream.
- The end of a year polls for completion instead of blocking. On this driver a blocking
  wait sleeps in steps of the system timer: about 30 ms per year for 5 ms of work at
  2 km.

The processor backend is there for machines without a suitable card and as the reference
the graphics backend is tested against: at 8 km a year takes it 0.64 seconds, 10 times the
graphics backend. Three passes share most of it, the saplings, the mature trees and the
seeding, which evaluate the response functions of every species in every cell. (Its
measured years end at year 108 to 150 instead of 700, hence fewer trees: 4.69 M at 8 km.)
The processor figures were taken with the process at high priority, because other jobs
were using most of the cores of the machine; they are the medians of the runs of the next
section.

The processor backend does not transcribe the shaders loop for loop. The light pass walks
the trees that cast shade and multiplies one row of each pattern into the cells it reaches,
instead of gathering 41 x 41 cells per cell. A growth season runs cell by cell instead of
grid by grid, the terms of the vigor that do not change within a year are computed once per
cell and species, and the seed kernel is summed along rows.

### Response functions in SIMD vectors

Each response of the vigor (to the temperature and sunlight of a month, to the moisture,
slope and wind) costs an exponential. The processor backend evaluates them eight at a time
with the `f32x8` vectors of the `wide` crate, on stable Rust. The instructions are chosen
at compile time: one per operation when the build targets AVX, two four-lane halves with
SSE2 in a default `x86_64` build, NEON on `aarch64`, `simd128` on `wasm32` built with that
feature, and arrays of `f32` on other targets. The passes keep their structure and fill
the lanes with what they have at hand (`src/response.rs` documents it):

- the saplings (`RegenLayers`) read the climate of a cell once for all its species, and put
  the months of a season in one vector and the moisture, slope and wind with the last
  month in another;
- the seeding puts the five terms of a species in one vector;
- the mature trees (`Individuals`) run the trees of a row eight at a time, month by month,
  with one vector for their temperatures and one for their sunlight.

The exponential is the Cephes `expf` polynomial written with separate multiplications and
additions. Every instruction set above rounds the other operations as IEEE 754 requires,
and a NaN argument of the exponential is returned as NaN on all of them (a NaN term is then
passed over by the minimum of the vigor, as before), so a lane gives the same bits whatever
the target and whatever the other lanes hold, and the result does not depend on the thread
count. The polynomial is within 2 units in the last place where `f32::exp` is within 1:
the responses move by a few `1e-7`, and `tests/gpu.rs`
still finds every pass equal to the graphics backend within its `1e-4` tolerance. A draw
that falls within that difference of a vigor can go the other way: at 2 km the measured
years end with 242 751 mature trees instead of 242 750; at 4 and 8 km the counts are
unchanged (1 352 251 and 4 689 660).

Milliseconds per simulated year of the processor backend before and after, on the machine
above with the default build, 16 threads at high priority; each figure is the median of 5
runs at 2 km and 3 runs at 4 and 8 km, before and after alternating. Other jobs were running:
the Windows processor load was 54 to 100 % just before the runs, and the benchmark process
got 86 to 94 % of the 16 threads. The runs of each scene agree within 3 %. A run on an idle
machine is still to be done.

| Pass | 2 km before | 2 km after | 4 km before | 4 km after | 8 km before | 8 km after | 8 km speedup |
|---|---|---|---|---|---|---|---|
| RegenLayers | 17.2 | 11.5 | 88.2 | 55.6 | 315 | 190 | 1.66 |
| Individuals | 10.5 | 8.5 | 58.9 | 47.5 | 206 | 164 | 1.26 |
| Seeding | 14.4 | 11.5 | 57.6 | 44.8 | 231 | 179 | 1.29 |
| Other passes | 6.6 | 6.3 | 28.4 | 27.8 | 102 | 102 | 1.00 |
| Wall clock per year | 48.8 | 37.8 | 233 | 176 | 856 | 635 | 1.35 |

The whole year is 1.29, 1.32 and 1.35 times faster at 2, 4 and 8 km. A build for the
processor it runs on uses all eight lanes in one instruction: with `RUSTFLAGS="-C
target-cpu=x86-64-v3"` (AVX2) a year at 2 km takes 31.5 ms against 37.8 for the default
build run alongside (medians of 3 runs, same conditions), and the seeding 7.8 ms against
11.6 (11.5 in the table above, from the other runs), with the same 242 751 trees.
