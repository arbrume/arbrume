# Fitting to an image

`arbrume fit-image` starts from the mask of one plant in a photograph and gives a species
file whose plants look like it from the side: it picks the closest of the presets, finds
out the age and whether the plant is in leaf, and searches the species parameters. It runs
offline, on the CPU, without a trained model: candidates are grown, meshed and drawn as
silhouettes, and compared with the mask. The library is in the `arbrume-fit` crate, next to
[the fit to skeletons](fitting.md), which it follows closely.

```sh
arbrume fit-image --mask oak_mask.png --out my_oak.toml --report my_oak.json --sheet my_oak.png
arbrume fit-image --mask labels.png --from oak_like,maple_like,broadleaf --top 2
arbrume fit-image --mask sam_mask.png --mask-kind outline --leaves on --height 14
arbrume fit-image --mask pine.png --from pine_like --elevation 10 --budget 1200
```

What it reads is a silhouette, and a silhouette is a small part of a plant. The fit
matches the outline, the filling and, with labels, where the wood shows; it does not
measure the branching behind them. [Validation](#validation) says how far each goes.

## Inputs

The mask is a PNG, of any size, of one of three kinds:

| Image | Read as |
|---|---|
| with an alpha channel that is not opaque everywhere | the alpha is the coverage of the plant: a cut-out |
| grey or colour, opaque | the luminance is the coverage: white plant on black |
| labels: among the pixels of alpha one half or more, every one that is not black is red or green, never both, never blue | red is wood (trunk and branches), green is foliage, the rest is background; the alpha, if any, multiplies both. This is tested first: the background of a label image must be black or transparent, and a cut-out whose opaque pixels happen to be all dark, red or green is read as labels |

A channel counts from one half. The mask must hold one plant, whole, seen from the side;
the tool does not segment a photograph. A segmentation model gives such a mask from a
click or a box, and a second prompt on the trunk gives the labels.

Nothing else is known of the picture, and three things are assumed:

* **Framing.** The box of the covered pixels is scaled so that its longer side fills a
  square frame (64 pixels), centred, resting on the bottom. The size of the picture, the
  distance of the camera and the size of the plant drop out. `--height` gives the height
  of the plant in meters when it is known, and the fitted species gets the scale that
  brings its plants to that height; without it the scale of the base species is kept.
* **View.** Candidates are drawn in an orthographic view from `--elevation` degrees above
  the horizon (default 0). The direction around the plant is not known: each plant seed
  of a candidate is drawn from its own azimuth, and left and right may be swapped.
* **Ground.** Triangles under the ground are not drawn: a rooted preset shows what its
  unrooted one does.

The other options of the command, with their defaults:

| Option | Default | Meaning |
|---|---|---|
| `--from` | `auto` | base species: preset names or species files separated by commas (labels must differ), or `auto` for every preset but the rooted copies |
| `--top` | 3 | how many of the closest base species are fitted |
| `--leaves` | `auto` | `on`, `off`, or `auto` to try both |
| `--params` | age and the jitterable parameters that change the silhouette | what the search moves |
| `--seeds` | 4 | plant seeds, and view directions, per candidate |
| `--budget` | 600 | candidates evaluated per fitted species |
| `--holdout` | 16 | seeds of the final evaluation, not used by the search |
| `--max-factor` | 1.5 | factors are searched in `[1/F, F]` |
| `--quality` | 1.0 | mesh quality of the candidates |
| `--seed` | 0 | seed of the fit |
| `--out`, `--report`, `--sheet` | `fitted.toml`, none, none | the species file, the JSON report, the sheet of silhouettes |
| `--jobs`, `--quiet` | all cores, off | worker threads (the result does not depend on them); no progress lines |

`--mask-kind outline` is for masks that hold the outline of the crown but not the gaps
between leaves and branches, as segmentation models give them: every silhouette, target
and candidates, is closed over 2 pixels and its holes filled, and the two terms that read
the gaps weigh nothing.

## The distance

Two silhouettes in the frame are compared by five terms, each in `[0, 1]` and symmetric
(`arbrume_fit::silhouette_distance`, `SilhouetteDescriptor`). With `c` the coverage:

| Term | Definition |
|---|---|
| `overlap` | the frame is cut into 8 by 8 cells and `c` averaged in each; one minus the sum of the cell-wise minima over the sum of the maxima. The smaller of the value against the other silhouette and against its mirror image. |
| `profile` | per horizontal band (8), the mean over its rows of the span from the first to the last covered pixel, as a share of the frame; one minus the sum of the band-wise minima over the sum of the maxima: the outline by height. |
| `density` | per band, the coverage divided by the spans: the share of the outline that is filled; the mean absolute difference over the bands either silhouette reaches. |
| `detail` | the total variation of `c` over `2 sqrt(pi A)`, `A` the summed coverage: how ragged the boundary is for its area; `abs(a - b) / (a + b)`. |
| `wood` | per band, the share of the coverage that shows wood; the mean absolute difference. Only between two silhouettes that have labels; a candidate always has them, a sample showing wood when the nearest surface is bark. With `--mask-kind outline` the share is taken of the coverage before closing and filling, so that a leafless crown stays all wood once its outline is filled. |

The total is the weighted mean, with weights overlap 1, profile 1, density 0.5, detail
0.5 and wood 1 (`ImageWeights`); they are a choice, not a calibration. `wood` weighs
nothing against a mask without labels.

### Separation

Four plants of each of ten presets (`broadleaf`, `maple_like`, `oak_like`, `birch_like`,
`poplar_like`, `willow_like`, `pine_like`, `spruce_like`, `shrub`, `palm_like`) at the
middle of their age range, each drawn from its own direction; mean term over the pairs of
the same preset and of different presets
(`cargo run --release -p arbrume-fit --example image_validate -- separation`):

Default settings (candidates against candidates, so `wood` counts):

| term | within a preset | between presets | ratio |
|---|---|---|---|
| overlap | 0.2614 | 0.5983 | 2.29 |
| profile | 0.1692 | 0.5497 | 3.25 |
| density | 0.0934 | 0.2148 | 2.30 |
| detail | 0.0433 | 0.1279 | 2.96 |
| wood | 0.0468 | 0.1644 | 3.51 |
| total | 0.1364 | 0.3709 | 2.72 |

Outline settings:

| term | within a preset | between presets | ratio |
|---|---|---|---|
| overlap | 0.2218 | 0.5744 | 2.59 |
| profile | 0.1631 | 0.5388 | 3.30 |
| density | 0.0770 | 0.2133 | 2.77 |
| detail | 0.0319 | 0.0556 | 1.74 |
| wood | 0.0468 | 0.1644 | 3.51 |
| total | 0.1439 | 0.4259 | 2.96 |

Other cell and band counts, default settings (ratios between over within):

| cells | bands | overlap ratio | profile ratio | density ratio | total within | between | ratio |
|---|---|---|---|---|---|---|---|
| 4 | 8 | 2.77 | 3.25 | 2.30 | 0.1220 | 0.3624 | 2.97 |
| 8 | 8 | 2.29 | 3.25 | 2.30 | 0.1364 | 0.3709 | 2.72 |
| 8 | 16 | 2.29 | 2.98 | 2.06 | 0.1454 | 0.3768 | 2.59 |
| 16 | 16 | 1.90 | 2.98 | 2.06 | 0.1624 | 0.3838 | 2.36 |
| 16 | 32 | 1.90 | 2.67 | 1.90 | 0.1718 | 0.3883 | 2.26 |
| 32 | 32 | 1.65 | 2.67 | 1.90 | 0.1886 | 0.3950 | 2.09 |

The cell and band counts were chosen from the last table: coarser cells separate the
presets better and say less about the shape; 8 by 8 is the middle of the settings
measured. The ratio is about half that of the skeleton distance (4.56,
[Parameter fitting](fitting.md#separation)): two plants of one preset, seen from two
directions, differ more in silhouette than in the statistics of their branches.

### Speed

Milliseconds for one plant of a candidate, one thread, at the oldest age of the preset
(`... -- timing`): growing and meshing, drawing the silhouette (256 by 256 samples) and
describing it. A fit does this for every candidate and seed.

Rows of presets other than the palm, the willow, the acacia, the cypress, the bamboo, the sapling, the
excurrent conifer and the herbs date from sparser presets: those plants now have 1.5 to 3 times the nodes and
two to four times the triangles.

| preset | age | triangles | grow and mesh ms | draw ms | describe us |
|---|---|---|---|---|---|
| sapling | 8 | 5123 | 0.16 | 0.31 | 30.0 |
| shrub | 14 | 92903 | 1.57 | 5.61 | 20.5 |
| broadleaf | 50 | 192430 | 3.05 | 9.36 | 21.5 |
| maple_like | 50 | 263050 | 4.91 | 13.65 | 20.7 |
| oak_like | 70 | 372918 | 7.24 | 20.28 | 21.8 |
| pine_like | 52 | 236700 | 5.00 | 10.72 | 21.3 |

A candidate mesh is held to 150 000 triangles (`ImageFitOptions::triangles`): above it the
mesh quality is lowered, as `Generator::generate_within` does, which thins the leaves and
enlarges them to keep their area.

## The search

**Screening.** A silhouette holds neither the age of the plant nor whether a deciduous
plant is in leaf. Each base species is drawn young, at the middle and old (the ends and
the middle of its `variation.age`), with and without leaves (`--leaves on` or `off`
fixes that), `--seeds` plants each (default 4). The closest of these six is the starting
point of the species. With several base species (`--from a,b,c`, or `auto`, the default:
every preset but the rooted copies) they are ranked by that distance and the `--top`
closest (default 3) are fitted; the best fit on held-out seeds is written.

**Space.** As in [the fit to skeletons](fitting.md#the-search): each fitted jitterable
parameter is multiplied by `exp(x)`, the age is `round(base_age * exp(x))`, and every
coordinate is searched within `[-ln F, ln F]`, `F = --max-factor`. Three things differ.
The default `F` is 1.5 and not 3 (see [Validation](#validation)). The age also stays
within the `variation.age` of the base species. The scale is not searched, since a framed
silhouette has no size. Without `--params`, the fitted parameters are the jitterable ones
that change the silhouette of the base species as screened (each probed with factors 0.8
and 1.25 on one plant): leaf sizes and densities count when the plant is in leaf, colours
never do.

**Strategy, stop, determinism.** The same CMA-ES, started at the screened species with
step `0.3 ln F`, common plant seeds for every candidate, a budget of `--budget`
candidates per fitted species (default 600), the same stopping rules, and a result that
does not depend on `--jobs`. There are no checkpoints: a fit takes seconds.

## Outputs

**Species file** (`--out`, default `fitted.toml`): as `arbrume fit` writes it, the base
species with the fitted parameters, `name` suffixed with `(fitted)`, a `variation.age`
and jitters from the spread of the candidates as close as the best, and
`variation.scale` set to the fitted scale when `--height` was given. Two comment lines at
the top give the base species, the age, the scale, whether the plant was fitted in leaf,
and the held-out distances. Leaf-off is a state of the plant, not of the species: the
file keeps the foliage of the base species.

**Report** (`--report`, JSON): `ranking` (every screened species with its age, leaf state
and terms, closest first), `best` and `others`, the reports of the fits: `screening`,
`parameters` and `dropped_parameters`, `options`, `seeds`, the terms `before` (the
screened species) and `after` on the held-out seeds, `fitted` (age, scale, leaves,
factors), `variation`, `generations`, `evaluations`, `stopped`, `seconds`, `history`.

**Sheet** (`--sheet`, PNG): the target silhouette, then four plants of the fitted species
on held-out seeds, dark on white, to check the fit by eye.

From Python ([Python bindings](python.md)):

```python
import arbrume

result = arbrume.fit_image("oak_mask.png")  # every preset screened
result = arbrume.fit_image(mask, ["oak_like", "maple_like"], wood=trunk, height=14.0)
open("my_oak.toml", "w").write(result["toml"])
open("my_oak.png", "wb").write(result["sheet"])
print(result["species"], result["age"], result["leaves"], result["ranking"][:3])
```

`mask` is a path to a PNG or a 2D array of coverages, first row at the top, then with an
optional `wood` array of the same shape; the call releases the GIL.

## Validation

Every number below comes from
`cargo run --release -p arbrume-fit --example image_validate -- <run>` on one 16-thread
desktop shared with other jobs (wall times are a record of that machine, not a target).
Targets are not drawn by the code that draws the candidates: they are thumbnails of
`arbrume-raster` with a 35 degree lens, 4 degrees above the horizon, from a random
direction, framed from the samples the plant covers. No photograph was used: these runs
say what a clean mask of an Arbrume plant gives back, which bounds what a real one can.

### Which preset

One plant of each of the 36 presets (rooted copies left out), at a random age of its
range, every third deciduous one without leaves, screened against all 36
(`... -- ranking`, and `... -- ranking labels` with wood and foliage labels):

| drawing | targets | own preset first | in the first three |
|---|---|---|---|
| 2 by 2 samples per pixel | plain | 18/36 | 27/36 |
| 4 by 4 (default) | plain | 24/36 | 30/36 |
| 8 by 8 | plain | 26/36 | 31/36 |
| 4 by 4 (default) | labelled | 24/36 | 30/36 |

The samples per pixel were chosen from this table. The ten leafless targets are what the
finer drawings gain: with 2 by 2 samples the thin branches of the candidates fall between
samples and two of the ten rank their preset first, with 4 by 4 six do. The misses at
the default are presets that share an outline (`oak_like` without leaves behind
`maple_like` and two others, `creeper_like` behind `ivy_like` and `vine_like`) and very
small plants (`sapling` at age 4, `rosette_herb`, `seagrass_like`). A screening of the
36 presets took 1.2 to 5.6 s over these runs.

### Recovery

Eight targets, each a preset with `growth.axis_length`, `growth.branching_angle`,
`growth.gravitropic_setpoint` and `growth.branch_probability` multiplied by random
factors in `[e^-0.35, e^0.35]`, at a random age of its range; three without leaves. Each
is fitted from its own preset, and from the three presets the screening ranks first
(`... -- recovery OUT_DIR F`, `... labels` for labelled targets). *Silhouette* is the
mean distance on 16 held-out seeds, before (the screened species) and after. *Skeleton*
is the distance of `arbrume fit` between the skeleton of the target plant and eight
plants of the species, brought to its height: the image fit never reads it, so it says
whether a closer silhouette is also a closer tree.

Plain targets, `F = 1.5` (the default):

| target | from | choice | candidates | silhouette before | after | skeleton before | after | age true/fit | leaves true/fit | s |
|---|---|---|---|---|---|---|---|---|---|---|
| broadleaf_100 | broadleaf | own preset | 589 | 0.1626 | 0.1193 | 0.0998 | 0.0842 | 43/44 | on/on | 5.8 |
| broadleaf_100 | broadleaf | screened (own preset ranked 1) | 589 | 0.1626 | 0.1193 | 0.0998 | 0.0842 | 43/44 | on/on | 26.9 |
| maple_like_101 | maple_like | own preset | 595 | 0.3512 | 0.2649 | 0.1551 | 0.1518 | 21/18 | off/off | 1.4 |
| maple_like_101 | envelope_tree | screened (own preset ranked 6) | 584 | 0.2498 | 0.2140 | 0.1408 | 0.1638 | 21/13 | off/off | 12.5 |
| oak_like_102 | oak_like | own preset | 589 | 0.3552 | 0.2770 | 0.1515 | 0.1410 | 46/39 | on/on | 2.2 |
| oak_like_102 | willow_like | screened (own preset ranked 5) | 577 | 0.3085 | 0.2531 | 0.1607 | 0.1598 | 46/29 | on/on | 6.9 |
| birch_like_103 | birch_like | own preset | 589 | 0.2088 | 0.1641 | 0.1010 | 0.1201 | 43/45 | on/on | 4.4 |
| birch_like_103 | bamboo_like | screened (own preset ranked 2) | 599 | 0.2220 | 0.1488 | 0.4803 | 0.4638 | 43/7 | on/on | 16.6 |
| poplar_like_104 | poplar_like | own preset | 595 | 0.2189 | 0.1507 | 0.0970 | 0.1395 | 37/29 | off/off | 3.4 |
| poplar_like_104 | poplar_like | screened (own preset ranked 2) | 595 | 0.2189 | 0.1507 | 0.0970 | 0.1395 | 37/29 | off/off | 7.1 |
| pine_like_105 | pine_like | own preset | 589 | 0.2426 | 0.1407 | 0.1540 | 0.0878 | 37/36 | on/on | 5.6 |
| pine_like_105 | pine_like | screened (own preset ranked 1) | 589 | 0.2426 | 0.1407 | 0.1540 | 0.0878 | 37/36 | on/on | 15.0 |
| spruce_like_106 | spruce_like | own preset | 589 | 0.1369 | 0.1155 | 0.0295 | 0.0998 | 47/50 | on/on | 5.7 |
| spruce_like_106 | larch_like | screened (own preset ranked 1) | 599 | 0.1718 | 0.0881 | 0.0694 | 0.0694 | 47/40 | on/on | 16.5 |
| shrub_107 | shrub | own preset | 589 | 0.3490 | 0.2471 | 0.2040 | 0.2767 | 12/10 | off/off | 1.8 |
| shrub_107 | shrub | screened (own preset ranked 1) | 589 | 0.3490 | 0.2471 | 0.2040 | 0.2767 | 12/10 | off/off | 9.5 |

Labelled targets, `F = 1.5`:

| target | from | choice | candidates | silhouette before | after | skeleton before | after | age true/fit | leaves true/fit | s |
|---|---|---|---|---|---|---|---|---|---|---|
| broadleaf_100 | broadleaf | own preset | 589 | 0.1369 | 0.0843 | 0.0998 | 0.0806 | 43/35 | on/on | 5.5 |
| broadleaf_100 | broadleaf | screened (own preset ranked 1) | 589 | 0.1369 | 0.0843 | 0.0998 | 0.0806 | 43/35 | on/on | 30.7 |
| maple_like_101 | maple_like | own preset | 375 | 0.2634 | 0.2213 | 0.1551 | 0.1241 | 21/18 | off/off | 0.7 |
| maple_like_101 | envelope_tree | screened (own preset ranked 6) | 496 | 0.1874 | 0.1983 | 0.1408 | 0.1608 | 21/18 | off/off | 6.4 |
| oak_like_102 | oak_like | own preset | 589 | 0.3123 | 0.2578 | 0.1899 | 0.1338 | 46/55 | on/on | 2.3 |
| oak_like_102 | hedge_shrub | screened (own preset ranked 5) | 589 | 0.3051 | 0.2289 | 0.3050 | 0.2459 | 46/7 | on/on | 6.8 |
| birch_like_103 | birch_like | own preset | 589 | 0.1706 | 0.1418 | 0.1010 | 0.1125 | 43/43 | on/on | 4.5 |
| birch_like_103 | poplar_like | screened (own preset ranked 1) | 589 | 0.1658 | 0.1302 | 0.2524 | 0.2348 | 43/25 | on/on | 13.4 |
| poplar_like_104 | poplar_like | own preset | 595 | 0.1642 | 0.1283 | 0.0970 | 0.1355 | 37/30 | off/off | 4.4 |
| poplar_like_104 | cypress_like | screened (own preset ranked 2) | 595 | 0.1457 | 0.1218 | 0.2438 | 0.3020 | 37/33 | off/off | 6.4 |
| pine_like_105 | pine_like | own preset | 589 | 0.2005 | 0.1032 | 0.1540 | 0.0996 | 37/34 | on/on | 5.5 |
| pine_like_105 | pine_like | screened (own preset ranked 1) | 589 | 0.2005 | 0.1032 | 0.1540 | 0.0996 | 37/34 | on/on | 16.8 |
| spruce_like_106 | spruce_like | own preset | 589 | 0.1073 | 0.0788 | 0.0295 | 0.0682 | 47/37 | on/on | 4.1 |
| spruce_like_106 | larch_like | screened (own preset ranked 1) | 599 | 0.1376 | 0.0730 | 0.0694 | 0.0755 | 47/42 | on/on | 15.9 |
| shrub_107 | shrub | own preset | 589 | 0.2617 | 0.1869 | 0.2040 | 0.2346 | 12/13 | off/off | 1.8 |
| shrub_107 | shrub | screened (own preset ranked 1) | 589 | 0.2617 | 0.1869 | 0.2040 | 0.2346 | 12/13 | off/off | 9.4 |

Medians over the eight targets, also with the `F = 3` of the fit to skeletons:

| targets | F | fit | median silhouette before | after | median skeleton before | after | skeleton closer |
|---|---|---|---|---|---|---|---|
| plain | 1.5 | own preset | 0.2426 | 0.1641 | 0.1515 | 0.1395 | 4/8 |
| plain | 1.5 | screened | 0.2426 | 0.1507 | 0.1540 | 0.1598 | 4/8 |
| labelled | 1.5 | own preset | 0.2005 | 0.1418 | 0.1540 | 0.1241 | 4/8 |
| labelled | 1.5 | screened | 0.1874 | 0.1302 | 0.2040 | 0.2346 | 4/8 |
| plain | 3 | own preset | 0.2426 | 0.1733 | 0.1515 | 0.1868 | 2/8 |
| plain | 3 | screened | 0.2426 | 0.1637 | 0.2040 | 0.2850 | 3/8 |

### Reading the results

* **The silhouette gets closer in every fit but one.** On held-out seeds and directions
  the median distance goes from 0.24 to 0.16 from the own preset and to 0.15 when the
  preset is screened (plain targets). For reference, two plants of one preset are 0.14
  apart (separation table): the fits end at the level of another plant of the species.
* **The tree behind it gets closer about half the time.** The skeleton distance, which
  the fit never reads, went down in 4 fits of 8, from the own preset and screened alike,
  and its median moved little (0.152 to 0.140, and 0.154 to 0.160). A mask does not hold
  the branching: read the fitted factors as one way to draw that outline, not as
  measurements of the plant.
* **A wide search hurts.** With factors up to 3, as the fit to skeletons uses, the
  silhouettes end no closer (0.17 against 0.16) and the skeletons further (median 0.152
  to 0.187 from the own preset, closer in 2 of 8): the search trades the branching for
  the last hundredths of outline. This is why the default is 1.5: the base species is
  the prior, and the fit adjusts it.
* **Labels help where the wood shows.** With wood and foliage labels the silhouettes end
  closer (0.14) and the skeletons from the own preset do too (median 0.154 to 0.124);
  they do not change which preset is ranked first.
* **The preset matters most.** Screened fits that start from another preset than the
  target's own end with a close outline and a different tree (`birch_like` from
  `bamboo_like`: silhouette 0.15, skeleton 0.46). Check the ranking in the report, and
  name the candidates with `--from` when the kind of plant is known.
* **Age and leaf state.** The leaf state was right in all 32 fits at `F = 1.5`, and the
  age within a quarter of the true one in the 16 fits from the own preset.
* **Time.** A fit of up to 600 candidates by 4 seeds took 0.7 to 6 s, and 6 to 31 s with
  the screening of 36 presets and three fits, on 16 threads shared with other jobs.

## Library

| Item | Use |
|---|---|
| `Silhouette`, `SilhouetteOptions`, `ImageWeights` | framed masks: `from_png`, `from_mask`, `from_masks` (with wood), and their settings, `SilhouetteOptions::outline()` for coarse masks |
| `SilhouetteRenderer`, `View`, `view_of` | the silhouette of a `TreeMesh` in an orthographic view; the view of a plant seed |
| `silhouette_distance`, `SilhouetteDescriptor`, `ImageTerms` | the distance, and described silhouettes to compare many times |
| `fit_image`, `fit_image_auto`, `rank_species`, `ImageFitOptions`, `Leaves` | the fit from one base species, the screening and fit over several, the screening alone |
| `ImageFitResult`, `ImageAutoFit`, `Screening` | results |
| `silhouette_sheet` | silhouettes side by side as an image |

## Limits

* The mask is an input. Arbrume does not find the plant in a photograph.
* One view. Several photographs of one plant are not combined.
* The camera is orthographic at a given elevation; a plant photographed from close and
  below is foreshortened in a way the candidates are not.
* Only what [the fit to skeletons](fitting.md#limits) can move is moved: jitterable
  parameters by a factor, and the age. The habit comes from the base species.
* Colours are not read: the mask has none. Leaf and bark colours stay those of the base
  species.
* Branches thinner than a sample of the drawing (the frame over 256) are drawn in part
  only, so a leafless crown comes out sparser than it is.
* No photograph was part of the validation.
