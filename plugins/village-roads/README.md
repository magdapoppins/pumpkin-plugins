# village-roads

Paths run between neighbouring villages. Find one village, pick a road leading out of it, and follow it to the next.

## How it works

Plugins can't add anything to Pumpkin's world generation, so roads are painted in afterwards, into chunks near players. Every 2 seconds the plugin draws the roads in the closest undrawn chunks around each player and marks those chunks as done.

That only works because the game picks village locations from the world seed alone. The world is divided into squares of 34×34 chunks, and each square gets one try at a village, at a spot worked out from the seed. A village actually appears there if the biome allows one (plains, meadow, desert, savanna, snowy plains or taiga). So any chunk can work out which roads cross it without the land in between existing yet, and neighbouring chunks always agree on where a road goes.

Two villages get a road unless a third village is closer to both of them than they are to each other. That joins each village to its natural neighbours without long roads running alongside short ones.

## `/roads`

Type `/roads` to see which way the nearest village and the nearest road are, for example `Nearest village: 412 blocks north-east (at 300 -120)`. It only reports villages and roads the plugin has already worked out, so it answers straight away, and right after the server starts it may not know any yet. The server log also shows each village the plugin finds and each chunk it draws roads in.

## Things to know

- **Roads are straight, 3 blocks wide, and at most 1000 blocks long.** Villages further apart than that, for example across an ocean, stay unconnected.
- **Only natural ground changes.** Grass, dirt and moss become dirt paths. Sand, stone, snow and similar ground becomes gravel. Grass, flowers, bushes, mushrooms and leaf litter on the road are cleared. Water gets an oak plank bridge level with the water surface, also over kelp, seagrass and lily pads. Houses, farms, village streets, tree trunks and anything else are left alone, so the road has small gaps there.
- **Existing worlds get roads too**, near wherever players go. A road can cut through a dirt or sand area a player built, because those look natural to the plugin.
- **Roads appear after a chunk loads**, so you may see them pop in at the edge of view.
- **Finding villages generates some chunks far from players.** To check a village spot's biome, the plugin loads that spot's chunk, generating it if needed. This happens once per spot and makes the world folder a little bigger. The first time you explore an area, roads can take a few minutes to show up, longer on a slow server or a debug build of Pumpkin, and the server may lag while it generates those chunks.
- **Only the overworld** gets roads.
- **Roads end at the corner of the village's starting chunk.** That's near the village center, but not exactly on it.

To adjust any of this, change the constants at the top of [`src/lib.rs`](src/lib.rs).

## Build

```sh
cargo build --release -p village-roads
```

Then copy `target/wasm32-wasip3/release/village_roads.wasm` into your server's `plugins/` folder.

The village placement maths in [`src/layout.rs`](src/layout.rs) has unit tests. They need a native target, because the workspace builds for WebAssembly by default:

```sh
cargo test -p village-roads --target "$(rustc -vV | sed -n 's/host: //p')"
```
