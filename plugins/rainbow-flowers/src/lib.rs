//! rainbow-flowers: every few seconds, flowers near players turn into other flowers.
//!
//! A plugin can't repaint a flower, so "changing color" means swapping the flower block
//! for a different kind of flower, e.g. a red poppy becomes a blue cornflower.

use std::collections::{HashMap, HashSet};

use pumpkin_plugin_api_v0_2::{
    Context, Plugin, PluginMetadata, Result, Server,
    common::BlockPos,
    host::world::{BlockFlags, World, get_block_by_name},
    register_plugin,
    scheduler::schedule_repeating_task,
};

/// Small one-block flowers that can replace each other.
const FLOWERS: [&str; 12] = [
    "dandelion",
    "poppy",
    "blue_orchid",
    "allium",
    "azure_bluet",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "oxeye_daisy",
    "cornflower",
    "lily_of_the_valley",
];

/// 20 ticks = 1 second.
const EVERY_TICKS: u64 = 5 * 20;
/// How far around each player to look, in blocks.
const RADIUS: i32 = 8;
const HEIGHT: i32 = 3;
/// Each flower has a 1 in CHANCE chance to change each time.
const CHANCE: usize = 4;

struct RainbowFlowers;

impl Plugin for RainbowFlowers {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: env!("CARGO_PKG_NAME").into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: Vec::new(),
            description: env!("CARGO_PKG_DESCRIPTION").into(),
            dependencies: Vec::new(),
            permissions: Vec::new(),
        }
    }

    async fn on_load(&self, _context: Context) -> Result<()> {
        schedule_repeating_task(EVERY_TICKS, EVERY_TICKS, change_flowers);

        tracing::info!("rainbow-flowers loaded");
        Ok(())
    }
}

/// Looks at the blocks around every online player and changes some of the flowers.
async fn change_flowers(server: Server) {
    // Every block type has a number. Comparing numbers is much cheaper than fetching each
    // block's full details, and we check thousands of blocks per run.
    let flower_ids: Vec<u16> = FLOWERS
        .into_iter()
        .filter_map(get_block_by_name)
        .map(|block| block.id)
        .collect();

    // Players standing close together share blocks. Remember which spots we've checked in
    // each world, so every flower gets one chance per run.
    let mut checked: HashMap<String, HashSet<(i32, i32, i32)>> = HashMap::new();

    for player in server.get_all_players() {
        let world = player.get_world();
        let checked_here = checked.entry(world.get_name()).or_default();

        // Coordinates are decimals; blocks sit on whole numbers.
        let (x, y, z) = player.get_position();
        let (x, y, z) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);

        for dx in -RADIUS..=RADIUS {
            for dy in -HEIGHT..=HEIGHT {
                for dz in -RADIUS..=RADIUS {
                    let spot = (x + dx, y + dy, z + dz);
                    if checked_here.insert(spot) {
                        let pos = BlockPos {
                            x: spot.0,
                            y: spot.1,
                            z: spot.2,
                        };
                        maybe_change_flower(&world, pos, &flower_ids).await;
                    }
                }
            }
        }
    }
}

async fn maybe_change_flower(world: &World, pos: BlockPos, flower_ids: &[u16]) {
    let current = world.get_block_id(pos);
    if !flower_ids.contains(&current) || fastrand::usize(..CHANCE) != 0 {
        return;
    }

    // Pick any flower except the one that's already there.
    let others: Vec<u16> = flower_ids
        .iter()
        .copied()
        .filter(|id| *id != current)
        .collect();
    let Some(new_flower) = fastrand::choice(others) else {
        return;
    };

    // NOTIFY_LISTENERS sends the change to players' screens.
    world
        .set_block_by_id(pos, new_flower, BlockFlags::NOTIFY_LISTENERS)
        .await;
}

register_plugin!(RainbowFlowers);
