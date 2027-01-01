# Levels of detail

A plant is drawn at many screen sizes. Arbrume gives it a chain of levels: a few meshes
built from the same plant graph, each within a triangle budget, and a billboard for the
distance. This page describes how the levels are made, the options and their defaults,
what was looked at to choose them, and what they cost. [Wind](wind.md) describes the wind
data every level can carry.

```rust
use arbrume_gen::{BillboardOptions, GenParams, Generator, LodSettings, preset};

let species = preset("broadleaf").unwrap();
let mut generator = Generator::new();
let plant = generator.generate(&species, &GenParams::new(7, 20))?;
let settings = LodSettings {
    billboard: Some(BillboardOptions::default()),
    wind: true,
    ..LodSettings::default()
};
for level in generator.lod_chain(&plant, &species, &settings)? {
    println!("{:?}: {} triangles, up to {:.0} px", level.kind, level.triangles, level.max_screen_height);
}
```

From the command line, `arbrume gen --lods 3 --billboard --wind` writes the chain
([Command line](cli.md)).

| Entry point | Use |
|---|---|
| `Mesher::lod_chain(graph, species, base, &LodOptions)` (`arbrume-mesh`) | plans the mesh levels: options, counts, budget and screen size of each; builds nothing |
| `arbrume_mesh::lod::level_options(base, quality, lod, caps)` | the mesh options of one quality |
| `Generator::lod_chain(&plant, species, &LodSettings)` (`arbrume-gen`) | meshes every level and bakes the billboard; returns `LodMesh` values |
| `bake_billboard(mesh, &BillboardOptions)` (`arbrume-lod`) | the billboard part of any mesh |
| `write_glb_levels(&[GlbLevel], options, &ExportOptions, out)` (`arbrume-export`) | all levels in one `.glb` |

## Mesh levels

Detail is removed from the graph, never by decimating a mesh. A level is the mesh of the
graph with the options of one quality `q` in `(0, 1]`, level 0 being the base options
unchanged (`q = 1`):

- **Tolerance** `e = e0 / q^2`: fewer rings and sides on every axis and fewer segments on
  every leaf blade ([Meshing](mesh.md)). Sides, rings and blade segments drop roughly in
  proportion to `q`.
- **Radius cut**: an axis whose base radius is below `radius_factor * e` is dropped with
  everything it bears, provided that nothing it bears reaches farther than
  `reach_factor * e` from its base (`MeshOptions::max_drop_reach`). Its leaves are
  reattached to the nearest point of its nearest kept ancestor, on the surface of that
  axis (`OrphanLeaves::Reattach`), so no leaf floats, and the reach limit bounds how far a
  leaf moves, which keeps the outline of the crown. The cut never reaches half the base
  radius of the thinnest root axis, so a level keeps its trunk. Under the quality at which
  no more leaves can be left out (below), no larger axis is dropped either: the few leaves
  or twigs that stay need the branches that hold them out.
- **Leaf prefix**: the leaf buffer keeps its first fraction `q` of leaves, each enlarged
  so that the total leaf area is preserved. Leaves are stored in a random order that
  depends only on the seed and the organ index, so the leaves of a level are exactly the
  first leaves of every level above (the stochastic simplification of Cook et al. 2007,
  used for foliage by Livny et al. 2011 and Pirk et al. 2012). An enlarged leaf or twig is
  at most 35 % of the size of the plant long (the geometric mean of its height and
  width), or 15 % longer than it was when it already was that long, as a blade of grass is.
  A single leaf that would grow longer is widened instead, by at most 15 % of the size of
  the plant; when that does not make up the area, the level keeps more leaves. A twig is
  measured with all its leaves: those of a thinned twig, enlarged in turn, may reach a
  little farther. In a growth frame the size is that of the plant at that age. The two
  shares were chosen by eye on the presets.
- **Twig templates**: a twig keeps `max(1, round(q^twig_exponent n))` of its `n` leaves,
  spread along its stem and enlarged by `sqrt(n / kept)` (`MeshOptions::twig_leaf_fraction`).
  The twigs of a bare plant (`foliage.bare`) keep all their side shoots.
