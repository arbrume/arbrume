# Houseplants

Twenty-six presets of common indoor plants, for pots in rooms; the large-leaved ones also
serve as the undergrowth of a warm forest. This page gives the rule behind each habit, the
sizes the presets were built from with their sources, and the leaf fields they brought.

We found no published model that covers common houseplants species by species. What exists is
image-based reconstruction of single plants (Quan et al. 2006), generators for a few kinds
(snake and spider plants, succulents, palms and ferns in
[Infinigen](https://github.com/princeton-vl/infinigen)) and the botany of particular organs,
such as the holes of Monstera. The rules below combine plain botany with the growth engine.

## Habits

| Habit | Rule in the preset | Presets |
|---|---|---|
| Clump of stalked leaves | each stem is the stalk (petiole) of one leaf at its tip; inner stalks lean less | `monstera_like`, `elephant_ear_like`, `calathea_like`, `peace_lily_like`, `bird_of_paradise_like` |
| Stemless rosette | each leaf is its own very short stem, set on a disc by the golden angle: upright in the middle, lying out at the edge | `aloe_like`, `echeveria_like`, `snake_plant_like`, `spider_plant_like` |
| Unbranched cane | a spiral of leaves (137.5 degrees apart) along the stem; the oldest have fallen, so only its upper part has leaves | `rubber_plant_like`, `fiddle_leaf_fig_like`, `corn_plant_like`, `dragon_tree_like`, `dumb_cane_like`, `pilea_like`, `banana_like` |
| Feather leaves | each stem is the midrib of one pinnate leaf with two ranks of leaflets, bare at its base | `areca_palm_like`, `parlor_palm_like`, `boston_fern_like`, `zz_plant_like` |
| Trailing shoots | shoots leave the pot obliquely, bend over its rim and hang, with alternate leaves in two ranks | `pothos_like`, `philodendron_like` |
| Whorled leaves | long stalks in a spiral on the stem, each ending in a wheel of eight leaflets | `umbrella_plant_like` |
| Small tree | axes that branch, with leaves near their ends | `weeping_fig_like`, `jade_plant_like` |
| Flowering stalk | two ranks of leaves at its base and a raceme at its tip | `moth_orchid_like` |

All but the two small trees reach their size in one growth cycle: `age` changes nothing after
that, `scale` gives larger and smaller plants. Their `variation.weight` is 0, so random mixes
are unchanged.

The shoots of `pothos_like` and `philodendron_like` hang below the point where they start:
place them at the rim of a hanging or raised pot.

## Sizes

Leaf sizes, counts and arrangements come from the pages of the
[North Carolina Extension Gardener Plant Toolbox](https://plants.ces.ncsu.edu/) where the last
column says NC, and from Wikipedia where it says W. What has no source there, and every angle,
colour and stalk length, was set by eye.

| Preset | Plant | What the source says | From |
|---|---|---|---|
| `aloe_like` | *Aloe vera* | 0.3 to 0.6 m tall, leaves to 46 cm, lance-shaped | NC |
| `areca_palm_like` | *Chrysalidocarpus (Dypsis) lutescens* | fronds 0.9 to 1.8 m with 40 to 60 pairs of leaflets, clustered yellowish canes | NC |
| `banana_like` | *Musa acuminata* | leaves 1.8 to 3 m on a false trunk; the preset is a dwarf | NC |
| `bird_of_paradise_like` | *Strelitzia nicolai* | oblong leaves to 2 m on long stalks; the preset is a young plant | NC |
| `boston_fern_like` | *Nephrolepis exaltata* | arching fronds 0.6 to 0.9 m, many small leaflets | NC |
| `calathea_like` | *Goeppertia (Calathea) orbifolia* | 0.6 to 0.9 m, round leaves to 30 cm, silver stripes | NC |
| `corn_plant_like` | *Dracaena fragrans* | leaves to 46 by 8 to 13 cm in a spiral, yellow stripe, unbranched stem | NC |
| `dragon_tree_like` | *Dracaena marginata* | by eye | |
| `dumb_cane_like` | *Dieffenbachia* | 0.9 to 2.4 m, oblong leaves blotched ivory, stout stem with leaf scars | NC |
| `echeveria_like` | *Echeveria elegans* | rosette, leaves to 6.4 by 2 cm, pale blue-green | NC |
| `elephant_ear_like` | *Alocasia* | by eye | |
| `fiddle_leaf_fig_like` | *Ficus lyrata* | leaves 30 by 13 cm, up to 46 by 30 cm, with a waist, prominent veins, scarcely branched | NC |
| `jade_plant_like` | *Crassula ovata* | leaves 2.5 to 7.6 by 1.3 to 3.8 cm, opposite, crowded at the branch ends, thick stems | NC |
| `monstera_like` | *Monstera deliciosa* | heart-shaped leaves of 30 cm and more; holes and splits on grown leaves only | NC |
| `moth_orchid_like` | *Phalaenopsis amabilis* | leaves 15 to 30 by 4 to 7 cm in two rows; stalk 30 to 75 cm, flowers 5 to 8 cm wide | W |
| `parlor_palm_like` | *Chamaedorea elegans* | short fronds with 11 to 20 narrow leaflets, thin canes | NC |
| `peace_lily_like` | *Spathiphyllum* | leaves 12 to 65 by 3 to 25 cm, spathe 10 to 30 cm | W |
| `philodendron_like` | *Philodendron hederaceum* | heart-shaped leaves 8 to 15 by 3 to 8 cm, trailing | NC |
| `pilea_like` | *Pilea peperomioides* | 20 to 30 cm tall, round leaves of 10 cm held near their middle | NC |
| `pothos_like` | *Epipremnum aureum* | heart-shaped leaves 8 to 15 cm on shorter stalks, yellow or cream marbling | NC |
| `rubber_plant_like` | *Ficus elastica* | elliptic leaves to 43 by 15 cm, stiff, glossy, scarcely branched | NC |
| `snake_plant_like` | *Dracaena trifasciata* | stiff upright leaves to 1.2 m by 5 to 10 cm, banded across | NC |
| `spider_plant_like` | *Chlorophytum comosum* | 0.3 to 0.45 m, leaves 30 to 46 cm with a white stripe | NC |
| `umbrella_plant_like` | *Heptapleurum (Schefflera) arboricola* | 7 to 9 leaflets of 5 to 11 cm, like the spokes of an umbrella | NC |
| `weeping_fig_like` | *Ficus benjamina* | leaves 5 to 13 by 2.5 to 8 cm, long-tipped, hanging, 8 to 12 pairs of veins | NC |
| `zz_plant_like` | *Zamioculcas zamiifolia* | 0.6 to 1.2 m, about 25 glossy leaflets on a thick stalk | NC |

## Leaf fields

Three tables of `[foliage]` describe what the outline alone cannot. Their defaults change
nothing.

`[foliage.blade]`, for simple leaves:

| Field | Default | Meaning |
|---|---|---|
| `attachment` | 0 | where the stalk meets the midrib, 0 at the base to 0.6 of the blade: above 0 the blade reaches back past its stalk |
| `sinus_deg` | 0 | opening of the notch from there to the base, for a heart; 0 leaves the blade whole around its stalk, as in Pilea |
| `hinge_deg` | 0 | angle by which the blade is turned down where it meets its stalk |
| `waist`, `waist_position` | 0, 0.35 | narrowing of the outline and its place along the blade: a fiddle |
| `thickness` | 0 | thickness over width: above 0 the leaf is a closed body, a succulent leaf |

`attachment`, `hinge_deg` and `thickness` are refused on compound leaves, twigs, ribbons and
pads. A thick leaf has an entire edge: a notch, holes, splits or another `margin` are refused
with a `thickness`, because the alpha of the leaf texture draws them and a closed body does not
use it.

`[foliage.fenestration]`, for pinnate veins:

| Field | Default | Meaning |
|---|---|---|
| `splits`, `split_depth` | 0, 0.6 | share of the fields between two side veins that open into the margin, and how far in |
| `holes` | 0 | share of the fields with a hole beside the midrib |
| `width` | 0.35 | width of both over the distance between two veins |

In Monstera, patches of cells half-way between two side veins die while the leaf is small, and
the pinholes stretch with the blade (Gunawardena et al. 2005). Holes and splits therefore
follow the line half-way between two veins, and stop before the midrib, however deep the
splits are. A few narrow, deep splits also make the leaves of a banana torn by the wind.

`[foliage.variegation]`:

| Field | Default | Meaning |
|---|---|---|
| `kind` | `"none"` | `margin`, `center` (a stripe), `bands` (across), `blotches` (along the side veins, denser near the midrib), `feathered` (brush strokes parallel to the secondary veins, about one per vein) |
| `color` | pale yellow-green | linear RGB of the second colour |
| `amount` | 0.3 | about the share of the blade it covers |
| `count` | 12 | number of `bands` |
| `strength` | 1 | how far it covers the first colour |

The notch, the holes and the second colour are drawn by the [leaf texture](textures.md): a
plant exported without textures shows whole leaves of one colour. The bend, the stalk and the
thickness are in the [mesh](mesh.md).

## Limits

- No pot and no soil: the plant starts at the ground, and the scene supplies the pot.
- Coarser levels of detail keep fewer, larger leaves but every stem: a clump of stalked leaves
  then shows bare stalks. Use the finest level near the camera; most of these plants are under
  10 000 triangles.
- A leaf has one second colour: the snake plant has its bands, not the yellow border of the
  cultivar 'Laurentii'.
- The shape of a leaf does not change with age: young Monstera leaves are not whole.
- The teeth of aloe leaves and the runners of the spider plant are not drawn.

## References

- A. H. L. A. N. Gunawardena, K. Sault, P. Donnelly, J. S. Greenwood, N. G. Dengler (2005).
  Programmed cell death and leaf morphogenesis in *Monstera obliqua* (Araceae). Planta 221.
- L. Quan, P. Tan, G. Zeng, L. Yuan, J. Wang, S. B. Kang (2006). Image-based plant modeling.
  ACM Transactions on Graphics 25(3).
