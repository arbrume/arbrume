# The forest floor

`arbrume-floor` makes the things of a forest that do not grow by the growth cycle: rocks,
stumps, fallen trunks, the moss on them, and mushrooms. Each comes from a parameter struct
and is returned as levels of detail of the same type as those of a plant
([Levels of detail](lod.md)): three meshes, then an octahedral impostor.

```sh
arbrume floor rock kind=block size=0.8 moss=0.5 --count 4 --out rocks --sheet rocks.png
arbrume floor stump radius=0.3 top=snapped decay=0.6 fungi=0.5 --species oak_like --out out
arbrume floor log length=7 root_plate=true --species spruce_like --out out
arbrume floor mushrooms kind=fly_agaric --count 3 --sheet agarics.png
arbrume floor brackets kind=turkey_tail count=30 trunk=0.15 --out out
```

```rust
use arbrume_floor::{Floor, LogParams};

let floor = Floor::new(); // keeps the textures it has made
let params = LogParams { radius: 0.3, decay: 0.6, ..LogParams::default() };
let levels = floor.log(&species, &params)?; // Vec<LodMesh>
let axis = params.axis(16); // points and radii along the trunk
```

`rock`, `stump`, `log`, `mushrooms` and `brackets` make the default levels; the same names
with `_with` take `Levels`: the triangles of each mesh level and the impostor, or none
(`Levels::new(&[4000, 800]).meshes_only()`). Every struct can be read with serde, has
defaults for every field, and is checked: a value out of its range is an error that names
the field. Lengths are in meters, Y is up and the ground is at `y = 0`. What stands on the
ground reaches below it, so that it can be set on a slope.

Colours, proportions and the numbers in this page are chosen by eye, not measured. Nothing
is downloaded: every texture is synthesized, except an image that a species names for its
bark.

## Rocks

| Field | Default | Range | Meaning |
|---|---|---|---|
| `kind` | `boulder` | `boulder`, `block`, `slab`, `cobble` | rounded by a glacier; angular, with beds and joints; a flat outcrop; a stone of a stream |
| `stone` | that of the kind | `granite`, `sandstone`, `schist`, `limestone`, `quartzite` | the texture |
| `size` | 1 | 0.05 to 6 | largest width |
| `moss`, `lichen` | 0.4, 0.5 | 0 to 1 | how much of it they cover |
| `seed` | 1 | | the shape |

Lichens are crusts in the texture; `lichen` counts in quarters.

## Moss

Moss is a surface of its own (material `moss`), up to 4.5 cm thick, which dives under what
it lies on where it ends. It prefers faces that look up, hollows, the foot, and one damp
side drawn by the seed. Shoots on alpha-masked cards (material `moss_tufts`) stand on it and
fringe its edge. A level of fewer than 1000 triangles has neither: the triangles that are
mostly covered wear the moss texture.

## Stumps

A stump belongs to a `Species`: it has the bark textures of its trees.

| Field | Default | Range | Meaning |
|---|---|---|---|
| `radius` | 0.28 | 0.04 to 2 | above the flare |
| `height` | 0.5 | 0.05 to 4 | of the cut |
| `top` | `sawn` | `sawn`, `snapped` | rings, cracks, the notch and the torn hinge of felling; or splinters |
| `roots`, `spread` | 5, 2 | 0 to 9, 0 to 4 | buttress roots, and how far they run in radii before they dive |
| `decay` | 0.35 | 0 to 1 | bark comes off, wood turns grey then brown, the heart hollows |
| `moss`, `fungi` | 0.4, 0 | 0 to 1 | what grows on it |

## Fallen trunks

A trunk lies along x, centred on the origin, the thick end at `-length / 2`.

| Field | Default | Range | Meaning |
|---|---|---|---|
| `radius`, `length` | 0.22, 5 | 0.04 to 1.5, 0.3 to 30 | the thick end |
| `taper` | 0.6 | 0.15 to 1 | thin end over thick end |
| `bend` | 0.015 | 0 to 0.1 | how far the middle is off, over the length |
| `butt`, `top` | `snapped` | `sawn`, `snapped` | the thick and the thin end |
| `limbs` | 9 | 0 to 40 | stubs of broken limbs |
| `root_plate` | false | | the tree was thrown with its roots and their soil |
| `decay`, `moss`, `fungi` | 0.35, 0.45, 0 | 0 to 1 | as for a stump; a rotten trunk also sinks and flattens |

`LogParams::axis(count)` gives points of the axis with their radii, without making the mesh.
To lay a trunk on uneven ground, move each vertex up by the height of the ground under the
nearest point of the axis; on even slopes, turning the whole trunk is enough.

## Mushrooms

`mushrooms` makes a group on the ground, of all ages up to `age`:

| Kind | Looks like | Group |
|---|---|---|
| `bolete` | brown cap, pores, thick netted stem | 2 to 5 |
| `fly_agaric` | red with white warts, ring and bulb | 3 to 7 |
| `chanterelle` | yellow funnel, ridges down the stem | 6 to 13 |
| `honey` | scaly honey-brown caps, from one foot | 14 to 26 |
| `bonnet` | small striped bells on thin stems, from one foot | 12 to 24 |

Fields: `kind`, `count` (drawn by the seed when absent), `size` (1 is the usual size of the
kind), `age` in `[0, 1]`, `seed`.

`brackets` makes shelves for the trunk of a standing tree: `kind` (`tinder`, a grey hoof, or
`turkey_tail`, thin banded fans), `trunk` (its radius), `count`, `spread` (the height they
take above `y = 0`), `size`, `seed`. The trunk is around the y axis and they look to +z.

`fungi` of a stump or a trunk adds brackets on its sides and clusters of honey fungus or
bonnets at its foot (bonnets may stand on top of a trunk); the seed chooses which.

## Levels

Triangles at most, for a thing of full size; small ones have fewer:

| Thing | Level 0 | 1 | 2 |
|---|---|---|---|
| Rock | 6000 | 1500 | 300 |
| Stump | 12 000 | 3000 | 600 |
| Fallen trunk | 20 000 | 5000 | 900 |
| Mushrooms, 7 of them | 4000 | 1000 | 200 |

With `fungi` at 1 a stump or a trunk has 3500 and 800 more in its two finest levels.
Clusters and turkey tails are left out of the coarsest level of the wood they grow on.

All surfaces are simplified together with quadric error metrics (Garland and Heckbert 1997),
so triangles go where the shape needs them, and a coarser level uses vertices of the finer
one. The texture coordinates of rocks, moss and bark are relaxed to be as rigid as possible
(Liu et al. 2008) in one chart: there is no seam, but for the line along a trunk, where
whole tiles meet. Occlusion is cast by rays and stored in the vertex colours with the broad
stains.

## Drawing them

Every solid part is a `PartKind::Bark` part, moss cards are `PartKind::Leaf`. Only the parts
named `bark` may be drawn with a bark shader that shifts or blends the texture: `cut_wood`
and the mushrooms use fixed places of an image, and must be drawn with their own texture
coordinates. `moss`, `soil`, `bare_wood` and the rocks repeat.

## The picture

`--sheet` draws a row per seed: two sides, a close view, both ends of a long thing, then the
coarser mesh levels. The ground plane hides what is under `y = 0`.
