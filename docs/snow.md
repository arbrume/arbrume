# Snow on the branches

Snow bends the branches of a plant that has finished growing. It is a pass of its own
(`arbrume_grow::snow`): the plant grows the same with or without it, and the result has the
same nodes, radii and leaves, moved and turned. The mesh, the wind data and every level of
detail are made from the bent plant. The snow itself is not drawn.

```sh
arbrume gen --species ascending_spruce_like --age 20 --snow 5 --out snowy
arbrume sheet --species ascending_spruce_like --ages 14,28 --snow 5 --out snowy.png
```

```python
tree = arbrume.generate("ascending_spruce_like", seed=2, age=20, snow=5.0)
stiff = arbrume.generate("oak_like", seed=2, age=30, snow={"load": 20.0, "young_modulus": 4e9})
```

```rust
let bare = generate(&species, &GenParams::new(2, 20))?;
let snowy = Generator::new().under_snow(&bare, &species, Snow::new(5.0))?;
```

`Generator::under_snow` starts from the plant without snow, so a program that keeps that
plant can put any amount on it, or none, without growing it again.

## Parameters

| Parameter | Command line | Default | Meaning |
|---|---|---|---|
| `load` | `--snow` | none | snow at rest on a level surface under the open sky, kg/m² |
| `young_modulus` | `--snow-modulus` (GPa) | 3 GPa | stiffness of the living branches, Pa |

1 kg/m² is 1 mm of water: about 1 cm of fresh snow at 100 kg/m³. The load is what stays
on a sheltered level surface, not what fell. The table is written to the metadata of the
file (`snow`). A batch config file takes `snow = { load = 5.0 }` at its top level.

By eye, on `ascending_spruce_like` from 14 to 28 years: 2 to 5 kg/m² level the boughs and
bring the tips down, and from 15 kg/m² on the boughs hang along the crown. A thick-limbed
broadleaf hardly moves at these loads.

## Method

**Where the snow rests.** The plan of the plant is divided into square columns. In each
one the pieces, internodes and leaf sites, are met from the top down. A piece that covers
the area $a$ of a column of section $A$, seen from above, holds the fraction
$1 - e^{-a/A}$ of the snow that reaches it. Upper branches so shelter lower ones, and a
column holds no more snow than fell on it. It is the exponential law of canopy
interception (Hedstrom and Pomeroy 1998) applied piece by piece. A needle-clad shoot
counts with its whole outline, since snow bridges the needles; other leaves count with the
area of their blades. A shoot that hangs shows little area and so sheds its snow.

**How much a branch bends.** Each internode is a cantilever of length $l$ and second
moment of area $I = \pi r^4/4$. It carries the mass $m$, the snow from there to the tips,
at the distance $R$ from its base, and turns down by the angle $\theta$ that balances

$$
\frac{E I}{l}\,\theta = m\,g\,R\,\sin(\alpha - \theta)
$$

where $\alpha$ is the angle between the unturned lever and the vertical. A branch never
turns past hanging. For a needle-clad shoot, $r$ is at least the radius of the stem drawn
by its twig. The weight of the wood is left out: the grown shape already carries it.

**Balance.** The levers change as branches bend, so the pass goes from base to tips 32
times, half of the way to the balance each time, and lets the snow fall again on the bent
plant every 4 steps. Compared with 256 steps on six plants, the nodes end on average
within 13 % of their displacement; single tips can be tens of centimeters off under
30 kg/m².

**What stays.** The stem stays as it grew when the plant has only one; several stems bend.
Roots do not move. The ground is the plane through the base of the plant: a branch that
reaches it lies on it, and that part stops pulling on the rest. Aquatic plants and climbers
take no snow.

## Sources and choices

- Cannell and Morgan (1987), *Young's modulus of sections of living branches and tree
  trunks*, Tree Physiology 3: 0.7 to 4.6 GPa for branches with bark of Sitka spruce,
  lodgepole pine, larch and birch. The default of 3 GPa is a choice inside this range.
- Schmidt and Pomeroy (1990), *Bending of a conifer branch at subfreezing temperatures*,
  Canadian Journal of Forest Research 20: the force that bends a branch by a given amount
  falls linearly from −12 °C to 0 °C. Raise `young_modulus` for deep cold.
- Hedstrom and Pomeroy (1998), *Measurements and modelling of snow interception in the
  boreal forest*, Hydrological Processes 12: exponential approach of the canopy to its
  largest load.
- Storck, Lettenmaier and Bolton (2002), Water Resources Research 38: a canopy of the Oregon
  mountains held up to about 40 mm of water.

These figures were read in abstracts and in later papers that cite them. Set by eye or by
choice: the default modulus, the columns twice as wide as the largest piece, the outline of
a needle-clad shoot, and the number of steps.

## Limits

- The radii of the plant decide its stiffness. A preset with very thin twigs bends too much.
- The ground is flat, whatever the soil or the terrain; snow lying on it is not counted.
- Leaves and twig templates turn with their node but do not bend. Guests keep their attitude.
- Branches do not touch each other: a bough does not rest on the one below.
- Neighbours of a stand do not shelter each other from the snow.

## In a game

Bake it: export the plant without snow and at one or two loads, each with its own levels
of detail, and choose by the weather. The pass takes about a tenth of a second for
a spruce of 10 000 nodes, and the mesh has to be built again after it, so it suits a loading
screen or a background thread, not every frame.
