# Species library

Arbrume ships a library of species presets, embedded in `arbrume-gen` from
`crates/arbrume-gen/species/*.toml`. `arbrume species list` prints their names,
`arbrume species show <name>` prints a file, and `arbrume_gen::preset(name)` loads one.

The names are descriptive, not botanical: `oak_like` is a tree with the habit of an oak,
not a model of a particular oak. Every value in the files is a starting point chosen by
eye and from the parameter tables of Weber and Penn (1995), never a measurement. The
sizes below are those of the generated plants at the stated age, rounded.

## The presets

Triangles are those of one plant at the stated age and full quality.

| Preset | Kind | What it looks like | Age | Height | Width | Trunk | Triangles |
|---|---|---|---|---|---|---|---|
| `broadleaf` | broadleaf tree | straight trunk carried into a dense egg-shaped crown that starts low, linden-like | 40 | 15 m | 10 m | 0.45 m | 605 k |
| `maple_like` | broadleaf tree | short clear trunk, ascending scaffold, wide rounded crown of broad leaves | 40 | 13 m | 12 m | 0.6 m | 690 k |
| `low_forked_maple_like` | broadleaf tree | short bole that divides near the ground into up to four leaders sharing one wide crown; silver-maple-like | 45 | 15 m | 15.5 m | 0.8 m | 1.4 M |
| `oak_like` | broadleaf tree | stout trunk forking low into a few heavy crooked limbs that rise and level out, dome wider than tall | 60 | 13 m | 16.5 m | 0.8 m | 720 k |
| `old_oak_like` | broadleaf tree | stout trunk under a few great limbs, unequal and crooked, with elbows; old open-grown oak | 60 | 13.5 m | 18 m | 0.8 m | 1.5 M |
| `birch_like` | broadleaf tree | slender white trunk, thin rising branches, fine pendulous twigs, light crown | 30 | 15 m | 7 m | 0.25 m | 635 k |
| `birch_clump_like` | broadleaf tree | three trunks that part at the foot, lean outwards and curve up, tan bark; river-birch-like clump | 30 | 14.5 m | 13 m | 0.25 m each | 1.4 M |
| `poplar_like` | broadleaf tree | columnar: branches rise close to the trunk in a tall spire | 30 | 19 m | 4.5 m | 0.4 m | 540 k |
| `willow_like` | broadleaf tree | weeping: arching limbs, long branchlets hanging in curtains of narrow leaves | 30 | 12 m | 12.5 m | 0.35 m | 130 k |
| `acacia_like` | broadleaf tree | umbrella: bare trunk, limbs that rise then flatten into a wide flat top of feathery leaves | 30 | 11 m | 17 m | 0.55 m | 410 k |
| `sapling` | broadleaf tree | a young whip with a few short side branches and large leaves | 5 | 2.5 m | 1.6 m | 3 cm | 2 k |
| `conifer` | conifer | fir-like: regular whorls of level branches with flat sprays, tidy dense cone | 40 | 17 m | 7 m | 0.3 m | 445 k |
| `spruce_like` | conifer | whorls that sweep down and turn up at the tip, hanging branchlets, narrow cone | 40 | 18.5 m | 9.5 m | 0.35 m | 395 k |
| `ascending_spruce_like` | conifer | whorls that rise and open with age, tips turned up, pointed leader, dense cone clothed to the ground; white-spruce-like | 40 | 19.5 m | 9.5 m | 0.35 m | 625 k |
| `skirted_spruce_like` | conifer | as the one above, with closer whorls and long hanging side shoots: full, drooping boughs down to the ground | 40 | 20.5 m | 8.5 m | 0.4 m | 950 k |
| `pine_like` | conifer | cleared trunk, open whorls of upturned limbs, tufts of long needles, rounded top | 45 | 18 m | 12 m | 0.4 m | 700 k |
| `cypress_like` | conifer | columnar: short upright branches and dense dark sprays in a narrow flame | 30 | 12 m | 3 m | 0.25 m | 100 k |
| `larch_like` | conifer | level limbs, thin hanging branchlets in soft light-green tufts, open broad cone | 40 | 18.5 m | 11 m | 0.4 m | 500 k |
| `palm_like` | palm | unbranched trunk crowned by arching feather fronds, old ones drooping | 20 | 7 m | 5.5 m | 0.2 m | 26 k |
| `shrub` | shrub | rounded dense bush of many stems, small leaves | 8 | 2 m | 3 m | 4 cm | 175 k |
| `upright_shrub` | shrub | clump of tall canes rising steeply, broad leaves on short side shoots | 10 | 4.5 m | 3.5 m | 6 cm | 185 k |
| `spreading_shrub` | shrub | stems running out low over the ground, wider than tall, small dark leaves | 8 | 1.1 m | 4 m | 4 cm | 290 k |
| `bamboo_like` | cane | clump of thin green canes, bare below, whorls of twigs and narrow leaves above | 6 | 8 m | 4 m | 5 cm | 75 k |
| `fern_like` | herb | full shuttlecock of arching fronds with two ranks of feathered pinnae | 2 | 0.8 m | 1.7 m | | 50 k |
| `rosette_herb` | herb | low clump of large stalked leaves from one point, hosta-like | 1 | 0.45 m | 1 m | | 1.2 k |
| `clump_grass_like` | grass | garden ornamental grass: a tuft of long thin blades rising from one crown and arching at the tips; its width follows `foliage.length` | 3 | 0.85 m | 1.2 m | | 8 k |
| `meadow_grass_like` | grass | the basic grass of lawns and meadows: a small tuft of fine ribbon blades, no heads; cheap enough for thousands | 2 | 0.2 m | 0.3 m | | 0.3 k |
| `wood_sedge_like` | sedge | forest-floor clump of broad, soft, dark blades arching to the ground | 2 | 0.5 m | 0.7 m | | 0.8 k |
| `beach_grass_like` | grass | marram-like tussock of the dunes: stiff, rolled, blue-green blades | 2 | 0.9 m | 1.2 m | | 1.2 k |
| `fescue_like` | grass | meadow grass in flower: a soft tuft under loose nodding panicles of green and purple spikelets | 2 | 0.9 m | 0.75 m | | 5.8 k |
| `hair_grass_like` | grass | thread-like blades under a haze of airy, shining, reddish panicles; wavy hair-grass | 2 | 0.6 m | 0.55 m | | 6.5 k |
| `feather_grass_like` | grass | steppe tussock of wiry blades, heads trailing long silver feathers | 2 | 0.8 m | 0.9 m | | 4.8 k |
| `reed_like` | grass | a stand of tall canes with broad grey-green blades and purple-brown plumes | 2 | 2.6 m | 1.9 m | | 6 k |
| `cotton_grass_like` | sedge | bog tussock whose stems each hold a few hanging tufts of white silk | 2 | 0.4 m | 0.4 m | | 5.3 k |
| `savanna_grass_like` | grass | tall dry-season grass: straw blades, golden awned plumes | 2 | 1.8 m | 1.4 m | | 7.3 k |
| `wild_barley_like` | grass | low tuft with dense nodding spikes shining with long bristles | 2 | 0.5 m | 0.45 m | | 5.4 k |
| `wood_anemone_like` | flower | a patch of cut leaves and white stars on the spring forest floor | 2 | 0.2 m | 0.4 m | | 3.4 k |
| `stitchwort_like` | flower | slender leaning stems, narrow paired leaves, white flowers with split petals | 2 | 0.35 m | 0.45 m | | 4.1 k |
| `oxeye_daisy_like` | flower | white rays around a yellow disc on wiry stems | 2 | 0.6 m | 0.5 m | | 4.9 k |
| `dandelion_like` | flower | flat rosette of jagged leaves, yellow heads and clocks of seeds | 2 | 0.27 m | 0.4 m | | 3.3 k |
| `buttercup_like` | flower | branched stems over cut leaves, small yellow cups | 2 | 0.55 m | 0.6 m | | 4.8 k |
| `bluebell_like` | flower | strap leaves and nodding one-sided stems of violet-blue bells | 2 | 0.35 m | 0.5 m | | 4.9 k |
| `foxglove_like` | flower | tall spires of drooping purple-pink bells over a rosette of soft leaves | 2 | 1.25 m | 0.65 m | | 4.6 k |
| `cow_parsley_like` | flower | ferny leaves and flat umbels of umbels of tiny white flowers | 2 | 0.95 m | 0.7 m | | 6.2 k |
| `poppy_like` | flower | scarlet bowls with a dark heart on thin stalks, buds and pods | 2 | 0.65 m | 0.65 m | | 4.7 k |
| `heather_like` | dwarf shrub | low cushion of wiry shoots with scale leaves, purple with tiny bells | 2 | 0.4 m | 0.65 m | | 6.7 k |
| `fireweed_like` | flower | tall leafy stems ending in long magenta spires, buds above and pods below | 2 | 1.45 m | 0.5 m | | 5.6 k |
| `lavender_like` | dwarf shrub | round grey-green bush under straight stalks with violet spikes | 2 | 0.5 m | 0.55 m | | 6.2 k |
| `lantana_like` | shrub | small tropical bush, round heads that open yellow and turn orange and pink from the edge | 2 | 0.65 m | 0.7 m | | 8.2 k |
| `heliconia_like` | flower | tropical clump of paddle leaves with upright zigzags of scarlet and yellow bracts | 2 | 1.7 m | 2.2 m | | 2.4 k |
| `lily_of_the_valley_like` | flower | patch of broad paired leaves, arching stalks hung with round white bells | 2 | 0.2 m | 0.45 m | | 5 k |
| `bed_perennial_like` | herb | flower-bed perennial: a clump of upright leafy stems branching near the top (no flowers drawn) | 3 | 0.65 m | 0.5 m | 1.5 cm | 17 k |
| `open_grown_broadleaf` | broadleaf tree, self-organizing | full crown on every side that keeps its low limbs and thins out inside | 25 | 14.5 m | 13 m | 0.5 m | 920 k |
| `forest_grown_broadleaf` | broadleaf tree, self-organizing | tall clean bole under a high narrow crown; shaded limbs are shed | 40 | 27 m | 14 m | 0.85 m | 760 k |
| `excurrent_conifer` | conifer, self-organizing | one straight leader, whorls shorter towards the top, lowest whorls shed (priority model) | 30 | 17.5 m | 9 m | 0.25 m | 165 k |
| `spreading_decurrent` | broadleaf tree, self-organizing | short trunk dissolving into wide level limbs, low dome twice as wide as tall | 25 | 7 m | 15 m | 0.5 m | 460 k |
| `thicket_shrub` | shrub, self-organizing | several leaning stems, twigs crowded at the lit surface of a rounded bush | 10 | 1.8 m | 1.9 m | 2.5 cm | 60 k |
| `hedge_shrub` | shrub, self-organizing | dense small-leaved bush that fills and stops at a clip volume | 10 | 1.4 m | 1.4 m | 2.5 cm | 40 k |
| `cedar_hedge` | conifer, self-organizing | white cedar for clipped rows: flat sprays of scale leaves, green from the ground up; size in the envelope of `examples/hedges/section.toml`, 0.8 m of hedge | 14 | 1.9 m | 1.1 m | 7 cm | 870 k |
| `white_cedar_like` | conifer | white cedar as a free garden tree: narrow cone of flat sprays, dense to the ground ([White cedars](#white-cedars)) | 15 | 4.2 m | 1.6 m | 11 cm | 13 k |
| `globe_cedar_like` | conifer | dwarf white cedar: a globe of sprays | 9 | 0.9 m | 0.9 m | not drawn | 11 k |
| `dome_cedar_like` | conifer | dwarf white cedar: a low, dense cushion, wider than tall | 9 | 0.7 m | 1.1 m | not drawn | 13 k |
| `old_cedar_hedge_like` | conifer | white cedar in a tall old hedge: a wall with an uneven face and top, 0.8 m of hedge | 18 | 3 m | 1.8 m | 7 cm each | 50 k |
| `wild_cedar_like` | conifer | old wild white cedar: irregular crown, two trunks, bare below | 45 | 9 m | 7 m | 27 cm each | 38 k |
| `envelope_tree` | broadleaf tree, self-organizing | crown that fills an envelope, by default an ellipsoid (markers and light) | 25 | 9.5 m | 7.5 m | 0.27 m | 680 k |
| `excurrent_conifer_broomed` | conifer with guests, self-organizing | `excurrent_conifer` whose swollen branches bear one to three yellow witches' brooms ([Guests](#guests-mistletoe-and-witches-brooms)) | 30 | 17.5 m | 9 m | 0.25 m | 285 k |
| `fir_broom` | guest | witches' broom: a dense tuft of erect shoots with short yellowish needles | 8 | 0.85 m | 0.75 m | 1 cm | 51 k |
| `mistletoe_like` | guest | globe of forking green stems with pairs of strap leaves | 8 | 1 m | 1.1 m | 1 cm | 36 k |
| `ivy_like` | climber, self-organizing, adhesive | climbs a wall and fans out over it, wraps over its top and around a window; creeps on open ground. Size on the wall of `examples/climbing/window_wall.toml` | 16 | 4.1 m | 5.8 m | 6 cm | 65 k |
| `vine_like` | climber, self-organizing, tendril | climbs a post with coiled tendrils, runs along the beams of a pergola; size on `examples/climbing/pergola.toml` | 10 | 2.9 m | 3 m | 3.5 cm | 18 k |
| `wall_creeper_like` | climber, self-organizing, adhesive | climbs a wall fast in long fanning shoots with broad lobed leaves, Boston-ivy-like; size on the wall of `examples/climbing/window_wall.toml` | 10 | 4.1 m | 5.3 m | 6 cm | 55 k |
| `creeper_like` | ground cover, self-organizing, adhesive | stems running out level over the ground and over rocks, small leaves facing up; on open ground | 12 | 5 cm | 4.4 m | 2 cm | 100 k |
| `oak_like_rooted` | broadleaf tree with roots | `oak_like` over a tap root among long near-horizontal roots ([Roots](roots.md)) | 60 | 13 m | 16.5 m | 0.8 m | 855 k |
| `maple_like_rooted` | broadleaf tree with roots | `maple_like` over a heart root system: oblique roots in a rounded mass | 45 | 13 m | 12 m | 0.65 m | 1 035 k |
| `spruce_like_rooted` | conifer with roots | `spruce_like` over a plate root system with sinkers, the primaries showing at the trunk base | 45 | 20.5 m | 9.5 m | 0.35 m | 585 k |
| `palm_like_rooted` | palm with roots | `palm_like` over a dense tuft of thin fibrous roots | 25 | 7 m | 5.5 m | 0.2 m | 48 k |
| `kelp_like` | giant kelp, aquatic | holdfast of branched haptera, a dozen buoyant fronds of ruffled blades each with a float, a canopy spreading on the surface; in 10 m of water | 14 | 10 m | 16 m | 4 cm | 51 k |
| `bull_kelp_like` | bull kelp, aquatic | one whip-like stipe swelling upwards, a single large float at the surface, a tuft of long ruffled blades trailing on it | 12 | 10 m | 5.6 m | 2 cm | 3.2 k |
| `seagrass_like` | seagrass meadow, aquatic | a branching rhizome under the sand, a ramet of arching strap leaves at each node | 10 | 0.8 m | 3.3 m | | 11 k |
| `ribbon_grass_like` | tape grass, aquatic | rosettes of long twisted ribbons on runners, the longest reaching the surface | 8 | 0.9 m | 3.7 m | | 6.1 k |
| `waterweed_like` | waterweed, aquatic, self-organizing | slender stems in whorls of three small leaves, growing most near the surface and spreading under it in a mat | 12 | 1.4 m | 0.8 m | | 52 k |
| `water_lily_like` | water lily, aquatic | a thick rhizome bearing crowns of long petioles, each ending in a notched pad floating on the surface | 7 | 0.95 m | 1.8 m | 5 cm | 2.6 k |
| `sargassum_like` | Sargassum, aquatic | branched axes clothed in narrow toothed blades, a gas bladder at the base of each | 10 | 1.5 m | 0.5 m | | 42 k |
| `staghorn_coral_like` | stony coral, aquatic, self-organizing | thick forking branches with rounded tips spreading like antlers; no leaves | 10 | 0.9 m | 0.8 m | 7 cm | 6 k |
| `table_coral_like` | table coral, aquatic | a stout stalk under a level plate of thin forking branches | 10 | 0.4 m | 1.5 m | 11 cm | 29 k |
| `sea_fan_like` | gorgonian, aquatic | a flat fan of fine branches across the current | 12 | 1 m | 0.7 m | 2.6 cm | 21 k |
| `tube_sponge_like` | sponge, aquatic | a few upright tubes, each open in a wide osculum | 8 | 0.5 m | 0.23 m | 7 cm | 2 k |
| `barrel_sponge_like` | sponge, aquatic | one massive open barrel with a deep cavity | 20 | 1.1 m | 0.84 m | 0.6 m | 2.3 k |
| `aloe_like` | succulent, indoor | rosette of thick tapering grey-green leaves | 2 | 0.45 m | 0.55 m | | 1.5 k |
| `areca_palm_like` | palm, indoor | dense clump of arching feather fronds on yellowish stalks | 2 | 1.7 m | 1.85 m | | 19 k |
| `banana_like` | herb, indoor | thick false trunk under a crown of very large leaves torn along their veins | 2 | 2.2 m | 3 m | | 0.8 k |
| `bird_of_paradise_like` | herb, indoor | long stalks, each with a large oblong folded leaf | 2 | 1.55 m | 1.8 m | | 0.9 k |
| `boston_fern_like` | herb, indoor | mound of arching sword-shaped fronds hanging below their base | 2 | 0.7 m | 1.4 m | | 17 k |
| `calathea_like` | herb, indoor | thin stalks holding round leaves striped in silver | 2 | 0.55 m | 1.1 m | | 1.4 k |
| `corn_plant_like` | cane, indoor | three woody canes, each under a fountain of strap leaves with a yellow stripe | 2 | 1.1 m | 0.95 m | | 0.7 k |
| `dragon_tree_like` | cane, indoor | thin bare canes with tufts of narrow leaves edged in red | 2 | 1.2 m | 1 m | | 1.2 k |
| `dumb_cane_like` | cane, indoor | stout green stems with large leaves splashed with ivory | 2 | 0.75 m | 1.05 m | | 0.6 k |
| `echeveria_like` | succulent, indoor | flat rosette of thick pale blue-green leaves | 2 | 7 cm | 14 cm | | 2.6 k |
| `elephant_ear_like` | herb, indoor | thick stalks holding very large heart-shaped leaves | 2 | 1 m | 1.7 m | | 0.8 k |
| `fiddle_leaf_fig_like` | broadleaf, indoor | straight stems with large fiddle-shaped leaves | 2 | 1.55 m | 1.05 m | | 1.4 k |
| `jade_plant_like` | succulent, indoor | miniature tree with thick stems and small thick leaves | 6 | 0.4 m | 0.5 m | | 19 k |
| `monstera_like` | herb, indoor | long stalks holding large heart-shaped leaves with holes and splits | 2 | 0.75 m | 1.75 m | | 0.9 k |
| `moth_orchid_like` | flower, indoor | few broad leaves, arching stalks of wide flat pink flowers | 2 | 0.6 m | 0.6 m | | 3.9 k |
| `parlor_palm_like` | palm, indoor | tuft of short feather fronds on thin stalks | 2 | 0.65 m | 1.35 m | | 7.0 k |
| `peace_lily_like` | flower, indoor | clump of stalked pointed leaves under white spathes | 2 | 0.55 m | 0.95 m | | 1.7 k |
| `philodendron_like` | trailing vine, indoor | shoots of dark heart-shaped leaves hanging below their base | 2 | 1.15 m | 1.6 m | | 8.7 k |
| `pilea_like` | herb, indoor | round leaves held near their middle on long stalks | 2 | 19 cm | 0.35 m | | 0.2 k |
| `pothos_like` | trailing vine, indoor | shoots of marbled heart-shaped leaves hanging below their base | 2 | 1.1 m | 1.4 m | | 5.3 k |
| `rubber_plant_like` | broadleaf, indoor | upright stems with a spiral of dark glossy leaves | 2 | 1.15 m | 0.9 m | | 1.4 k |
| `snake_plant_like` | herb, indoor | stiff upright sword leaves banded in grey-green | 2 | 0.95 m | 0.35 m | | 0.4 k |
| `spider_plant_like` | herb, indoor | fountain of narrow arching leaves with a white stripe | 2 | 0.45 m | 0.75 m | | 1.1 k |
| `umbrella_plant_like` | shrub, indoor | stems with wheels of eight glossy leaflets | 2 | 1.05 m | 0.65 m | | 9.2 k |
| `weeping_fig_like` | broadleaf tree, indoor | small standard tree with thin arching branches and hanging leaves | 7 | 1.75 m | 1.5 m | | 52 k |
| `zz_plant_like` | herb, indoor | thick arching stalks with two ranks of glossy leaflets | 2 | 0.8 m | 1.1 m | | 4.5 k |

`broadleaf`, `conifer` and `shrub` are the generic presets; the three files of the same
names in `crates/arbrume-grow/tests/data/` are older starter species kept as test
fixtures of the growth engine.

## How the presets are built

The [climbing presets](#climbing-presets), `waterweed_like`, `staghorn_coral_like`,
`excurrent_conifer_broomed` and the [self-organizing presets](#self-organizing-presets) grow
in the self-organizing mode; the others use the parametric growth mode ([Growth](growth.md)). All use
the foliage and bark of the mesher ([Meshing](mesh.md)). In the parametric presets a few devices recur:

- **Crown shape** is the `axis_length` curve of order 1 over the height of the trunk,
  with `apical_dominance` for cones, a narrow `branching_angle` and an upward
  `gravitropic_setpoint` for columns, a set-point near 180 on the higher orders for
  weeping forms, and a set-point that rises along the limbs for the flat top of the
  umbrella. The curve starts short at the base: the lowest positions only exist on young
  trees, whose first branches are small. The trunks of the spruce, the larch and
  `conifer` have an `axis_length` they never reach within their age range, and their
  branches start slowly (`shoot_length` of order 1): a trunk that stops while the top
  branches go on growing ends in a flat top.
- **Foliage** is carried by twigs (`[foliage.twig]`), several leaves on a stem, placed
  at two to four positions around each node of the last few growth units of every
  axis. The graph stops at fine branches; the twigs stand for the leafy shoots. Conifer
  twigs are whole branchlets or needle-clad shoots with fins for their bulk. The broadleaf
  trees other than the willow and the acacia, and the shrubs, hold their leaves in clumps
  (`clumping = 0.6`, `clump_size` 1 m, 0.4 m for shrubs) and darken the inner ones
  (`inner_shade = 0.5`).
- **Trunks** use the pipe model where the crown divides into limbs (maple, oak, willow,
  acacia) and the tapered model where one trunk runs to the top. The pipe presets of broadleaf
  trees pair an exponent of 2.55 to 3 and a thick tip, for limbs that stay thick far from the
  trunk, with a `tip_thinning` that brings the twigs back to 5 to 7 mm in radius.
- **Fronds** of the palm are branches with a `branch_lifespan` of a few cycles whose
  insertion angle grows with their age (`aging_angle`); their leaflets are the leaves.
  The fronds of the fern and the leaves of the rosette are stems rising from the ground.
- **Bark** has a `young_color` for thin axes: dark twigs on the white birch, orange
  limbs on the pine, green stalks on the palm.
- **Leaf colours** are linear reflectances. Over the green presets the red is about 0.48
  and the blue 0.30 of the green (geometric means), between the pure greens of a paint box
  and the "foliage" patch of the ColorChecker chart, sRGB (87, 108, 67), whose ratios are
  0.64 and 0.37. The midpoint was chosen by eye on renders.
- **Textures** ([Textures](textures.md)) come from `[bark].pattern` and the `venation`
  and `margin` of `[foliage]`: smooth bark with lenticels on the birch, sapling, bamboo,
  beech-like forest-grown broadleaf and the ringed palm (lenticels stretched into bands),
  furrowed bark on the oak, maple, poplar, willow, acacia and the generic broadleaves,
  plated bark on the pine, larch, spruce and conifers, fibrous bark on the cypress and the
  shrubs, peeling bark on the spreading decurrent tree. Leaves: lobed oak leaves,
  palmate lobed maple leaves, serrate birch, willow and broadleaf leaves, crenate poplar
  and beech leaves, parallel veins on the bamboo, palm and cypress, open venation on the
  spreading decurrent tree, and needles with two opaque variants and the spray of their
  fins on the conifers. Trees use 512 texel bark and leaves, shrubs and needles 256, herbs
  less.

## Grasses and flowers

The grasses, sedges and flowering herbs from `meadow_grass_like` to `lily_of_the_valley_like`
in the table are clumps or small patches for the ground of a scene, one model each, to be
scattered at ages 1 to 3 cycles. Their `variation.weight` is 0, so random mixes are
unchanged. The seven grasses and sedges from `fescue_like` on and the fifteen plants after
them have a `[flowers]` table ([Flowers and grass heads](flowers.md)); `meadow_grass_like`,
`wood_sedge_like` and `beach_grass_like` are leaves only. Sizes include the heads.

Leaves of a rosette grow from a very short first growth unit, so a leafy base and a bare
stalk are one axis. The names say which plant was in mind; the proportions and colours were
set by eye, not from herbarium data.

## Houseplants

The presets from `aloe_like` to `zz_plant_like` at the end of the table are common indoor
plants without their pots. [Houseplants](houseplants.md) gives the rule of each habit, the
botanical sizes and their sources, and the leaf fields for hearts, holes, succulent leaves and
variegation.

## Aquatic presets

`kelp_like`, `bull_kelp_like`, `seagrass_like`, `ribbon_grass_like`, `waterweed_like`,
`water_lily_like`, `sargassum_like` and the corals and sponges `staghorn_coral_like`,
`table_coral_like`, `sea_fan_like`, `tube_sponge_like` and `barrel_sponge_like` have an
`[aquatic]` table ([Underwater plants](underwater.md)): they grow under the water of
their surroundings, or in still water as deep as their `aquatic.water_depth` (10 m for
the kelps, 0.9 to 1.5 m for the pond plants, 3 to 20 m for Sargassum and the reef). Heights in the
table of presets are those of the surface in that water; widths include the canopy,
the pads and, for the meadows, the spread of the rhizome. Their `variation.weight` is 0:
an aquatic plant is only itself in water, so the random sampler leaves them out and the
random mix is unchanged; scenes that provide water draw them by name
(`examples/underwater/`). Their ages: `kelp_like` 8 to 20, `bull_kelp_like` 6 to 16,
`seagrass_like` 6 to 14, `ribbon_grass_like` 5 to 12, `waterweed_like` 8 to 16,
`water_lily_like` 4 to 9; those of the others are in [Underwater plants](underwater.md#presets).

## Guests: mistletoe and witches' brooms

A species can list plants that live on its branches, one `[[guests]]` table per kind:

```toml
[[guests]]
species = "fir_broom"    # a preset
probability = 0.2        # one plant in five bears some
count = [1, 3]
height = [0.25, 0.75]    # of the height of the host
along = [0.25, 0.75]     # of its branch, from base to tip
branch_radius = 0.008    # thinnest branch that bears one, in meters
age = [5, 10]
scale = [0.7, 1.5]
upright = 0.9            # 1 stands up, 0 points away from the trunk
swelling = 0.9           # widening of the branch, as a fraction of its radius
```

`fir_broom` is the broom that the rust fungus *Melampsorella caryophyllacearum* makes
silver fir grow: a swollen branch with an upright bush of short, thick, yellowish needles
all around the shoots, lost every year. `mistletoe_like` is for broadleaves. The seed of
the plant places the guests. Each is grown alone from its own preset, takes nothing from
its host, and is meshed after it at the same quality as parts of its own; baked wind moves
it with its branch. Guests are on the last frame of a growth sequence only, and a guest's
own `[[guests]]` are not read. A species without the table is generated as before. The
default is one guest on every plant, `height = [0.3, 0.9]`, `along = [0.2, 0.9]`,
`age = [6, 10]`, `scale = [0.8, 1.2]`, `upright = 0.7` and `swelling = 0.5`.

The three presets have a weight of 0, so that random mixes do not draw them.

## Climbing presets

`ivy_like`, `vine_like`, `creeper_like` and `wall_creeper_like` have a `[climbing]` table
([Climbing plants](climbing.md)): their shoots hold the blocking volumes of the
surroundings and the ground. Their `variation.weight` is 0, so the random sampler never
draws them: a climber needs a support to be itself, and giving every random plant a wall
would change the random set. Generated without surroundings they creep as a ground cover.

## Clumps, low forks and great limbs

`birch_clump_like`, `low_forked_maple_like` and `old_oak_like` start from `birch_like`,
`maple_like` and `oak_like` and use the growth parameters for
[clumps and low forks](growth.md#forks-relays-and-stems) and
[crooked limbs](growth.md#crooked-limbs): `stem_lean` and `stem_crowding` spread the trunks and
turn their crowns outwards, `length_dominance` makes a few limbs outgrow the others, and
`meander_angle` gives them elbows. Their branches thin out into longer, uneven twigs
(`geometry.tip_thinning`, `foliage.irregularity`; [Meshing](mesh.md)). Set `growth.stems` from 2 to 5 for
other clumps. Their `variation.weight` is 0, as is that of `skirted_spruce_like`, so random mixes are unchanged.

## The three spruces

`spruce_like` has boughs that sweep down under hanging branchlets, as Norway spruce does.
`ascending_spruce_like` has the habit of a white or a blue spruce: its boughs rise
steeply near the top, open to nearly level at the foot as they age (`aging_angle`, with a
`branch_lifespan` beyond the ages of the species so that none is shed), and bear a second
order of side shoots. `foliage.size_with_age` gives its new wood short twigs, so that the
leader stays pointed and one file serves a tree of 14 years (6 m, 60 k triangles) and one
of 40. Its `variation.weight` is 0: the random sampler leaves it out.

`skirted_spruce_like` is the same tree with six boughs to a whorl instead of five, more and longer side
shoots that hang (set-point 140 degrees on order 2) and boughs of more even length. They close the gaps
between the low boughs, for half as many triangles again.

In an envelope that reaches the ground, `growth.bare_base` sets the height of its clear
trunk, as for any preset ([Growth](growth.md#what-the-gradient-curves-do-in-this-mode)).

## White cedars

`white_cedar_like`, `globe_cedar_like`, `dome_cedar_like`, `old_cedar_hedge_like` and
`wild_cedar_like` stand for white cedar (*Thuja occidentalis*) as it is planted around houses and as
it grows wild. A leaf is a whole spray, drawn on a bent card of four triangles
(`margin.kind = "spray"`, [Textures](textures.md)) and turned towards a vertical plane
(`foliage.on_edge`), with tips that hang (`margin.droop`, `foliage.curvature_deg`). One order of
branches carries them, so a plant costs few triangles.

| Preset | Age | Height |
|---|---|---|
| `white_cedar_like` | 5 to 22 | 1.5 to 6 m |
| `globe_cedar_like` | 5 to 12 | 0.6 to 0.9 m, to 1.2 m at scale 1.3 |
| `dome_cedar_like` | 4 to 12 | 0.4 to 0.7 m |
| `old_cedar_hedge_like` | 7 to 24 | 1.4 to 4 m |
| `wild_cedar_like` | 20 to 60 | 4 to 13 m |

`foliage.winter` sets the cold-season colour, strongest on the exposed sprays: 0.4 is the olive to yellow-green
of late autumn and of plants in shade, 0.9 the gold to bronze of a plant in full sun in midwinter.
`foliage.plant_variation` sets how much neighbours differ in colour. The `variation.weight` of the five presets is 0, so random mixes are unchanged.

**Old hedge.** Unlike `cedar_hedge`, `old_cedar_hedge_like` needs no envelope: its sprays run into those of
its neighbours. Stand plants of different seeds 0.8 m apart along a line, at one age. The ends of the row are
round. Use `cedar_hedge` for a freshly clipped hedge with a flat face.

**Brightness.** Most of a crown of sprays is in the shadow of other sprays, and a renderer without light
bounced from leaf to leaf draws those parts nearly black. The leaf colours of these presets are therefore lighter
than a measured leaf, and `foliage.base_shade`, `inner_shade` and `brightness_variation` are low. The
vertex colour times the texture times the base colour is about 0.15 to 0.19 in green; lower `foliage.color` and
`foliage.winter_color` for a renderer that follows several bounces of light.

The lowest sprays hang up to about 0.2 m under the base of the plant, so that they meet uneven ground.
The stems of the globe and of the dome are hidden by the sprays and not drawn (`bark.drawn = false`).

Proportions follow published sizes: the species reaches 12 to 15 m with a narrow, almost columnar crown, its
trunk often divided, and keeps its branches to the ground in the open ([Fire Effects Information
System](https://research.fs.usda.gov/feis/species-reviews/thuocc)); hedge and screen cultivars are 3.7 to 4.6 m tall
and 0.9 to 1.2 m wide ('Smaragd') or 6 to 7.6 m and 2.1 to 2.4 m ('Nigra'), globes 0.9 to 1.2 m ('Hetz Midget') or
0.3 to 0.6 m ('Danica') both ways ([Iowa State
University](https://yardandgarden.extension.iastate.edu/article/2004/6-25-2004/arborvitae.html)). The foliage is dull
yellow-green in flat fan-shaped sprays, the bark red-brown, greying, in long fibrous strips
([Gymnosperm Database](https://conifers.org/cu/Thuja_occidentalis.php)); in winter it turns yellowish green to
brown ([University of Connecticut](https://plantdatabase.uconn.edu/detail.php?pid=500)). Spray size, branch angles
and crown density were set by eye.

## Rooted presets

`oak_like_rooted`, `maple_like_rooted`, `spruce_like_rooted` and `palm_like_rooted` are
their base presets with a `[roots]` table ([Roots](roots.md)) of the tap, heart, plate
and fibrous habits; the oak lengthens its roots for its size and the spruce shows the
upper side of its primaries near the trunk (`exposed = 0.4`). Their shoots are those of
the base presets, lowered so that the first node of the trunk is on the ground. Their
`variation.weight` is 0, so random mixes are unchanged. Heights and widths in the table
of presets are those of the shoots; triangles include the roots.

## Self-organizing presets

These presets set `growth.mode = "self_organizing"`: their buds compete for light, their
shaded branches are shed, and they respond to the surroundings given to the generator
(an envelope, obstacles, the shade of neighbours). Their habit comes from a few
parameters of `[growth.self_organization]` rather than from length curves:

| Preset | Sensing | Allocation | What sets the habit |
|---|---|---|---|
| `open_grown_broadleaf` | shadow | Borchert-Honda | `axis_bias` from 0.505 to 0.52 on the trunk and 0.53 on main limbs, a low `shedding_threshold` (0.02), no bud on the lowest tenth of the trunk |
| `forest_grown_broadleaf` | shadow | Borchert-Honda | `axis_bias` 0.55 on the trunk, `shedding_threshold` 0.052, narrow branching angles, no bud on the lowest tenth of the trunk |
| `excurrent_conifer` | shadow | priority | apical control on the trunk and the branches, whorls at the end of each growth unit, an `axis_length` of order 1 that shortens towards the top |
| `spreading_decurrent` | shadow | Borchert-Honda | `axis_bias` 0.42 on the trunk, a set-point near horizontal with a strong `tropism_weight`, a small `environment_weight` |
| `thicket_shrub` | shadow | Borchert-Honda | seven stems, `axis_bias` 0.47, a light shadow (`shadow_strength` 0.1 over 4 layers) |
| `hedge_shrub` | shadow | Borchert-Honda | five stems, decussate buds, an even lighter shadow so that buds stay alive inside a clipped volume |
| `cedar_hedge` | shadow | Borchert-Honda | three stems with level branches from the ground, a very light and shallow shadow (`shadow_strength` 0.008 over 2 layers) so that the base stays green |
| `envelope_tree` | both | Borchert-Honda | markers in the envelope, `environment_weight` 0.35 |

In these files `axis_length` and `shoot_length` are limits (where an axis stops, how long
one shoot can be), not what the plant is drawn from. The sizes in the table of presets
are those of plants on open ground; the same seed in other surroundings gives another
plant. The crowns of `hedge_shrub`, `cedar_hedge` and `envelope_tree` are the ones to give an envelope
to: in a tight envelope the species with a dense shadow thin out, because light only
comes from above and their lit surface is the part that is clipped.

**Clipped hedges.** `cedar_hedge` is made for the `hedge` envelope
([Surroundings](growth.md#surroundings)), wider at the ground than at the top, as cedar
hedges are trimmed so that light reaches their base. One plant fills one section as long as
the distance between plants, 0.8 to 1 m, and its two ends are cut flat. A hedge is a few
sections of different seeds set end to end along its path, each turned by 0 or 180 degrees:

```sh
arbrume gen --species cedar_hedge --count 4 --age 14 --scale 1 \
    --surroundings examples/hedges/section.toml --out out/hedge
```

The plants reach the top of a hedge 1.1 m high at age 8, 1.5 m at 12, 1.8 m at 14, 2.4 m at 20
and 3 m at 30, and hardly change once they fill it, so a greater age does no harm. Keep `--scale 1`:
the envelope does not scale with the plant. Its `variation.weight` is 0, so the random
sampler leaves it out. Without an envelope it is a round bush, 1.5 m high and 2.5 m wide at age 8.

**The parametric presets in the self-organizing mode.** The other presets are
parametric, and a caller can still grow one in the self-organizing mode with the
override `growth.mode = "self_organizing"`, so that it follows an envelope, avoids
obstacles and shares light in a stand without a species file of its own. Twenty-seven
of them (the trees and shrubs, `oak_like_rooted`, `maple_like_rooted`,
`spruce_like_rooted`, `bamboo_like`, `fern_like`, `palm_like` and `sapling`) carry a
`[growth.self_organization]` table for that case, ignored in their own parametric mode:
`resource_coefficient`, `axis_bias` and `shadow_strength` were searched on a grid so that
a plant grown alone in the self-organizing mode, at the middle of the age range, has
within about 15 % of the triangles, height and width of the parametric plant (the
default table gave 5 to 70 % of the triangles); the test checks live leaf sites, which
follow the triangles. `oak_like` stays about 20 % taller and
`poplar_like` 14 % sparser. A large `resource_coefficient` (up to 45) lets most buds
flush every cycle, so the plant fills the limits of its curves; it also makes it less
sensitive to shade, so a shaded plant keeps more of its height. To get the plasticity
of the default table back, override these three keys (`resource_coefficient = 2`,
`axis_bias = 0.5`, `shadow_strength = 0.2`). The test
`crates/arbrume-gen/tests/self_organizing_presets.rs` keeps the two modes alike.

Scenes to try (`--surroundings` takes the TOML file of the surroundings, see
[Command line](cli.md)):

```sh
# a tree next to a wall: the crown leans away and nothing enters the wall
arbrume sheet --species open_grown_broadleaf --ages 12,22 --azimuths 0,90 --surroundings wall.toml --out wall.png
# two trees sharing their light
arbrume sheet --species open_grown_broadleaf --ages 15,25 --row 2 --spacing 5 --out pair.png
# a crown in an envelope, and a hedge row clipped to a box
arbrume sheet --species envelope_tree --ages 10,18,28 --surroundings cone.toml --out cone.png
arbrume sheet --species hedge_shrub --ages 5,9,14 --row 5 --spacing 0.8 --surroundings box.toml --out hedge.png
```

## Age

A plant keeps growing until every axis has reached its full-grown length, which for the
trees takes longer than the oldest age of their range; beyond that the plant no longer
changes. Each preset states the range of ages it is meant for in `[variation]`:

| Preset | Ages | Preset | Ages |
|---|---|---|---|
| `acacia_like` | 24 to 45 | `oak_like` | 30 to 70 |
| `bamboo_like` | 3 to 10 | `palm_like` | 6 to 30 |
| `birch_like` | 10 to 45 | `pine_like` | 14 to 52 |
| `broadleaf` | 16 to 50 | `poplar_like` | 10 to 40 |
| `conifer` | 10 to 50 | `rosette_herb` | 1 to 2 |
| `cypress_like` | 10 to 40 | `sapling` | 3 to 8 |
| `fern_like` | 2 to 4 | `shrub` | 4 to 14 |
| `larch_like` | 15 to 50 | `spreading_shrub` | 4 to 12 |
| `maple_like` | 18 to 50 | `spruce_like` | 12 to 50 |
| `clump_grass_like` | 1 to 3 | `upright_shrub` | 5 to 16 |
| `bed_perennial_like` | 1 to 5 | `willow_like` | 24 to 50 |
| `envelope_tree` | 12 to 22 | `open_grown_broadleaf` | 10 to 25 |
| `excurrent_conifer` | 12 to 34 | `spreading_decurrent` | 10 to 30 |
| `forest_grown_broadleaf` | 15 to 45 | `thicket_shrub` | 5 to 11 |
| `hedge_shrub` | 5 to 10 | `ivy_like` | 8 to 20 |
| `vine_like` | 6 to 14 | `creeper_like` | 6 to 14 |
| `wall_creeper_like` | 8 to 20 | `cedar_hedge` | 8 to 30 |
| `oak_like_rooted` | 30 to 70 | `maple_like_rooted` | 18 to 50 |
| `spruce_like_rooted` | 12 to 50 | `palm_like_rooted` | 6 to 30 |
| `ascending_spruce_like` | 12 to 50 | `skirted_spruce_like` | 12 to 50 |
| `birch_clump_like` | 12 to 40 | `low_forked_maple_like` | 20 to 55 |
| `old_oak_like` | 35 to 80 | `white_cedar_like` | 5 to 22 |
| `globe_cedar_like` | 5 to 12 | `dome_cedar_like` | 4 to 12 |
| `old_cedar_hedge_like` | 7 to 24 | `wild_cedar_like` | 20 to 60 |

Below its range a tree is a thin sapling with little foliage, which is why the ranges of
the spreading trees start late. Node counts need not grow with age: a `bare_base` and a
`branch_lifespan` remove the lowest branches as the trunk lengthens, as self-pruning
does. A self-organizing preset has no full-grown state set in advance: it grows as long
as its buds find light below the limits of `axis_length`, and past its range of ages the
shrubs turn leggy and the trees very large.

## Variation

The `[variation]` table of a species says how individuals differ ([Core](core.md)):

```toml
[variation]
age = [25, 70]          # ages worth generating, in growth cycles
scale = [0.85, 1.2]     # overall scale factors
weight = 1.0            # relative frequency in a random mix

[variation.jitter]      # relative half-width of a random factor per parameter
"growth.axis_length" = 0.15
"growth.branching_angle" = 0.12
"foliage.color" = 0.1
```

`Species::varied(seed, index)` returns an individual: each jittered parameter is
multiplied by a factor drawn uniformly within its half-width and clamped to its domain,
with one factor per branching order for curves and one per channel for colours. The
presets jitter lengths, angles, tropism, crookedness, trunk girth, leaf size and the
colours of leaves and bark; the self-organizing ones also jitter `axis_bias`, the
`resource_coefficient` or the `shedding_threshold`, by a few percent, since the habit is
sensitive to them.

`arbrume gen --random` and `arbrume_gen::RandomSampler` draw a preset by weight, an age
and a scale in its ranges and an individual, all from `(seed, index)`
([Command line](cli.md)).

## Triangle budgets

The foliage budget of a preset is set by three numbers: `foliage.per_node` and
`foliage.density` (twigs per node) and `foliage.twig.leaves`. At the top of its age range a
broadleaf tree of the library has 13 000 to 39 000 leaf sites (4 000 to 6 000 for the willow
and the acacia, 83 000 to 93 000 for the forest-grown tree, whose `clumping` drops most of them),
each bearing a twig of 8 to 16 leaves unless `clumping` thins it out; a conifer has 10 000 to
21 000 branchlets (4 000 for the cypress, 11 000 for the excurrent conifer), each with 8 to 18 needles and up to four fins. At full quality
that is 100 000 to 1 200 000 triangles (1 300 000 with roots), half to two thirds of it at the
middle of the age range;
`MeshOptions::with_quality` and the
budget of the random sampler bring a plant to a chosen size by keeping a fraction of the
twigs, enlarged to preserve the leaf area.

## Adding a preset

To share species without changing Arbrume, put them in a species pack instead
([Species packs](packs.md)): `arbrume pack add-species` copies a preset or a species
file into a pack, whose species are then named `pack_id/name`.

Drop `<name>.toml` in `crates/arbrume-gen/species/`, add its line to `PRESETS` in
`crates/arbrume-gen/src/presets.rs` (kept sorted) and its row to the table above. The
tests then grow it at three ages of its range, mesh it, export it and check that its
jitter gives valid individuals. Look at it before committing:

```sh
arbrume gen --species <name> --count 6 --age-range 10..40 --thumb 384 --out look
```
