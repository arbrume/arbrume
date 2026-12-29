# Flowers and grass heads

The optional `[flowers]` table of a species puts an inflorescence at the tip of its axes:
the flowers of herbs and shrubs, and the spikes and plumes of grasses, which are described
by the same fields. A species without the table is has no flower sites and no flower part.
The presets that have it are listed in the [species library](species.md#grasses-and-flowers).

```toml
[flowers]
buds = 0.2                      # share still in bud: the top of a raceme
faded = 0.1                     # share past its prime: the base of a raceme

[flowers.inflorescence]
kind = "raceme"
count = 14
length = 0.16
bend_deg = 60.0
one_sided = 0.7
droop = 0.8

[flowers.flower]
kind = "bell"
size = 0.017
petals = 6
curvature_deg = 100.0           # the rolled lobes
color = [0.2, 0.17, 0.62]
```

Lengths are in meters, angles in degrees, colours linear reflectances. All defaults, presets
and budgets were chosen by eye on renders; none is a measurement.

## Fields

`[flowers]`: with `place = "tips"`, the default, the axes of branching order `min_order` and
more end in an inflorescence, a `share` of them. With `place = "leaves"`, a `share` of the
leaves or twigs on those axes bear one each, along the leaf or twig: a raceme about as long
as the twig, of a few flowers per node, makes clusters in the axils (`osmanthus_like`). A plant uses `variants` drawings of it, each instance with its own size
(`size_variation`) and tilt (`orientation_variation_deg`). `roughness` and
`texture_resolution` go to the material.

`[flowers.inflorescence]`:

| `kind` | What it is | Fields it reads |
|---|---|---|
| `single` | one flower at the end of a stalk | `length`, `bend_deg` |
| `raceme` | flowers along the axis; a spike when `pedicel_length = 0` | `count`, `per_node`, `divergence_deg`, `pedicel_length`, `pedicel_angle_deg`, `one_sided` |
| `umbel` | rays from one point to a dome, each with a smaller umbel of `branches` flowers when that is not 0 | `count`, `branches`, `pedicel_length`, `pedicel_angle_deg` |
| `panicle` | `branches` along the axis with `count` flowers on the outer part of each | those of the raceme, `branch_length`, `branch_angle_deg` |

`length`, `radius` and `bend_deg` shape the axis, `droop` bends stalks and branches towards
the ground, `size_along` scales the flowers of a raceme from the base to the tip and those of
an umbel from the edge to the middle; in a panicle, the length of the branches instead.
`color` is that of the stalks.

`[flowers.flower]`:

| `kind` | What it is |
|---|---|
| `open` | petals around a centre; many narrow ones around a wide disc make the head of a daisy |
| `bell` | a tube of joined petals with a lobe each |
| `spikelet` | the flattened grain of a grass, with awns (`[flowers.flower.awns]`), feathery ones for feather grass |
| `tuft` | a ball of silky hair, as in cotton grass |

A petal is a curved blade: `size` long, `width_ratio` wide, of outline `shape` (`round`,
`pointed`, `notched`, `split`, `strap`), leaving the axis at `opening_deg`, bent by
`curvature_deg` along its length and hollowed across by `cup`, in `layers` whorls. Its colour
goes from `base_color` to `color`, varies by `color_variation` from flower to flower and
turns to `aged_color` in the oldest ones; `veins` is the contrast of its texture. `center` is
the disc and its stamens, `sepals`, `sepal_length` and `sepal_color` the calyx. A bud is a
closed drop of the colours of the sepals and the petals. A faded flower is `wilted`, a `pod`,
or a `clock` of seeds, in `faded_color`.

The reference of every field is the documentation of `arbrume_core::species::flowers`.

## From the graph to the mesh

The [plant graph](core.md) holds one organ site of kind `flower` per inflorescence, at the
tip of its axis and along it, or at the node of its leaf and turned like it. A plant shown
at an earlier age bears flowers only where it keeps leaves in the end. The draws come from a random stream of their own, so adding
flowers moves neither an axis nor a leaf. The mesher instances the drawings at these sites in
one more part of the mesh:

- its kind is `PartKind::Leaf` and it is double-sided, so what renders leaves renders it
  too; `MeshPart::is_flowers()` tells it from the foliage (its material is named `flower`);
- the material carries the largest colour, the vertex colours the ratio to it;
- [wind](wind.md): it follows the axis that bears it and flutters like a leaf;
- [labels](annotations.md): class `flower` (5), the instance is the organ index;
- [textures](textures.md): one square image for the whole plant, of four cells: veined
  petal (stalks and awns too), grain of a disc, wisp of hair and feather.

## Level of detail

Flowers share about 4 200 triangles per plant at full quality and in proportion to the
quality of the [level](lod.md) below, at least 3 per flower and 4 per inflorescence at full
quality. With its share, an inflorescence is drawn in the best of these ways that fits:

1. petals as grids, with centre, stamens and sepals;
2. one triangle per petal, then a disc of the same size;
3. fewer flowers, enlarged up to 3.2 times to cover the same area;
4. one body for the whole: a tapered spindle of the mean radius and colour for a dense spike
   or tuft, a dome of rays for an umbel.

All inflorescences are kept at every level up to 300 per plant; beyond, `leaf_fraction`
thins them and enlarges the others. The tests require the outline of the flowers to stay
within 22 % of their extent and each linear colour channel within 0.18 over the two levels
below the finest, at a triangle ratio of 0.3, on one plant of each preset. Three
presets drift more over 24 seeds: the outline of `wild_barley_like` by up to 27 % (the tests
allow it 28 %), the colour of `dandelion_like`, whose yellow heads and grey clocks do not
thin out alike, by up to 0.35 (0.36), and that of `stitchwort_like` by up to 0.22.

These plants are small already: use quality 1 for level 0. A lower one starts from fewer
petals.

## Looking at them

```sh
cargo run --release -p arbrume-gen --example clump_look -- <out dir> bluebell_like
```

draws one plant, a view from 1 m, the coarser levels and a close view of a flower head, and
below them a small field of the plant.

## Limits

- An aquatic species with `pads` or a `tip_float` cannot have the table: its axes end in a
  pad or a float. The other [aquatic species](underwater.md) can.
- A stalk that carries an inflorescence is an axis like any other: culms have no swollen
  nodes or leaf sheaths.
- Every axis, or leaf, flowers at every age; there is no calendar. Set `share`, `buds` and `faded`.
- Petals let no light through in `arbrume-raster`: their undersides are darker than in a
  renderer with transmission.
- The measured size of a plant (`arbrume_gen::size`, `crown_base`) counts wood and leaves,
  not flowers.
