# Rock and coasts

`arbrume-geology` makes layered rock and the coast that the sea cuts in it: cliffs that step
from bed to bed, coves with beaches, headlands, stacks, arches, and caves lit through a
sinkhole. A region is a TOML file, as a species is; the library has `algarve_like`.

```sh
cargo run --release -p arbrume-geology --example cove -- OUT 28 0.25
```

writes the meshes and maps of one cove of 340 by 280 m. The head of `examples/cove.rs`
describes the files.

```rust
use arbrume_geology::{Cliffs, Coast, Region, Rock, Surface};
use glam::{Vec2, Vec3};

let rock = Rock::new(&Region::named("algarve_like")?, 28)?;
let coast = Coast::cut(&rock, Vec2::ZERO, Vec2::new(340.0, 280.0), 0.5, |at| at.y > 190.0)?;
let cliffs = Cliffs::new(rock, coast)?;
let tiles = cliffs.mesh(Vec3::new(0.0, -10.0, 0.0), Vec3::new(340.0, 36.0, 280.0), 0.25);
let whole = Surface::joined(&tiles, 8.0); // drops loose pieces under 8 m, not fallen blocks
let sand = cliffs.sand(Vec2::ZERO, Vec2::new(340.0, 280.0), 0.5);
```

Lengths are in meters, Y is up, the sea is at `y = 0` and north is `-z`. Output depends on the
region, the seed, the box, the first shore and the size of the cells: larger cells let the sea
cut farther. With seed 7, a strip 60 m wide lost 75 m on average in cells of 0.5 m and
98 m in cells of 2 m, so keep one size for one coast. The sea cuts 320 cells at most, and a region
whose retreat is more than that is refused.

`Coast::cut_into` cuts land of your own instead: it takes a map of heights, and a function that
tells where the sea stands at the start (0), where the rock is as the region has it (1), and where
it is weaker, stronger or never gives way (`f32::INFINITY`). Raise the land to about the height of
the region along the shore first; lower ground wears faster, so valleys become coves.
`Rock::land` gives such heights.

## How it works

1. **Rock.** `Rock` is a stack of beds, each of a kind of the region with its own thickness,
   hardness and colour. The stack dips, folds and is shifted by faults. Joints and sinkholes
   full of soft sand cut through it. The stack is 280 m high and comes again above and
   below, so a place far down the dip has beds too.
2. **Coast in plan.** `Coast::cut` lets the sea work on a grid from the first shore, which the
   caller gives. Each step wears the cells that touch water, by the strength of the swell that
   reaches them over their resistance. Joints and fills go first; headlands shelter what is
   behind them.
3. **Roofs.** What the sea has cut keeps its roof where two walls stand close enough on one
   line through it, and where the vault leaves 3 m of rock on top. Elsewhere it opens to the
   sky, as every sinkhole that the sea has reached does.
4. **Sand.** The waves are followed from the open sea into the coves, slower in the shallows.
   Where they arrive last, sand lies highest: beaches fill the heads of coves and caves and
   their shorelines bend with the waves. Each 400 m of coast shares its own sand.
5. **Faces.** `Cliffs` is a solid given by the distance to its surface. The weather brings each
   bed back to its slope, hard beds stand out, and the waterline has a notch. Fins and stacks
   lose less, by their width, and the walls of a washed-out sinkhole hardly any.
6. **Fallen blocks** lie at the foot, many small and few large.

The method joins published ideas: erosion that reads layers (Cordonnier and others 2018),
retreat along the coast (Barkwith and others 2014; Payo and others 2017), and rock in three
dimensions only where a height map cannot hold it (Paris and others 2019). The strength of
the swell, the vaults and the way the sand is laid are simple rules, not a simulation of water.

## The Algarve

| Number | Value | Source |
|---|---|---|
| Height of the cliffs | 23 m, most are 15 to 25 m | Marques 2008 |
| Slope of the beach | 7.3 degrees | Teixeira 2016 |
| Depth of the notch | 0.7 to 1.9 m; 0.4 to 1.9 m measured | Terefenko and others 2018 |
| Reach of rock falls | half stop within 0.86 of the height | Teixeira 2016 |
| Colours | sampled from photographs in sun | |

The other numbers of the region, among them the resistances, the spacing of the joints, the
swarms of sinkholes and the widest roofs, are set by eye.

## Limits

- One sea level, no tide, no rain gullies on the faces.
- Beaches run small: over seeds 1 to 36 half are under 24 m wide and 80 m long, while surveyed
  ones are 20 to 60 m wide in coves of 150 to 300 m.
- The colour of a point is that of its bed; bands finer than the mesh are left to the shader,
  which gets the height in the stack of beds (`Skin::stratum`).
