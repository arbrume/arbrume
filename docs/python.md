# Python bindings

The `arbrume` Python package wraps the `arbrume-gen` pipeline with PyO3. It generates
trees from Python and hands their meshes and skeletons to NumPy without copying them.

## Install and build

The wheels use the stable ABI (`abi3`) from Python 3.11 on: one wheel per platform loads
in CPython 3.11, 3.12, 3.13 and later, which covers Blender 4.2 LTS and every later
Blender. NumPy is the only runtime dependency. The free-threaded builds of CPython
cannot load `abi3` wheels.

Build from the repository with [maturin](https://www.maturin.rs) (1.9.4 or later):

```sh
cd crates/arbrume-py
uvx maturin build --release            # target/wheels/arbrume-<version>-cp311-abi3-<platform>.whl
uv venv && uvx maturin develop --release --uv   # editable install into .venv
```

The `Wheels` workflow (`.github/workflows/wheels.yml`, run by hand or on a tag) builds
the wheels for Linux x86_64 and aarch64 (manylinux), Windows x86_64 and macOS x86_64
and arm64, and uploads them as artifacts.

The tests are in `crates/arbrume-py/tests` (pytest). Set `ARBRUME_CLI` to the path of
the `arbrume` binary to also check that a tree exported from Python is byte-identical to
the file the command line writes for the same inputs.

## Generating trees

```python
import arbrume
import numpy as np

arbrume.presets()  # ['broadleaf', 'conifer', 'shrub']
tree = arbrume.generate("broadleaf", seed=42, age=20, quality=0.5)
tree = arbrume.generate("oak.toml", seed=1)  # a species file
tree = arbrume.generate(arbrume.preset_toml("shrub"), seed=1)  # TOML text
tree = arbrume.generate("broadleaf", seed=1, **{"foliage.length": 0.2})
tree = arbrume.generate("broadleaf", seed=1, overrides={"growth.gnarl": 5.0})

for part in tree.parts:  # bark, leaves, flowers: those the species has; then guests
    print(part.kind, part.material["name"], part.vertices.shape, part.indices.shape)

bark = next(part for part in tree.parts if part.kind == "bark")
positions = bark.vertices  # (n, 3) float32, meters, Y up
triangles = bark.indices  # (m, 3) uint32
area = (
    0.5
    * np.linalg.norm(
        np.cross(
            positions[triangles[:, 1]] - positions[triangles[:, 0]],
            positions[triangles[:, 2]] - positions[triangles[:, 0]],
        ),
        axis=1,
    ).sum()
)

skeleton = tree.skeleton  # one row per node, parents before children
tips = np.setdiff1d(np.arange(len(skeleton)), skeleton.parents)
trunk = skeleton.positions[skeleton.orders == 0]

leaves = tree.organs.kinds == arbrume.ORGAN_KINDS.index("leaf")
leaf_nodes = tree.organs.nodes[leaves]

tree.save_glb("broadleaf_42.glb")  # root node named after the file stem
data = tree.to_glb()  # the same file as bytes
tree.stats["triangles"], tree.metadata["seed"]
```

`species` is a preset name, else a path to an existing species file (`str` or
`pathlib.Path`), else TOML text. Overrides are dotted paths into the species file, as in
the `overrides` of a batch config file (see [](cli.md)); since dotted names are not
valid Python keywords, pass them with `**{...}` or as `overrides={...}`. `age` defaults
to 10 cycles, `scale` and `quality` to 1. The mesh is seeded with the plant seed, as in
the command line, so `generate(s, seed=arbrume.plant_seed(base, i), ...)` gives plant
`i` of `arbrume gen --seed base`. With `textures=True` the materials of the parts carry
the procedural textures of the species ([Textures](textures.md)) as PNG bytes in
`part.material` (`base_color_texture`, `normal_texture`, `roughness_texture`) and the
leaves are cards cut by the alpha of the texture; the textures of each species are
synthesized once and kept for the process (the cache is emptied beyond 32 species).
With `junctions="tier-b"` the branches are stitched into their parents and the bark of
each stem is one closed surface once vertices of equal position are welded
([Junctions](junctions.md)); the default is `"tier-a"`.

Errors raise `ValueError` with the message of the Rust error (invalid species file,
unknown or invalid override, invalid scale, quality, seed or age),
`FileNotFoundError` for a missing species file and `TypeError` for an argument of the
wrong type.

With `leaves=False` the plant is meshed without its leaves, wood alone, which is faster
and lighter; `tree.to_glb(leaves=False)` and `tree.save_glb(path, leaves=False)` leave
the leaf parts out of a tree meshed with them. The twigs of a bare plant
(`overrides={"foliage.bare": True}`) are in the leaf part: `leaves=False` removes them
too, and `crown_base` is then measured on them.

`tree.stats` holds the counts of the graph and of the mesh, the `bounds` and `height` of
the whole mesh, and:

- `parts`: one dict per mesh part, its `kind` (`"bark"`, `"leaf"`), `material` name and
  `bounds` (`None` for an empty part). Flowers are a second part of kind `"leaf"`, whose
  material is named `flower`; a grass drawn as ribbons (`bark.drawn = false`) has no bark
  part;
- `crown_base`: the height of the lowest leaf vertex above the base, a clearance under
  the foliage rather than a forestry crown base (one low shoot sets it, and it is
  negative for leaves that hang below the base), `None` without leaves;
- `empty_reason`, only when the mesh is empty (`bounds` is `None`): nothing grew at
  this age, every branch was shed (shaded out, blocked, past its lifespan), or every
  the mesh is empty for another reason.

These three keys are computed on first access and are not in `tree.metadata["stats"]`.
A glb written with `leaves=False` carries `"leaves": false` in its metadata.

### Sizes without meshing

```python
arbrume.size_curve("oak_like", [5, 10, 20, 40], seed=1)
# [{'age': 5, 'height': 1.6, 'width': [1.1, 0.9], 'spread': 1.1, 'crown_base': 0.6}, ...]
arbrume.preset_info("clump_grass_like")
# {'name': ..., 'ages': (1, 3), 'scales': (0.7, 1.3), 'smallest': {...}, 'largest': {...}}
```

`size_curve` grows the plant at each age, in parallel, without meshing it, and measures
it as its mesh would be: `height` above the base, `width` along X and Z, `spread` (the
larger width) and `crown_base` (lowest leaf point), in meters. The leaves are placed exactly as the mesh
places them (at the `quality` given, since a lower quality keeps fewer, larger leaves)
and the wood counts with its radius, so the numbers match `tree.stats` within a
fraction of a branch radius. A root system is left out. It takes the keyword options
of `generate`; all but `junctions` change the sizes (`textures=True` measures leaf
cards, `leaves=False` the wood alone). Growing dominates, so each age costs roughly
half to most of a `generate`; the ages run in parallel. `preset_info` gives the range of ages and scales of a preset (its
`[variation]` table) and the sizes of the plant of seed 0 at both ends: youngest at the
smallest scale and oldest at the largest.

For herbs and grasses the width comes mostly from the leaves: a plant `W` m wide is
reached by scaling `foliage.length`, which `size_curve` measures directly, e.g.
`arbrume.size_curve("clump_grass_like", [3], **{"foliage.length": 0.4})`. The comment
at the top of each preset gives its typical size.

### Batches

```python
trees = arbrume.generate_many("conifer", seeds=range(1000), age=15, threads=8)
trees = arbrume.generate_many(
    [
        {"species": "broadleaf", "seed": 1, "age": 20},
        {"species": "shrub", "seed": 2, "overrides": {"foliage.length": 0.05}},
    ],
    quality=0.5,  # default for the jobs that set none
)
```

`generate_many` releases the GIL and runs the batch on a `rayon` pool (`threads`
workers, default: all cores or `RAYON_NUM_THREADS`). The trees come back in input order
and are identical to calling `generate` on each job, whatever the number of threads.
Every tree of the batch is held in memory; split very large datasets into chunks, or
use the command line. `generate` releases the GIL too, so Python threads may call it
concurrently.

### Stands

```python
trees = arbrume.generate_stand(
    [
        {"species": "open_grown_broadleaf", "seed": 1, "age": 14, "position": [-3, 0, 0]},
        {"species": "excurrent_conifer", "seed": 2, "age": 16, "position": [3, 0, 0]},
        {"species": "hedge_shrub", "seed": 3, "age": 8, "position": [0, 0, 2.5]},
    ],
    quality=0.5,  # default for the plants that set none
)
```

`generate_stand` grows the plants together, so that they shade one another (see
[Several plants](growth.md#several-plants-stands)), then meshes each, without the GIL.
Each plant is a dict with the keys of a job of `generate_many` (`species` required;
`seed`, `age`, `scale`, `quality`, `textures`, `junctions`, `overrides`, dotted
overrides) plus `position`, three numbers in meters, Y up. Keyword options are defaults
for every plant; `surroundings` are those of the whole stand, in its frame, and
`textures` on any plant textures them all. `threads` works as for `generate_many`.
A whole lot, trees of 18 m with grasses and herbs of 0.4 m over 30 x 40 m, grows as one
stand: plants of very different sizes cast their shade on grids of their own voxels.

**Shaded plants and their height.** A self-organizing plant among taller neighbours may
stay well below the height its age gives alone. A plant dict may carry `target_height`,
in meters above its base: once the stand has grown, a self-organizing plant whose
highest branch is still below its target keeps growing, one cycle at a time in the
shade of the stand, until it reaches the target or has grown as many extra cycles as
its age. `tree.age` is then the number of cycles it grew (to regenerate the stand, pass
the original age and target again, not `tree.age`); a tree still below its target
after that is suppressed by its neighbours. The height is checked before the branches
bend under their weight, so a tree may come back slightly below a target it reached.
Parametric plants and climbers ignore `target_height`; `None` means no target.

The trees come back in the order of the plants, each in its own frame with its base at
the origin: place tree `i` at `plants[i]["position"]`. They do not depend on the order
of the plants nor on the number of threads, and a stand of one plant at the origin is
the tree `generate` gives. Errors raise `ValueError` (invalid species, parameter or
position, a position missing or not three numbers, plants with different
surroundings) or `TypeError` (a plant that is not a dict).

## Forests

```python
placed = arbrume.forest(
    {
        "seed": 7,
        "terrain": {"size": [400.0, 400.0], "hills": {"amplitude": 40.0, "wavelength": 200.0}},
        "species": [
            {"species": "excurrent_conifer", "density": 120.0, "age": 25, "overlap": 0.65},
            {"species": "thicket_shrub", "density": 300.0, "age": 10, "layer": 1},
        ],
        "exclude": [{"circle": {"center": [0.0, 0.0], "radius": 30.0}, "falloff": 8.0}],
    },
    out="out/forest",  # optional: also write the files of `arbrume forest`
)
placed.positions, placed.rotations, placed.scales  # (n, 3), (n, 4) x y z w, (n,)
placed.species, placed.variants, placed.tints  # indices into names and library; (n, 3)
placed.library[0][1]["levels"]  # arbrume.Tree per level of variant 1
```

`arbrume.forest(config, *, grow=True, base=None, out=None, threads=None)` places the
forest of `config` (a dict with the keys of `forest.toml`, TOML text, or the path of a
file; see [Forests](forest.md)) without the GIL. With `grow` (the default) it also grows
the variant library, and the spacing of a species defaults to the crowns of its
variants; with `grow=False` only the placement runs and every species needs a
`spacing`. Relative paths in the config start from `base`, by default the directory of
the file or the current directory. `out` writes the variant files, instanced file,
tables and manifest there; `threads` sets the worker threads.

It returns an `arbrume.Forest`: `instances` is a structured array of
`arbrume.INSTANCE_DTYPE` (the 40-byte record of the binary table) and `positions`,
`rotations`, `scales`, `species` and `variants` are views of its fields; `tints` is the
colour factor as floats. `names` are the species labels, `library[s][k]` describes
variant `k` of species `s` (`levels`, one `arbrume.Tree` per level of detail, the
billboard last; `kinds`, `max_screen_height`, `seed`, `height`, `crown_radius`,
`trunk_radius`), `terrain` holds `origin`, `size`, `samples` and the `heights` as a
`(rows, columns)` array, `report` the counts per species against their target, and
`coupled` the `(instance index, Tree)` of the coupled region. The placement depends on
the config only, not on `threads`. An invalid config raises `ValueError`.

## Ecosystems

`arbrume.Ecosystem` runs the forest succession simulation of [Ecosystems](ecosystem.md),
the pipeline of `arbrume ecosystem`, from Python:

```python
eco = arbrume.Ecosystem("example", 1000.0, backend="auto")  # hills of 1 km
for step in range(10):  # 100 years; progress or a stop between steps
    eco.simulate(10)
eco.year, eco.device  # 100, 'NVIDIA GeForce RTX 5070 (Vulkan, ...)'

trees = eco.trees(min_height=4.0)  # the mature trees of this year
trees.positions, trees.yaws, trees.heights  # (n, 3) Y up on the terrain, (n,), (n,)
trees.species, trees.dbh, trees.ages, trees.carbon, trees.cells

maps = eco.maps()  # the grids of this year
maps.species, maps.height, maps.light  # (rows, columns) over 2 m cells
maps.canopy, maps.regeneration, maps.seed_probability, maps.resources

eco.write("out/ecosystem")  # trees.csv, instances.bin/.csv, ecosystem.json, terrain.*
forest = eco.grow("out/ecosystem", variants=2)  # an arbrume.Forest; forest files in out
```

**Loading.** `Ecosystem(species, terrain, *, latitude=45.0, lips=None, models=None,
backend="auto", threads=None)`:

- `species`: `"example"` (the three species of `crates/arbrume-ecosystem/data/example_species.json`, built in),
  the JSON text of a preset, or the path of a preset file ([Species](ecosystem.md#species)).
  Model files of a preset file are relative to its directory.
- `terrain`: a number, the side in meters of a square of procedural hills (those of
  `arbrume ecosystem --hills`); a dict `{"heightmap": path, "size": [x, z], "heights":
  [low, high]}` (`--heightmap`, `--size`, `--heights`); or the path of an upstream
  environment folder (`--env`). The terrain must be at least 20 m on a side.
- `latitude` sets the sunlight of hills and heightmaps; `lips` is a folder of light
  patterns, generated from the crowns when absent; `models` maps a species key to its
  Arbrume species, like `--model KEY=SPECIES`.
- `backend`: `"auto"` (the graphics card when wgpu finds one, else the processor),
  `"gpu"` or `"cpu"`. `device` names what runs it. `threads` sets the worker threads of
  the processor work (default: the global `rayon` pool).

An invalid preset, terrain, model key or backend raises `ValueError`; a file that cannot
be read, or a graphics card that fails (or is missing with `"gpu"`), `RuntimeError`.

**Running.** `simulate(years)` advances the simulation by `years`, without the GIL; `year`
counts the years so far. Several calls give the same state as one call with their sum, so
a long run can be cut into steps to show progress or to stop. Within a backend the result
does not depend on the steps nor on `threads`; the processor and the graphics card can
differ by a few trees (see [Backends and equivalence](ecosystem.md#backends-and-equivalence)).

**Reading.** `trees(min_height=0.0)` and `maps()` copy the state of the current year once
into an `EcosystemTrees` or an `EcosystemMaps`, whose array properties are read-only NumPy
views of that copy, like the arrays of a `Tree` ([](#arrays-without-copies)); `buffer(name)`
returns the raw `Buffer`. Later years do not change them.

| `EcosystemTrees` | Shape | dtype | Content |
|---|---|---|---|
| `species` | `(n,)` | uint16 | index into `eco.species` |
| `positions` | `(n, 3)` | float32 | base of the trunk on the terrain, meters, Y up: the center of its 2 m cell moved by up to 1 m, as in `trees.csv` |
| `yaws` | `(n,)` | float32 | turn about the vertical axis in radians, as in the instance tables |
| `heights`, `dbh` | `(n,)` | float32 | height and diameter at breast height, meters |
| `ages`, `carbon` | `(n,)` | float32 | nominal age (argument of the growth function), carbon pool (at most 1, under 0 under stress) |
| `cells` | `(n, 2)` | int32 | column and row of the 2 m cell |

| `EcosystemMaps` | Shape | dtype | Content |
|---|---|---|---|
| `species` | `(rows, columns)` | uint8 | species of the mature tree of the cell, 255 for none |
| `height` | `(rows, columns)` | float32 | its height in meters, 0 for none |
| `age`, `carbon` | `(rows, columns)` | float32 | its nominal age and carbon pool |
| `light` | `(rows, columns)` | float32 | light interference field: the share of light under the crowns, 1 in the open |
| `canopy` | `(rows10, columns10, 2)` | float32 | tallest and mean tree height of each 10 m cell, as of the start of the last year |
| `regeneration` | `(species, rows, columns)` | float32 | nominal age of the mean sapling of each species |
| `seed_probability` | `(species, rows20, columns20)` | float32 | seed probability over 20 m cells |
| `resources` | `(layers, rows, columns)` | float32 | sunlight of months 2 to 10, moisture, temperature, slope, and wind when the scene has one |

Rows run along the terrain `z` axis and columns along `x`: cell `(row, column)` covers
`x` from `2 * column` to `2 * column + 2` meters from the terrain origin. `species`
lists the species of the preset (`species` key, `name`, `color`, `model`, `model_height`)
and `terrain` holds `origin`, `size`, `samples` and the `heights` as a `(rows, columns)`
array.

**Writing and growing.** `write(out, *, min_height=0.0, variants=1)` writes the files of
`arbrume ecosystem` without `--grow` ([Outputs](ecosystem.md#outputs)); for the same
preset, terrain and years they are byte-identical to those of the command line on the
processor (a test checks it when `ARBRUME_CLI` is set). `grow(out=None, **options)` groups
the trees, grows the variants of each group among their neighbours and returns an
`arbrume.Forest` ([Forests](#forests)) whose `report` also holds `groups`,
`sapling_groups`, `saplings`, `unique_meshes`, `stand_trees` and `calibration_seconds`;
with `out` it writes the forest files of `--grow` there. Its options are those of
`--grow`, with the same defaults: `min_height` (0), `variants` (1), `age_bands` (4),
`vigor_bands` (2), `stand_radius` (6.0), `quality` (1.0), `lods` (3), `impostor`
(`True`), `saplings` (`False`), `sapling_bands` (3), `sapling_light_bands` (2, the
bands of light under the canopy of [Young plants](ecosystem.md#young-plants); 0 grows
them in the open), `tile` (256.0, the side in meters of the forest tiles) and
`whole_files` (`False`; `True` also writes the instanced `.glb` and the instance tables
of the whole terrain, see [Forest tiles](ecosystem.md#forest-tiles)); an unknown option
raises `TypeError`, and a tile side under 1 m or a grid of more than 4,194,304 tiles
raises `ValueError` before any tree is grown.

Measured on a 16-thread processor and an RTX 5070 (Windows, the release wheel), with the
example species on 1 km of hills: loading 0.58 s on the processor and 3.7 s on the
graphics card (device and shaders), 100 years in steps of 10 in 37.2 s on the processor
and 0.22 s on the graphics card, about 191,000 trees, `trees()` and `maps()` together
0.05 s (processor) and 0.5 s (graphics card, which reads the grids back), then `grow()`
of the graphics card result with the defaults, 20 groups and meshes, in 16.1 s.

## Surroundings, voxel masks and growth frames

Species in the self-organizing mode grow in response to what stands around them
([Growth](growth.md#surroundings)): a crown envelope the shoots stay inside, and
occluders that block growth, cast shade, or both. `generate`, `generate_many` and
`growth_frames` take them as the `surroundings` keyword, with the keys of a
`--surroundings` file of the command line ([Command line](cli.md)), in meters around
the plant standing at the origin, Y up:

```python
wall = {"shape": "box", "min": [1.5, 0.0, -8.0], "max": [2.0, 9.0, 8.0]}
tree = arbrume.generate(
    "open_grown_broadleaf",
    seed=1,
    age=25,
    surroundings={
        "envelope": {"shape": "ellipsoid", "center": [0, 5, 0], "radii": [2.5, 5, 2.5]},
        "occluders": [wall, {**wall, "blocks": False, "shade": 3.0}],
    },
)
tree = arbrume.generate("open_grown_broadleaf", seed=1, age=25, surroundings="wall.toml")
```

Climbing species ([Climbing plants](climbing.md)) hold the blocking occluders, analytic
or voxel masks, whatever their growth mode:

```python
wall = {"shape": "box", "min": [-3.0, 0.0, -0.42], "max": [3.0, 4.0, -0.12], "shade": 0.0}
ivy = arbrume.generate("ivy_like", seed=4, age=16, surroundings={"occluders": [wall]})
vine = arbrume.generate("vine_like", seed=2, age=10, surroundings="examples/climbing/pergola.toml")
looser = arbrume.generate(
    "ivy_like", seed=4, age=16, surroundings={"occluders": [wall]}, **{"climbing.gap": 0.02}
)
```

`surroundings` is a dict with `envelope` (a shape, or `None`), `soft_envelope` (default
`False`; `True` lets shoots and leaves pass the envelope a little, for an uneven crown
edge) and `occluders` (a list), or the path of a surroundings TOML file. A shape dict has a `shape` key (`sphere`,
`ellipsoid`, `box`, `cylinder`, `cone`, `hedge`; [Surroundings](growth.md#surroundings)) and its sizes; an occluder dict adds `blocks`
(default `True`) and `shade` (default 1). The same surroundings given as a dict and as
a file to `arbrume gen --surroundings` give the same plant. A parametric species ignores
them, unless it climbs. In a job dict of `generate_many`, `surroundings` applies to that job. They are
written to the metadata (`tree.metadata["surroundings"]`), except a voxel mask.

**Roots.** A species with a `[roots]` table grows a root system below the ground
([Roots](roots.md)). The `roots` keyword chooses it: `False` removes it, `True` keeps it
or adds the heart habit, a habit name (`"tap"`, `"heart"`, `"plate"`, `"fibrous"`)
replaces it, and a dict is merged into it like any section override. `soil` is the ground
and the resource patches, a dict with the keys of a `--soil` file or its path; the
obstacles of the roots are the blocking occluders of `surroundings`:

```python
tree = arbrume.generate("maple_like_rooted", seed=1, age=40)
plate = arbrume.generate(
    "broadleaf",
    seed=1,
    age=30,
    roots="plate",
    soil={"resources": [{"shape": "sphere", "center": [3, -1, 0], "radius": 1, "richness": 5}]},
    surroundings={"occluders": [{"shape": "sphere", "center": [1.2, -1, 0], "radius": 0.8}]},
)
shoot = arbrume.generate("oak_like_rooted", seed=1, age=40, roots=False)
exposed = arbrume.generate("spruce_like_rooted", seed=1, age=40, **{"roots.exposed": 0.7})
```

Roots are grown by `generate`, `generate_many`, `growth_frames` (each frame with the
roots of its age) and `generate_stand` (each plant in its own frame, without the obstacles
of the stand). Root vertices are below the ground (Y < 0).

**Voxel masks.** Any volume, such as a voxelized mesh, is passed as a voxel mask:

```python
cell, n = 0.1, 40
centers = (np.arange(n) + 0.5) * cell
x, y, z = np.meshgrid(centers - 2.0, centers, centers - 2.0, indexing="ij")
inside = x**2 + (y - 2.0) ** 2 + z**2 < 1.5**2
crown = arbrume.voxel_mask((-2.0, 0.0, -2.0), cell, (n, n, n), inside)
tree = arbrume.generate("envelope_tree", seed=1, surroundings={"envelope": crown})

wall = arbrume.voxel_mask((1.0, 0.0, -3.0), cell, (3, 40, 60), np.ones((3, 40, 60), bool))
tree = arbrume.generate("envelope_tree", seed=1, surroundings={"occluders": [wall]})
shade = {"shape": wall, "blocks": False, "shade": 2.0}
```

`voxel_mask(origin, cell, shape, mask)` builds `shape = (nx, ny, nz)` cubic voxels of
edge `cell` meters, the corner of smallest coordinates at `origin`; voxel `[x, y, z]`
is filled where `mask[x, y, z]` is true (`mask` is anything `numpy.asarray` turns into a
bool array of that shape). The `VoxelMask` it returns (`origin`, `cell`, `shape`,
`filled`, `bounds`, `contains(point)`) stands wherever a shape is expected: as the
`envelope`, as an item of `occluders` (a solid obstacle: blocks, shade 1), or as the
`shape` of an occluder dict that sets `blocks` and `shade`. A shoot outside an
envelope may grow towards it, so a trunk rises into a crown that floats above the
ground; outside a voxel mask the distance is that to its nearest filled voxel, so a
voxel envelope behaves as an analytic one of the same volume.

**Growth frames.** `growth_frames(species, seed=0, age=None, frames=10, **options)`
grows the plant once and meshes it at `frames` ages spread evenly over its growth
(fewer when the plant has fewer cycles, none at age 0), with the options of `generate`,
`surroundings` included. It returns one `Tree` per frame, youngest first;
`tree.max_cycle` is the last growth cycle the frame shows (`None` for a tree of
`generate`):

```python
frames = arbrume.growth_frames("broadleaf", seed=4, age=20, frames=5)
[frame.max_cycle for frame in frames]  # [3, 7, 11, 15, 19]
```

The axes keep the place they have in the grown plant, so a sequence does not jitter.
The last frame is the tree `generate` makes with the same arguments, bit for bit: the
same mesh parts, skeleton and organ sites. A leaf keeps its place in the random leaf
order from one frame to the next, so with `quality` below 1 the frames thin out the
same leaves.

### Water

Aquatic species ([Underwater plants](underwater.md)) grow under water. The `water`
keyword of `generate`, `generate_many` and `growth_frames` is the height of the water
surface above the base of the plant, or a dict with `surface`, `current` (m/s, `[x, y,
z]`), `attenuation` (per meter) and `density` (kg/m³); a `surroundings` dict takes the
same as its `water` key, and `water` replaces it. Land species ignore the water.

```python
kelp = arbrume.generate("kelp_like", seed=3, age=14, water=8.0)
bent = arbrume.generate(
    "kelp_like", seed=3, age=14, water={"surface": 8.0, "current": [0.3, 0.0, 0.0]}
)
lily = arbrume.generate("water_lily_like", seed=1, age=6, surroundings={"water": {"surface": 1.2}})
```

`arbrume.forest` places aquatic species under `placement.water_level`
([Forests](forest.md#aquatic-species)).

### Snow

The `snow` keyword of every generating function bends the branches of the grown plant
([Snow](snow.md)): a number of kg/m², or a dict with `load` and `young_modulus` (Pa).

```python
snowy = arbrume.generate("ascending_spruce_like", seed=2, age=20, snow=5.0)
```

## Guides: painted strokes

The `guides` keyword of `generate`, `generate_many` and `growth_frames` steers a
self-organizing species with crown, limb and erase strokes and freezes
([Brush](brush.md)): a dict with `strokes` and `freezes`, the JSON text of a guides file,
or its path. `tree.guides` reports what each stroke did (`None` without guides):

```python
guides = {
    "strokes": [
        {"kind": "limb", "points": [[0, 3, 0], [2, 4, 0.8], [5, 5.5, 0]], "radius": 0.4},
        {"kind": "crown", "points": [[5, 8, 0], [8, 8.5, 0]], "radius": 1.5, "reach": 6.0},
    ]
}
tree = arbrume.generate("open_grown_broadleaf", seed=3, age=20, guides=guides)
tree.guides["strokes"][0]["claimed"]  # True: a branch took the limb
tree.guides["strokes"][0]["mean_distance"]  # meters from its nodes to the stroke
```

The same guides as a dict, as text or as a file, and given to
`arbrume gen --guides`, give the same plant. They are written to the metadata
(`tree.metadata["guides"]`) when there are some. Empty guides, a parametric species or a
stand (`generate_stand`, which does not take them) leave the plant unguided.

## Arrays without copies

| Object | Array | Shape | dtype |
|---|---|---|---|
| `MeshPart` | `vertices`, `normals` | `(n, 3)` | float32 |
| | `uvs` | `(n, 2)` | float32 |
| | `colors` (linear RGBA) | `(n, 4)` | float32 |
| | `indices` (triangles) | `(m, 3)` | uint32 |
| `Skeleton` | `positions` | `(k, 3)` | float32 |
| | `radii` | `(k,)` | float32 |
| | `parents` (-1 for a root) | `(k,)` | int32 |
| | `orders`, `births`, `chains`, `shed` | `(k,)` | uint8, uint16, int32, bool |
| `Organs` | `nodes`, `kinds` | `(s,)` | int32, uint8 |
| | `directions`, `normals` | `(s, 3)` | float32 |
| | `scales`, `births` | `(s,)` | float32, uint16 |

An organ `scale` of 0 marks a leaf left out because it did not fit the surroundings
([Leaves](growth.md#surroundings)); it is not meshed.

`normals`, `uvs` and `colors` have either one row per vertex or none. The arrays are
read-only views of the Rust buffers: each property returns a new `ndarray` over the
same memory (`np.shares_memory(part.vertices, part.vertices)` is true), whose `base` is
a `memoryview` of an `arbrume.Buffer`. They stay valid after the `Tree` object is
deleted, since every view holds a reference to the data. Use `array.copy()` for a
writable copy.

The bridge is the Python buffer protocol, which is part of the stable ABI since Python
3.11: the extension implements `bf_getbuffer`, and `numpy.asarray` wraps the buffer
without copying. The `numpy` Rust crate was not used because it needs the full,
version-specific C API. `part.buffer("vertices")` returns the raw `Buffer`, usable as
`memoryview(...)` without NumPy.

## Fitting to a skeleton

`arbrume.distance(a, b, *, min_radius=0.0, step=None, smooth=0, up="y")` compares two
tree skeletons and returns the terms of the distance as a dict; `arbrume.fit(target,
species, **settings)` fits the parameters of `species` to `target` and returns the fitted
species file (`toml`), the fitted `age`, `scale` and `factors`, and the `report`. A
skeleton is a `Tree`, a path (`.ann.npz`, `.glb`, `.csv`, `.json`) or a dict of
`position`, `radius` and `parent` arrays. Settings, method and file formats are those of
`arbrume fit` ([Parameter fitting](fitting.md)); both run without the GIL, and `fit`
gives the same result whatever `threads`.

```python
result = arbrume.fit("scan.csv", "oak_like", up="z", min_radius=0.02, checkpoint="oak.json")
tree = arbrume.generate(result["toml"], seed=1, age=result["age"], scale=result["scale"])
arbrume.distance("scan.csv", tree, up="z", min_radius=0.02)["total"]
```

## Fitting to an image

`arbrume.fit_image(mask, species=None, **settings)` fits a species to the mask of one
plant in a photograph: it screens `species` (every preset but the rooted copies by
default, or a preset name, a species file, TOML text or a list of them), fits the `top`
closest and returns the best: `toml`, `species` (its base), `age`, `scale`, `leaves`,
`factors`, `report`, `ranking`, `fits` and `sheet` (PNG bytes to check the fit by eye).
`mask` is a path to a PNG or a 2D array of coverages, with an optional `wood` array
(arrays only: a PNG carries its own labels, and `wood` with a path is an error). `species`
is one base or a list or tuple of them; bases that share a label get a numbered one.
Settings and method are those of `arbrume fit-image`
([Fitting to an image](image-fitting.md)); the call runs without the GIL and gives the
same result whatever `threads`.

```python
result = arbrume.fit_image("oak_mask.png", height=14.0)
tree = arbrume.generate(result["toml"], seed=1, age=result["age"], scale=result["scale"])
```

## Species packs

Species of packs ([Species packs](packs.md)) are named `"pack_id/name"`, which
`generate` and `generate_many` accept wherever they accept a preset name. They are found
among the packs given to `load_pack` in this process, then among the installed packs of
the pack directory (`ARBRUME_PACKS_DIR`, or the user data directory).

```python
# a pack directory or a .arbpack file, kept for this process
pack = arbrume.load_pack("my_trees")
ids = [s["id"] for s in pack["species"]]  # ['my_trees/field_oak', ...]
tree = arbrume.generate("my_trees/field_oak", seed=1, textures=True)

# validated, then installed into arbrume.packs_dir()
arbrume.install_pack("my_trees-0.1.0.arbpack")
installed = arbrume.packs()
arbrume.remove_pack("my_trees")
```

A pack is described by a dict: `id`, `name`, `version`, `authors`, `description`,
`content_licence`, `licence_file`, `min_schema_version`, `path`, `archive` and `species`,
a list of dicts with `id`, `name`, `display_name`, `category`, `thumbnail` (a file path or
`None`) and `preview`. `load_pack` checks the structure of a pack (allowed files, hashes,
`pack.toml`); `install_pack` validates it fully, species grown included, and raises
`ValueError` listing every error. A missing pack or species raises `FileNotFoundError`.
Image textures of a pack are used with `textures=True`. The texture paths of a species
file given by path are relative to its directory.

## Blender

The Blender extension will build meshes from these arrays with `foreach_set`, which
reads any buffer of the right type directly, so the data goes from Rust to Blender with
no Python loop and no intermediate list:

```python
import bpy
import numpy as np

part = tree.parts[0]
mesh = bpy.data.meshes.new(part.material["name"])
mesh.vertices.add(part.vertex_count)
mesh.vertices.foreach_set("co", part.vertices.ravel())
loops = part.indices.ravel()
mesh.loops.add(len(loops))
mesh.loops.foreach_set("vertex_index", loops.astype(np.int32))
mesh.polygons.add(part.triangle_count)
mesh.polygons.foreach_set("loop_start", np.arange(0, len(loops), 3, dtype=np.int32))
mesh.update()
uv = mesh.uv_layers.new()
uv.data.foreach_set("uv", part.uvs[loops].ravel())
```

Arbrume coordinates are Y up (glTF); Blender is Z up, so the extension rotates the
object by 90 degrees about X (or swaps the axes in NumPy). `ravel()` of a C-contiguous
array is a view, not a copy; `astype(np.int32)` and the per-loop UV gather do copy,
because Blender wants `int32` indices and per-loop UVs.

### An ecosystem in Blender

This script simulates 100 years of the example species over 200 m of hills, builds the
terrain mesh, and puts one instance of a species prototype (a cone 1 m tall, coloured
with the species `color`) on every tree with geometry nodes, scaled to the tree height
and turned by its yaw. Each tree is a point of one mesh carrying `species`, `height`
and `yaw` attributes, so there is one object whatever the number of trees. Replace the
cones with any objects 1 m tall, such as the levels of `eco.grow()`, to get real trees.

```python
import bpy
import numpy as np

import arbrume

eco = arbrume.Ecosystem("example", 200.0)  # the graphics card when there is one
wm = bpy.context.window_manager
wm.progress_begin(0, 100)
for step in range(10):  # 100 years, in steps: room for a progress bar or a stop
    eco.simulate(10)
    wm.progress_update(10 * (step + 1))
wm.progress_end()
trees = eco.trees(min_height=2.0)


def z_up(points):
    """Arbrume (x, y up, z) to Blender (x, -z, y up)."""
    return np.stack([points[:, 0], -points[:, 2], points[:, 1]], axis=1).astype(np.float32)


# The terrain, one vertex per height sample.
terrain = eco.terrain
heights = terrain["heights"]
rows, columns = heights.shape
(x0, z0), (sx, sz) = terrain["origin"], terrain["size"]
xs, zs = np.meshgrid(np.linspace(x0, x0 + sx, columns), np.linspace(z0, z0 + sz, rows))
ground = bpy.data.meshes.new("terrain")
ground.from_pydata(
    z_up(np.stack([xs.ravel(), heights.ravel(), zs.ravel()], axis=1)).tolist(),
    [],
    [
        (r * columns + c, r * columns + c + 1, (r + 1) * columns + c + 1, (r + 1) * columns + c)
        for r in range(rows - 1)
        for c in range(columns - 1)
    ],
)
bpy.context.scene.collection.objects.link(bpy.data.objects.new("terrain", ground))

# One prototype per species, 1 m tall with its base at the origin, in a collection that
# is not in the scene. Instance on Points picks them by name order, hence the prefix.
library = bpy.data.collections.new("ecosystem_species")
for s, species in enumerate(eco.species):
    bpy.ops.mesh.primitive_cone_add(radius1=0.15, depth=1.0, location=(0.0, 0.0, 0.5))
    cone = bpy.context.object
    cone.data.transform(cone.matrix_world)
    cone.location = (0.0, 0.0, 0.0)
    cone.name = f"{s:02d}_{species['species']}"
    for collection in cone.users_collection:
        collection.objects.unlink(cone)
    library.objects.link(cone)
    material = bpy.data.materials.new(species["name"])
    rgb = [int(species["color"][i : i + 2], 16) / 255.0 for i in (1, 3, 5)]
    material.diffuse_color = (*rgb, 1.0)
    cone.data.materials.append(material)

# One point per tree, carrying its species, height and turn.
points = bpy.data.meshes.new("ecosystem_trees")
points.vertices.add(len(trees))
points.vertices.foreach_set("co", z_up(trees.positions).ravel())
for name, kind, values in (
    ("species", "INT", trees.species.astype(np.int32)),
    ("height", "FLOAT", trees.heights),
    ("yaw", "FLOAT", trees.yaws),
):
    points.attributes.new(name, kind, "POINT").data.foreach_set("value", values)
forest = bpy.data.objects.new("ecosystem", points)
bpy.context.scene.collection.objects.link(forest)

# Geometry nodes: an instance of the species prototype on every point.
group = bpy.data.node_groups.new("ecosystem_instances", "GeometryNodeTree")
group.interface.new_socket("Geometry", in_out="INPUT", socket_type="NodeSocketGeometry")
group.interface.new_socket("Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry")
nodes, link = group.nodes, group.links.new


def attribute(name, kind):
    node = nodes.new("GeometryNodeInputNamedAttribute")
    node.data_type = kind
    node.inputs["Name"].default_value = name
    return node.outputs["Attribute"]


info = nodes.new("GeometryNodeCollectionInfo")
info.inputs["Collection"].default_value = library
info.inputs["Separate Children"].default_value = True
info.inputs["Reset Children"].default_value = True
place = nodes.new("GeometryNodeInstanceOnPoints")
place.inputs["Pick Instance"].default_value = True
turn = nodes.new("ShaderNodeCombineXYZ")
link(attribute("yaw", "FLOAT"), turn.inputs["Z"])
link(nodes.new("NodeGroupInput").outputs[0], place.inputs["Points"])
link(info.outputs[0], place.inputs["Instance"])
link(attribute("species", "INT"), place.inputs["Instance Index"])
link(turn.outputs[0], place.inputs["Rotation"])
link(attribute("height", "FLOAT"), place.inputs["Scale"])
link(place.outputs[0], nodes.new("NodeGroupOutput").inputs[0])
forest.modifiers.new("trees", "NODES").node_group = group
```

Run in background Blender 5.3 (Python 3.13) with the Windows wheel, it placed 7,647
instances, one per tree of 2 m and more, coloured by species on the terrain, with the
yaw of `instances.bin`: the Blender CI job (`blender/tests/test_ecosystem_logic.py`)
checks these positions and turns against the instance table the ecosystem writes. The
script was not run on Blender 4.2.