- **Flowers** get fewer petals, then fewer flowers, then one body for a whole inflorescence
  ([Flowers](flowers.md#level-of-detail)).

**Budgets.** Level 0 has the triangles of the base options; level `k` has the budget
`triangle_ratio^k` times that. Its quality is searched with the planning pass of the
mesher (`Mesher::counts`), which builds no buffer: starting from the quality the ratio
predicts, the quality is multiplied by the square root of the budget over the count,
times 0.97 so that it lands below, at most six times; the largest count within the budget
and within the count of the level above is kept. When none of the qualities tried fits,
the level misses its budget: it is the lightest mesh found, which can be that of the level
above, but never a heavier one. Grasses, herbs and small shrubs get there after
one to three levels, since their few leaves cannot be enlarged much. Conifers do too,
sooner when young: `spruce_like` misses the budget of the third level at age 12 (1.8 times
the triangles) and 15 (1.2 times), and `conifer` at age 10 (1.2 times); a middle-aged
`spruce_like` misses that of the fourth, and `conifer`, `cypress_like` and the climbers that
of the fifth.

**Screen size.** A level stays faithful while its tolerance projects to at most
`pixel_error` pixels. For a plant of height `h` and a level of tolerance `e`, that is
while the plant spans at most `pixel_error * h / e` pixels of screen height:
`LodLevel::max_screen_height`, written to the metadata of each level as
`max_screen_height`. Switch from level `k - 1` to level `k` below the hint of level `k`.
The hint is geometric: the thinning of the leaves follows the same quality but is not
measured separately.

### `LodOptions`

| Field | Default | Meaning |
|---|---|---|
| `levels` | 3 | mesh levels, level 0 included |
| `triangle_ratio` | 0.3 | budget of a level over the budget of the level above |
| `radius_factor` | 1 | axes thinner than this many tolerances may be dropped |
| `reach_factor` | 10 | ... if what they bear stays within this many tolerances of their base |
| `twig_exponent` | 0.5 | a twig keeps the fraction `q^twig_exponent` of its leaves |
| `pixel_error` | 1 | projected tolerance of the screen-size hint, in pixels |

The defaults were chosen by eye on the contact sheets described below; they are starting
points, not measured optima. A first version without the reach limit dropped whole limbs
at level 2 and gathered their leaves along the trunk, which turned crowns into columns;
the limit keeps the crown outline at the cost of a little more bark.

## Hollow plants

Nobody sees the inside of a clipped hedge. `arbrume_lod::hollow` (`LodSettings::hollow`,
`arbrume gen --hollow`) takes a finished mesh and leaves out what no viewer outside can see:

1. **Core.** The foliage is voxelized, gaps up to `gap` wide are closed, and the volume that
   cannot be reached from outside, shrunk by `depth` (to within a voxel), becomes one closed opaque surface (surface
   nets, Gibson 1998). It is inside the plant by construction, like the inner occluders of
   Silvennoinen et al. (2014). Its colour is the mean colour of the leaves times the share of
   light the foliage lets through to it.
2. **Visibility.** The plant and its core are drawn from `views` directions around, down to
   `lowest_deg`. A leaf, a flower or a piece of bark that shows in fewer than `glimpse` samples
   over all of them is left out. Gasch et al. (2020) order leaves by what viewpoints around
   see, and find that foliage empties from the inside out.

The core is a `Bark` part whose material is named `core` (`MeshPart::is_core`). It sways with the
first stem only, and a game can use it as the collision body of the hedge.

| Plant, level 0 | Whole | Hollow | Of which core | Mean difference |
|---|---|---|---|---|
| `osmanthus_like`, dome of `examples/hedges/dome.toml`, age 30 | 2.07 M | 0.74 M | 24 k | 0.6 to 0.9 % of white |
| `cedar_hedge`, 1.2 m of hedge 1.8 m high, age 14 | 1.26 M | 0.37 M | 1 k | under 0.1 % |

The difference is over the pixels of the plant, from four cameras, two of them close
(`examples/hollow_look.rs` of `arbrume-lod`). It takes about 5 s on 8 cores.

| `HollowOptions` | Default | Meaning |
|---|---|---|
| `core` | true | add the core |
| `depth` | 0.3 | meters from the surface of the foliage to the core; at 0.15 it shows between the leaves of `osmanthus_like` |
| `gap` | 0.2 | widest gap between leaves that counts as closed, in meters |
| `cell` | 0.08 | size of a voxel, in meters |
| `views` | 96 | directions the plant is seen from |
| `lowest_deg` | -30 | lowest direction, in degrees above the horizon |
| `pixel` | 0.005 | size of a sample, in meters; at most 2048 samples a side |
| `glimpse` | 30 | fewest samples to stay; at 100 flowers go missing |

Use it for crowns closed by their leaves. In an open tree the core would show through the
openings, and a viewer among the branches would see that they are missing. The leaves that stay
are not enlarged, a hollow level is lighter than its budget, and leaf instances and annotations
are not available for it.

## Billboards

The last level stands for the whole plant with a few textured quads, baked by
`arbrume-lod` with the CPU rasterizer. Two ways to choose the planes:

- **Billboard clouds** (`BillboardMethod::Cloud`, the default): Décoret et al. (2003)
  choose planes greedily in a discretized plane space, each plane standing for the faces
  within a distance `epsilon` of it. Fuhrmann et al. (2005) adapted them to trees, and we
  take three of their changes: wood (the bark part) and foliage are simplified separately,
  a face counts for a plane by its area times the cosine between their normals, and planes
  near horizontal are penalized (no penalty up to an elevation of the plane normal of 50
  degrees, then linearly up to 60 % for a horizontal plane, their typical values). Plane
  normals come from a Fibonacci lattice of 192 directions over a hemisphere, offsets are
  binned in steps of `epsilon / 2`; the bin refinement, plane tweaking and vertex welding
  of the papers are left out. A plane draws every face valid for it; a face valid for none
  is drawn on the nearest plane of its group, so nothing is lost.
- **Crossed quads** (`BillboardMethod::Cross`): `cross_planes` vertical planes through the
  vertical axis of the plant, each showing the whole plant, and optionally a horizontal
  one: the impostor of most engines.

**Atlas.** Each plane gets a rectangle of one square atlas covering the projection of its
faces, at one texel density for the whole atlas: the largest at which the rectangles,
packed in shelves, fit. Each rectangle is rendered orthographically along the plane
normal, drawing only the faces of the plane. Two PNG textures are embedded:

- base colour: albedo in sRGB and coverage in alpha, the material being alpha-masked at
  `alpha_cutoff` (0.3, the threshold Fuhrmann et al. give for their coverage);
- normal: tangent-space normal (glTF convention), and in alpha the height of the surface
  above its plane, `0.5 + 0.5 h / depth_range` (`Billboard::depth_range`).

Covered texels are spread into their empty neighbours over four texels, so filtering and
mipmaps do not bleed the empty colour into the edges. The quads carry tangents, so readers
need not generate a tangent space. With `bake_occlusion` the sky occlusion of the whole
plant is multiplied into the albedo; it is off by default because renderers then darken
the sunlit side twice (it looked too dark next to the meshes on the contact sheets).
`Billboard::max_screen_height` is the plant height times the texel density: above it the
atlas is magnified and a mesh level should be drawn.

**Which method.** On the contact sheets the clouds keep more of the volume of a crown and
read well from the side and from 35 degrees above; the crossed quads show their seam where
two planes meet and look flat from above. Clouds are the default. Their weak cases: sparse
crowns (an oak-like tree with few, large leaves loses leaves in the planes) and planes seen
nearly edge on from above, which smear. The crossed quads remain an option for very sparse
plants and for engines that want a fixed, small plane count (6 triangles against 24 to 32).
A path tracer needs enough transparency bounces for the overlapping planes of a cloud
(Blender Cycles shows black where its default of 8 is exceeded).

## Octahedral impostors

`bake_impostor` (`arbrume-lod`, `LodSettings::impostor`, `--impostor`) adds a last level
that changes with the view direction: one quad whose texture holds `frames x frames`
orthographic views of level 0 over the upper hemisphere, laid out on a hemi-octahedral
grid (Brucks 2018). Grid point `(u, v)` of `[-1, 1]^2` looks along
`d = normalize(x, 1 - |x| - |z|, z)` with `x = (u + v) / 2`, `z = (u - v) / 2`: the
corners are the four horizontal views along +X, +Z, -X, -Z and the centre looks straight
down. Each frame frames the bounding sphere of the plant (`center`, `radius`), its right
axis `Y x d` and up axis `d x right`. Two PNG textures are embedded, as for billboards:
albedo with coverage in alpha, and the normal in the plant frame with the height above
the frame plane, `0.5 + 0.5 h / radius`, in alpha. The normal is the mean of the unit
normals of the covered samples, not renormalized: its length measures their spread, and a
hemisphere light, linear in the normal, stays exact for the texel (far-field lighting
depends on the spread of normals: Zhou et al. 2025, Wu et al. 2025).

A runtime draws the quad facing the camera, finds the three frames nearest the view
direction on the grid and blends them by their barycentric weights, each sampled where
the ray meets that frame's plane. `tools/ecosystem_viewer/lods.js` has a three.js shader
that does this: each frame is sampled one parallax step away, where the view ray meets the
height stored under the first sample (Brucks 2018; Bruneton and Neyret 2012 take two
steps); each frame is tested against the cutoff, a dithered threshold on the blended
coverage decides whether the pixel is drawn, and the colours of the frames that pass are
blended. The blended normal is used as it is, not renormalized.

**Coverage.** A frame is shaded at `supersampling^2` samples per texel, so a thin crown
has many partly covered texels; tested against the cutoff they would lose most of the
crown. The coverage of each texel is dithered: the texel becomes opaque where its coverage
exceeds a threshold of interleaved gradient noise, empty elsewhere. Every texel then
passes with probability equal to its coverage, whatever its colour, so the alpha-weighted
colour of the frame is kept. Scaling the alpha before a threshold instead keeps the most
covered texels, the solid limbs of a conifer rather than its sparse needles: pine and fir
impostors came out browner than the plant. Van Antwerpen et al. (2026) dither the opacity
of far foliage for the same reason. The mipmaps of the atlas must be built the same way,
averaging and dithering each level, rather than scaling its alpha (Castaño 2010), which
brings the bias back; the forest files carry them ready-made ([Mipmaps](#mipmaps)).

Measured with `tools/ecosystem_viewer/probe.html` against level 0 rendered at four times
the resolution without mipmaps, on the pine, fir, beech and oak variants of the 2 km
Pyrenees scene ([Ecosystems](ecosystem.md)), the impostors cover 0.85 to 1.28 times its
pixels from 50 to 400 m, and their unlit colour is within 2 of 255 of it per channel at
50 m, where the reference resolves the branches, and within 5 at 400 m. The price is
grain: in a still frame the edge of a crown is a dither of isolated texels. Dithering
stays the default on purpose: temporal antialiasing averages the grain away over a few
frames, and colour and coverage stay exact. The viewer has it
([Ecosystems](ecosystem.md#viewing-the-output)): the shader moves its dither on every
sample, so that the mean of 32 still frames is the coverage.

Without a shader the level still draws: the quad is a vertical plane facing +Z whose UVs
are the +Z frame, a single billboard. `max_screen_height` is the plant height times
`frame_size / (2 radius)`, the frame magnification limit. The `extras` of the level carry
`lod_kind: "impostor"` and `impostor: {layout: "hemi-octahedral", frames, frame_size,
center, radius}`.

### Mipmaps

A renderer that builds the mipmaps of an alpha-tested texture by plain averaging thins
far crowns out: the alpha of small leaves falls under the cutoff (broadleaf crowns kept
40 % of their pixels at 150 m). The variant files of `arbrume forest` and `arbrume
ecosystem --grow` carry the whole mip chain of each alpha-masked base colour texture, built
at export by `arbrume_texture::mips` (`GlbLevel::base_color_mips` in `arbrume-export`):

- the leaf cards of the mesh levels and the planes of billboards keep their coverage
  (`MipAlpha::Coverage`, Castaño 2010): the alpha of each level is scaled so that the share
  of texels passing the cutoff stays that of level 0, each level averaging the scaled
  level above as NVTT does;
- the impostor atlas is dithered per level (`MipAlpha::Dither`): a texel is opaque where
  the mean coverage of its block in level 0 exceeds interleaved gradient noise, so every
  level keeps the coverage and the alpha-weighted colour; levels halve aligned blocks and
  bleeding stays inside each frame, so frames stay apart down to one texel per frame;
- colour is averaged in linear light weighted by alpha, and each empty texel takes the
  mean colour of its filled neighbours, four times outwards, so bilinear filtering does
  not pull dark colour into the edges.

The texture must be square with a power-of-two side, and the frame of an impostor atlas
a power of two, so that each level halves whole blocks; the export fails otherwise.
The chain is a KTX 2.0 file (`VK_FORMAT_R8G8B8A8_SRGB`, every level down to one texel,
each compressed with Zstandard, supercompression scheme 2) stored in a buffer view of
the binary chunk; the material `extras` point to it as
`base_color_mips: {bufferView, mimeType: "image/ktx2"}`. glTF readers ignore it and keep the PNG; three.js loads it with `KTX2Loader` (`lods.js` does), which
decodes the Zstandard levels. On the 2 km scene of [Ecosystems](ecosystem.md) the 124
variant files grow from 961 MB to 1.05 GB (1.55 GB with uncompressed levels), and writing
them takes 1.8 to 1.9 s, in parallel, against 0.7 s one after the other without the
chains.

### `ImpostorOptions`

| Field | Default | Meaning |
|---|---|---|
| `frames` | 8 | frames per side of the grid |
| `frame_size` | 128 | texels per side of a frame |
| `supersampling` | 3 | samples per texel side |
| `alpha_cutoff` | 0.5 | alpha-test threshold of the material |

### `BillboardOptions`

| Field | Default | Meaning |
|---|---|---|
| `method` | `Cloud` | `Cloud` or `Cross` |
| `atlas_size` | 1024 | side of the atlas in texels |
| `supersampling` | 3 | samples per texel along each axis when baking |
| `alpha_cutoff` | 0.3 | alpha cutoff of the material |
| `bake_occlusion` | false | multiply the sky occlusion into the albedo |
| `epsilon` | 0.1 | cloud: largest face-to-plane distance, as a fraction of the bounding-sphere radius (6.5 % to 12.5 % in Fuhrmann et al.) |
| `max_planes` | 16 | cloud: most planes |
| `max_wood_planes` | 4 | cloud: most planes for the wood |
| `directions` | 192 | cloud: candidate plane normals |
| `horizontal_penalty` | 0.6 | cloud: penalty of a horizontal plane |
| `penalty_cutoff_deg` | 50 | cloud: elevation of the normal where the penalty starts |
| `max_faces` | 60000 | cloud: faces used to choose planes, a larger mesh being sampled with a stride |
| `cross_planes` | 3 | cross: vertical planes |
| `cross_horizontal` | false | cross: add a horizontal plane |

`LodSettings::billboard_source` (default 1) is the mesh level the billboard is baked
from: level 1 looks the same at billboard distances and costs a third of level 0 to
rasterize.

## In files

With `--lods N`, `--billboard` or `--wind`, `arbrume gen` writes one file per level,
`<name>_lod<k>.glb`, the billboard last; with `--lod-file`, one file whose root node has a
child per level, `<name>_LOD0`, `<name>_LOD1`, ... Each file or level node records
`lod`, `lod_kind` (`mesh`, `billboard` or `impostor`), `lod_budget`, `lod_triangles`,
`max_screen_height` and `quality` in its `extras`. `MSFT_lod` is not written: the
importers we tried do not keep it ([Wind](wind.md#gltf-carriage-trial) has the trial).
With `--instance-leaves` (and `--lod-file`) the leaves of each mesh level are written as
GPU instances of their few templates (`EXT_mesh_gpu_instancing`): the file of an
`excurrent_conifer` of age 15 with three mesh levels and a billboard goes from 7.9 MB to
3.0 MB, a `broadleaf` of age 20 from 9.4 MB to 3.8 MB. The colour of each leaf, its wind
data and the flutter of its vertices are then lost ([Wind](wind.md)).
The leaves of guests (mistletoe, witches' brooms) are not instanced: they stay in the mesh
of each level.

## In forests

A forest draws each species from a few variants, and every variant carries the whole
chain: `arbrume forest` writes one file per variant with its levels as child nodes, and
one instanced file with a group node per level, `<forest>_LOD<i>`, whose nodes instance
the level-`i` mesh of each variant at every tree of that variant
(`EXT_mesh_gpu_instancing`). Choosing the level of each tree by its screen height
(`max_screen_height` of the level, in the `extras` and the manifest, times the scale of
the tree) is the engine's job; the instanced file holds every level so that it can.
In Blender the forest operator draws one level in the viewport and level 0 in renders.
See [Forests](forest.md).

## Looking at the levels

```
cargo run --release -p arbrume-lod --example lod_sheet -- sheet.png 256 broadleaf:20 pine_like:30
cargo run --release -p arbrume-lod --example lod_sheet -- sheet.png 128@75,35 shrub:8
```

renders one row per plant: the mesh levels, the billboard cloud and the crossed quads,
each framed like level 0 at `SIZE` pixels, from azimuth and elevation `AZ,EL` (20 and 12
degrees by default), and prints the triangles, hints and times of each level.

## Performance

Measured on one 16-thread Windows desktop with the release build, one plant at a time on
one thread (a record of one machine, not a target). Planning is the search of the three
mesh levels; meshing is the sum over the levels, wind data included; the billboards are
baked from level 1 into a 1024-texel atlas with 3x3 supersampling.

Rows of presets other than the palm, the willow, the acacia, the cypress, the bamboo, the sapling, the
excurrent conifer and the herbs date from sparser presets: those plants now have 1.5 to 3 times the nodes and
two to four times the triangles (the oak at this age, about 1.4 times).

| Plant | Level 0 triangles | Levels 1, 2 | Planning | Meshing | Cloud | Cross |
|---|---|---|---|---|---|---|
| `broadleaf` 20 | 58 233 | 16 987, 5 173 | 0.8 ms | 1.8 ms | 230 ms (32 tris) | 167 ms |
| `oak_like` 30 | 46 311 | 13 391, 4 029 | 0.8 ms | 1.1 ms | 166 ms (24 tris) | 148 ms |
| `excurrent_conifer` 25 | 148 707 | 43 546, 12 650 | 2.0 ms | 5.4 ms | 360 ms (32 tris) | 207 ms |
| `pine_like` 30 | 239 690 | 70 772, 21 068 | 3.5 ms | 7.4 ms | 511 ms (32 tris) | 214 ms |
| `open_grown_broadleaf` 25 | 525 373 | 154 661, 45 769 | 5.2 ms | 13.8 ms | 518 ms (32 tris) | 332 ms |
| `birch_like` 25 | 126 102 | 34 091, 10 581 | 1.2 ms | 3.1 ms | 293 ms (26 tris) | 193 ms |
| `shrub` 8 | 73 676 | 21 129, 6 549 | 1.0 ms | 2.0 ms | 304 ms (32 tris) | 220 ms |

The mesh levels cost a few times the meshing of level 0. The billboard dominates: the
atlas is shaded at 9 samples per texel and the source mesh is rasterized once per plane.
A smaller atlas or less supersampling divides the time accordingly; the bake runs on one
thread and a batch runs plants in parallel.

## Limits

- The screen-size hints are geometric estimates and do not account for the enlarged
  leaves; the switch distances should be checked in the target engine.
- Leaves of dropped axes move to the nearest point of the kept axis within eight
  internodes of where their lineage grows from it; a dropped axis with leaves far along
  it moves them by up to `reach_factor` tolerances.
- Billboard clouds miss the bin refinement of Décoret et al., so planes are those of the
  bin centres; sparse crowns and planes seen edge on are their weak cases.
- Only the forest variant files carry baked mipmaps ([Mipmaps](#mipmaps)); for the files
  of `arbrume gen`, renderers should build coverage-preserving mipmaps (Castaño 2010),
  as `tools/ecosystem_viewer/lods.js` does when a file has none, or use the "preserve
  coverage" option of their texture import. Coverage scaling cannot match the share of
  level 0 once a texel is larger than a leaf: all texels then pass or fail together.
- Dithered coverage makes impostor silhouettes grainy in still frames without temporal
  antialiasing.
- At 400 m conifer impostors stay a few levels redder than the reference, which then
  misses the thinnest branches itself.
- Impostors cover the upper hemisphere only; views from below use the horizontal frames.
