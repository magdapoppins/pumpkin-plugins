# megacities

Villages full of homes, where every villager has a bed and every profession has someone doing it: armorer, butcher, cartographer, cleric, farmer, fisherman, fletcher, leatherworker, librarian, mason, shepherd, toolsmith and weaponsmith. Iron golems keep them safe, more of them the bigger the village.

It comes in two parts:

- **A datapack** that changes which buildings villages are made of. Homes come up three times as often, and the empty lots between buildings are gone. Every home brings one villager per bed, so more homes means more villagers, and each of them has a bed.
- **A plugin** that makes sure every profession is there and the village is guarded. Once a village has settled, it gives each profession nobody has yet to an unemployed villager and places that profession's workstation next to them. It also adds iron golems, one for every 10 villagers, spread out across the village.

## Setup

The datapack only shapes villages generated after it's installed, so set everything up before you create the world, or start a new one.

### 1. Prepare the server

You need a Pumpkin server built from the commit in the root [`Cargo.toml`](../../Cargo.toml), with v0.2 plugins switched on (see the [root README](../../README.md#requirements)), and two changes to the server itself.

**Required: profession changes must reach players.** At the pinned commit, when a plugin changes a villager's profession the server stores it but doesn't tell players. Villagers still work and trade, but they look unemployed. To fix it, make the villager case of `set_mob_data` in `crates/pumpkin-wasm-host-v0_2/src/mob.rs` go through `VillagerEntity::set_villager_data`, which is what the villager AI uses when a villager takes a job. Keep the villager's current type, from `villager_data.type_enum()`, and store the experience before calling it.

**Optional: bigger villages.** Village size is compiled into the server, so neither a datapack nor a plugin can change it. In your Pumpkin checkout, raise these two settings in each of the five `assets/datapack/data/minecraft/worldgen/structure/village_*.json` files:

| Setting | Vanilla | Largest that works |
| --- | --- | --- |
| `size` | 6 | 20 |
| `max_distance_from_center` | 80 | 116 |

Don't go above 116, even though Pumpkin accepts up to 128. A chunk only builds the parts of villages that start up to 8 chunks (128 blocks) away, and villages also need 12 blocks around their buildings to blend them into the land. Vanilla rejects anything over 128 including those 12 blocks, but Pumpkin doesn't check. At 128, houses at the edge of a village reach a chunk that never builds them, and they end in a straight cut along the chunk border.

Then regenerate and rebuild:

```sh
cargo run --locked -p pumpkin-codegen -- structures
cargo build --release -p pumpkin --features plugin-v0_2
```

`assets/datapack` is downloaded game data that git doesn't track. If it's ever downloaded again, redo the edit before you next run codegen.

### 2. Build the datapack into the world

[`make_datapack.py`](make_datapack.py) builds the datapack from your Pumpkin checkout's copy of the vanilla game data. That way this repository doesn't carry Mojang's files, and the building lists match your game version. It needs Python 3 and nothing else. From this repository's root:

```sh
python3 plugins/megacities/make_datapack.py <Pumpkin>/assets/datapack <server>/world/datapacks/megacities
```

Replace `<Pumpkin>` with your Pumpkin checkout and `<server>` with the folder you run the server from. If the world doesn't exist yet, the script creates the folders. It prints a line per village type, for example `plains: 11 kinds of home, 36 buildings in the pool`.

### 3. Build and install the plugin

```sh
cargo build --release -p megacities
cp target/wasm32-wasip3/release/megacities.wasm <server>/plugins/
```

### 4. Start the server

The log should show the datapack and the plugin loading:

```
Found new data pack file/megacities, loading it automatically
Loaded datapack 'megacities': ... 5 template pool(s) ...
megacities loaded
```

## Playing

Travel into land nobody has explored yet. Villages there are generated with the datapack, and with the larger size if you changed it. If [village-roads](../village-roads) is installed, `/roads` points to the nearest village.

About a minute after you arrive at a village, the plugin hands out the missing jobs. The server log shows which ones:

```
megacities gave jobs in the village at 1248 -560: armorer, cartographer, mason
megacities added 4 iron golems to the village at 1248 -560, which now has 5
```

Each of those villagers switches to its job outfit, with its workstation next to it. At night, every villager should find a bed. The golems stroll around the village and fight monsters that come too close.

## How it works

Every 5 seconds the plugin looks for villages within 48 blocks of a player. It finds them the same way village-roads does: the game picks village spots from the world seed alone, so the plugin can work out where each one starts.

When the chunks around a village have loaded, the plugin waits another minute, so villagers can take the workstations in the village's own workshops first. Then it counts the villagers living within 128 blocks of the center. For each profession nobody there has, it picks an unemployed adult villager, places that profession's workstation on open ground next to them, and gives them the job.

Then it makes sure there's one iron golem for every 10 villagers, rounded up, counting golems the village already has. So a small village has at least one, and a megacity with 50 villagers has five. To spread them out, each new golem goes next to the villager who is farthest from every golem so far. A village without golems gets its first one next to the villager nearest the center.

## Things to know

- **No villagers are added.** Jobs go to villagers the village already has, so everyone keeps their home. If there aren't enough unemployed adults, the plugin waits a minute and tries again, for example after babies grow up.
- **Workstations only go on natural ground** (grass, dirt, sand, gravel, snow and similar) within 6 blocks of the villager, at about the height they stand. Streets, houses, farms and water are never used.
- **New workers start with one experience point,** as if they had traded once. A level 1 villager without any loses its profession whenever it has no workstation claimed, and claiming the one next to it can take a moment. Their trades are novice level, like any new villager's.
- **Spots without villagers are skipped,** so plains with no village, and zombie villages, get nothing.
- **Villagers far out in a very large village may not be counted** if their chunks aren't loaded yet. The plugin may then hand out a profession the village already has.
- **Golems are only added once.** The plugin doesn't replace golems that die. Villagers can still summon new ones themselves, as in vanilla.
- **Golems stand on solid ground** within 4 blocks of a villager, at about the height they stand, with room for their height above. Unlike workstations, they may stand on streets.
- **Each village is done once,** after every profession is there and it has its golems. The plugin saves a mark for each in the village's start chunk, so it isn't looked at again after a restart.
- **Villages in an existing world** get their missing jobs and golems from the plugin, including villages it already handed out jobs in before golems were added. They keep their buildings. Only land generated after the datapack is installed gets the extra homes.
- **Only the overworld** has villages.

## Adjusting

| To change | Change |
| --- | --- |
| How much more often homes come up | `HOME_WEIGHT_MULTIPLIER` in [`make_datapack.py`](make_datapack.py), then rebuild the datapack |
| How close a player must be, how long villages settle, how far villages reach, how many villagers each golem guards | The constants at the top of [`src/lib.rs`](src/lib.rs), then rebuild the plugin |
| Which ground workstations may stand on | `GROUND` in [`src/lib.rs`](src/lib.rs) |

A rebuilt datapack only affects villages generated afterwards.

## Troubleshooting

- **The log doesn't show "Found new data pack file/megacities".** The pack must be at `<server>/world/datapacks/megacities/pack.mcmeta`. If your server's world folder has another name, use that instead of `world`.
- **Villagers got jobs but look unemployed.** The server is missing the required change in step 1.
- **The log says `megacities is waiting for more unemployed villagers`.** The village has fewer unemployed adults than missing professions. The plugin tries again every minute while you're nearby.
- **Villages look like vanilla ones.** They were generated before the datapack was installed, or far from where you are now. Explore new land.

## Tests

The village placement maths in [`src/layout.rs`](src/layout.rs) has unit tests. They need a native target, because the workspace builds for WebAssembly by default:

```sh
cargo test -p megacities --target "$(rustc -vV | sed -n 's/host: //p')"
```
