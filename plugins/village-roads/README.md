# village-roads

Paths run between neighbouring villages. Find one village, pick a road leading out of it, and follow it to the next.

## Finding your way

- **Signs at the village center.** Each road leaving a village gets a sign on its line, 4 to 20 blocks out from the center, facing back towards it. Stand at the center and look around: every sign is in the direction of a village you can walk to. It reads, for example:

  ```
  Road to village
  north-east
  412 blocks
  300 -120
  ```

  The distance is between the two village centers, and the last line is where the other village is. The text glows, so it can be read at night, and the signs are waxed so nobody edits them by accident.
- **Lantern posts along the roads,** every 32 blocks just beside the path. They tell the roads between villages apart from the village streets, and light the way at night.

## How it works

Plugins can't add anything to Pumpkin's world generation, so roads are painted in afterwards, into chunks near players. Every 2 seconds the plugin draws the roads in the closest undrawn chunks around each player and marks those chunks as done.

That only works because the game picks village locations from the world seed alone. The world is divided into squares of 34×34 chunks, and each square gets one try at a village, at a spot worked out from the seed. A village actually appears there if the biome allows one (plains, meadow, desert, savanna, snowy plains or taiga). So any chunk can work out which roads cross it without the land in between existing yet, and neighbouring chunks always agree on where a road goes.

Two villages get a road unless a third village is closer to both of them than they are to each other. That joins each village to its natural neighbours without long roads running alongside short ones.

Lantern posts follow the same idea: their spots are worked out from the road alone, so each chunk puts up the ones inside it. Signs are put up by the chunk the village starts in, once it and the chunks around it are loaded, so all of a village's signs go up together.

## `/roads`

Type `/roads` to see which way the nearest village and the nearest road are, for example `Nearest village: 412 blocks north-east (at 300 -120)`. It only reports villages and roads the plugin has already worked out, so it answers straight away, and right after the server starts it may not know any yet. The server log also shows each village the plugin finds and each chunk it draws roads in.

## Things to know

- **Roads are straight, 3 blocks wide, and at most 1000 blocks long.** Villages further apart than that, for example across an ocean, stay unconnected.
- **Only natural ground changes.** Grass, dirt and moss become dirt paths. Sand, stone, snow and similar ground becomes gravel. Grass, flowers, bushes, mushrooms and leaf litter on the road are cleared. Water gets an oak plank bridge level with the water surface, also over kelp, seagrass and lily pads. Houses, farms, village streets, tree trunks and anything else are left alone, so the road has small gaps there.
- **Existing worlds get roads too**, near wherever players go. A road can cut through a dirt or sand area a player built, because those look natural to the plugin.
- **Roads appear after a chunk loads**, so you may see them pop in at the edge of view.
- **Finding villages generates some chunks far from players.** To check a village spot's biome, the plugin loads that spot's chunk, generating it if needed. This happens once per spot and makes the world folder a little bigger. The first time you explore an area, roads can take a few minutes to show up, longer on a slow server or a debug build of Pumpkin, and the server may lag while it generates those chunks.
- **Only the overworld** gets roads.
- **Roads end at the corner of the village's starting chunk.** That's near the village center, but not exactly on it. The signs are measured from that corner too.
- **Signs go where people walk.** Along the first 20 blocks of each road, the plugin looks for solid ground with only air or plants above it, never water, and picks the first spot about as low as the lowest one. That keeps signs off roofs. If there's no such spot, for example in a lake, the road has no sign and the server log says so.
- **Signs stand in the village streets** when a road's line crosses one. Signs don't block anyone, so villagers and players walk through them.
- **Lantern posts only go on natural ground,** like the roads, and never within 32 blocks of either village. Where a post's spot is water, a building or a tree trunk, it's left out.
- **Worlds that already have roads** get the lantern posts and signs too, as players come near them again.

To adjust any of this, change the constants at the top of [`src/lib.rs`](src/lib.rs). `POST_SPACING` sets how far apart the lantern posts are, and `SIGN_NEAREST` and `SIGN_FURTHEST` set how far from the center signs can go. After changing how roads or posts are drawn, also change `DRAWN_KEY`, and for signs `SIGNS_KEY`, so places that were already done get done again.

## Build

```sh
cargo build --release -p village-roads
```

Then copy `target/wasm32-wasip3/release/village_roads.wasm` into your server's `plugins/` folder.

The village placement maths in [`src/layout.rs`](src/layout.rs) has unit tests. They need a native target, because the workspace builds for WebAssembly by default:

```sh
cargo test -p village-roads --target "$(rustc -vV | sed -n 's/host: //p')"
```
