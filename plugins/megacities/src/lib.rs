//! megacities: every village has a villager of each profession.
//!
//! The villagers themselves come from the village's homes, one per bed, so they all have a place
//! to sleep. This plugin only hands out jobs: once a village has had time to settle, it gives each
//! profession nobody there has yet to an unemployed villager, and places that profession's
//! workstation next to them.

mod layout;

use std::{
    collections::{HashMap, HashSet},
    sync::{
        LazyLock, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use layout::Point;
use pumpkin_plugin_api_v0_2::{
    Context, Plugin, PluginMetadata, Result, Server, Villager, VillagerData, VillagerProfession,
    common::BlockPos,
    entity::Entity,
    host::world::{BlockFlags, World, resolve_block_state},
    persistent_data::byte_tree,
    register_plugin,
    scheduler::schedule_repeating_task,
};

/// 20 ticks = 1 second.
const EVERY_TICKS: u64 = 5 * 20;
/// A village gets its jobs handed out while a player is this close to its center, in blocks.
const NEAR: i32 = 48;
/// Chunks this far from the village's start chunk must be loaded, so its villagers are counted.
const READY_CHUNKS: i32 = 4;
/// How many runs a loaded village is left alone first, so villagers can take the workstations
/// in the village's own workshops. 12 runs of 5 seconds is a minute.
const SETTLE_RUNS: u32 = 12;
/// Villagers this far from the center, in blocks, count as living in the village. The largest
/// villages reach 116 blocks out, and this leaves room for the center piece's own size and for
/// villagers who wander a little past the last houses.
const VILLAGE_RADIUS: f64 = 128.0;
/// The overworld's height range, so the search box covers the whole village.
const MIN_Y: f64 = -64.0;
const MAX_Y: f64 = 320.0;
/// A new workstation goes on open ground at most this far from its villager, in blocks.
const WORKSTATION_REACH: i32 = 6;
/// ...and at most this many blocks above or below the villager's feet, so not on a roof.
const WORKSTATION_STEP: i32 = 2;

/// Saved in the village's start chunk once every profession is there, so the village isn't
/// looked at again, even after a restart.
const NAMESPACE: &str = "megacities";
const DONE_KEY: &str = "all-professions-v2";

/// Block properties as name and value, like `("face", "floor")`.
type Properties = &'static [(&'static str, &'static str)];

/// Each profession and the workstation that gives it, with any block properties it needs.
/// Nitwits and unemployed villagers have no workstation, so they aren't here.
const PROFESSIONS: [(VillagerProfession, &str, Properties); 13] = [
    (VillagerProfession::Armorer, "blast_furnace", &[]),
    (VillagerProfession::Butcher, "smoker", &[]),
    (VillagerProfession::Cartographer, "cartography_table", &[]),
    (VillagerProfession::Cleric, "brewing_stand", &[]),
    (VillagerProfession::Farmer, "composter", &[]),
    (VillagerProfession::Fisherman, "barrel", &[]),
    (VillagerProfession::Fletcher, "fletching_table", &[]),
    (VillagerProfession::Leatherworker, "cauldron", &[]),
    (VillagerProfession::Librarian, "lectern", &[]),
    (VillagerProfession::Mason, "stonecutter", &[]),
    (VillagerProfession::Shepherd, "loom", &[]),
    (VillagerProfession::Toolsmith, "smithing_table", &[]),
    // A grindstone's default state hangs off a wall.
    (
        VillagerProfession::Weaponsmith,
        "grindstone",
        &[("face", "floor")],
    ),
];

/// Ground a workstation can stand on. Village streets aren't here, so stations never block them.
const GROUND: [&str; 10] = [
    "grass_block",
    "dirt",
    "coarse_dirt",
    "podzol",
    "sand",
    "red_sand",
    "gravel",
    "snow_block",
    "moss_block",
    "mud",
];

struct Palette {
    air: u16,
    /// Each profession and its workstation's block state.
    workstations: Vec<(VillagerProfession, u16)>,
}

static PALETTE: OnceLock<Palette> = OnceLock::new();

#[derive(Default)]
struct Villages {
    /// Per world: villages that have every profession, so they aren't looked at again.
    done: HashSet<(String, Point)>,
    /// Per world: how many more runs each loaded village is left to settle.
    settling: HashMap<(String, Point), u32>,
}

static VILLAGES: LazyLock<Mutex<Villages>> = LazyLock::new(Mutex::default);

fn villages() -> std::sync::MutexGuard<'static, Villages> {
    VILLAGES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs can overlap if one is slow. Only one at a time may hand out jobs.
static RUNNING: AtomicBool = AtomicBool::new(false);

struct Megacities;

impl Plugin for Megacities {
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
        let state = |name: &str, properties: &[(&str, &str)]| {
            let properties: Vec<(String, String)> = properties
                .iter()
                .map(|&(key, value)| (key.to_string(), value.to_string()))
                .collect();
            resolve_block_state(name, &properties)
        };
        let workstations: Option<Vec<_>> = PROFESSIONS
            .iter()
            .map(|&(profession, block, properties)| {
                state(block, properties).map(|state| (profession, state))
            })
            .collect();
        let (Some(air), Some(workstations)) = (state("air", &[]), workstations) else {
            tracing::error!("megacities couldn't find its blocks and won't hand out jobs");
            return Ok(());
        };
        let _ = PALETTE.set(Palette { air, workstations });

        schedule_repeating_task(EVERY_TICKS, EVERY_TICKS, visit_villages);

        tracing::info!("megacities loaded");
        Ok(())
    }
}

/// Hands out jobs in every village a player is standing near, once it has settled.
async fn visit_villages(server: Server) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    // Clears the flag however this function ends.
    struct Finished;
    impl Drop for Finished {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    let _finished = Finished;

    let Some(palette) = PALETTE.get() else {
        return;
    };

    for player in server.get_all_players() {
        let world = player.get_world();
        // Villages only exist in the overworld.
        if world.get_dimension() != "minecraft:overworld" {
            continue;
        }
        let (x, _, z) = player.get_position();
        let here = (x.floor() as i32, z.floor() as i32);

        for region in layout::regions_around(here, NEAR) {
            let (chunk_x, chunk_z) = layout::village_chunk(world.get_seed(), region);
            // The village's town center is built around the corner of its start chunk.
            let center = (chunk_x * 16, chunk_z * 16);
            if layout::distance_squared(here, center) > i64::from(NEAR).pow(2) {
                continue;
            }
            let key = (world.get_id(), center);
            if villages().done.contains(&key) {
                continue;
            }
            let Some(start) = world.get_chunk(chunk_x, chunk_z) else {
                continue;
            };
            if start.has_custom_data(NAMESPACE, DONE_KEY) {
                villages().done.insert(key);
                continue;
            }
            if !area_loaded(&world, chunk_x, chunk_z) {
                continue;
            }
            if !settled(&key) {
                continue;
            }

            if hand_out_jobs(&world, center, palette).await {
                // If the chunk unloaded meanwhile, it isn't marked. The next visit then finds
                // every profession already there and changes nothing.
                if let Some(start) = world.get_chunk(chunk_x, chunk_z) {
                    start.set_custom_data(NAMESPACE, DONE_KEY, &byte_tree(1));
                }
                villages().done.insert(key);
            } else {
                // Wait a while for babies to grow up or more villagers to load before trying again.
                villages().settling.insert(key, SETTLE_RUNS);
            }
        }
    }
}

fn area_loaded(world: &World, chunk_x: i32, chunk_z: i32) -> bool {
    (-READY_CHUNKS..=READY_CHUNKS).all(|dx| {
        (-READY_CHUNKS..=READY_CHUNKS).all(|dz| world.is_chunk_loaded(chunk_x + dx, chunk_z + dz))
    })
}

/// Counts down a newly loaded village's settling time. True once it's over.
fn settled(key: &(String, Point)) -> bool {
    let mut villages = villages();
    let runs_left = villages.settling.entry(key.clone()).or_insert(SETTLE_RUNS);
    if *runs_left == 0 {
        return true;
    }
    *runs_left -= 1;
    false
}

/// Gives each profession nobody in the village has to an unemployed adult villager, with a
/// workstation next to them. Returns true once every profession is there.
async fn hand_out_jobs(world: &World, center: Point, palette: &Palette) -> bool {
    let (x, z) = (f64::from(center.0), f64::from(center.1));
    let entities = world.get_entities_in_box(
        (x - VILLAGE_RADIUS, MIN_Y, z - VILLAGE_RADIUS),
        (x + VILLAGE_RADIUS, MAX_Y, z + VILLAGE_RADIUS),
    );
    // Spots without villagers have no village, because the biome didn't allow one or it's a
    // zombie village. They're looked at again later, in case the villagers hadn't loaded yet.
    let mut professions = Vec::new();
    let mut unemployed = Vec::new();
    for entity in &entities {
        let Some(villager) = Villager::from_entity(entity) else {
            continue;
        };
        let profession = villager.get_profession();
        // Babies can't work until they grow up, and a negative age means a baby.
        let adult = entity
            .as_living()
            .is_some_and(|living| living.get_age() >= 0);
        if profession == VillagerProfession::None && adult {
            unemployed.push(entity);
        }
        professions.push(profession);
    }
    if professions.is_empty() {
        return false;
    }

    let missing: Vec<(VillagerProfession, u16)> = palette
        .workstations
        .iter()
        .copied()
        .filter(|(profession, _)| !professions.contains(profession))
        .collect();

    let mut hired = Vec::new();
    let mut unemployed = unemployed.into_iter();
    for &(profession, workstation) in &missing {
        // Try unemployed villagers in turn until one has open ground beside them.
        let found = unemployed
            .by_ref()
            .find_map(|villager| workstation_spot(world, villager).map(|spot| (villager, spot)));
        let Some((villager, spot)) = found else {
            break;
        };
        // Top down, so a tall flower's upper half never floats on its own.
        let above = BlockPos {
            y: spot.y + 1,
            ..spot
        };
        set(world, above, palette.air).await;
        set(world, spot, workstation).await;

        if let Some(villager) = Villager::from_entity(villager) {
            // One experience point, as if the villager had traded once. A level 1 villager with
            // none loses its profession whenever it has no workstation claimed, and claiming the
            // one next to it can take a moment.
            villager.set_data(VillagerData {
                profession,
                level: 1,
                experience: 1,
            });
            hired.push(format!("{profession:?}").to_lowercase());
        }
    }

    if !hired.is_empty() {
        tracing::info!(
            "megacities gave jobs in the village at {} {}: {}",
            center.0,
            center.1,
            hired.join(", ")
        );
    }
    let still_missing = missing.len() - hired.len();
    if still_missing > 0 {
        tracing::info!(
            "megacities is waiting for more unemployed villagers in the village at {} {} for \
             {still_missing} professions",
            center.0,
            center.1
        );
    }
    still_missing == 0
}

/// Open ground next to a villager for its workstation, nearest first.
fn workstation_spot(world: &World, villager: &Entity) -> Option<BlockPos> {
    let (x, y, z) = villager.get_position();
    let (x, feet, z) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);

    let mut offsets: Vec<(i32, i32)> = (-WORKSTATION_REACH..=WORKSTATION_REACH)
        .flat_map(|dx| (-WORKSTATION_REACH..=WORKSTATION_REACH).map(move |dz| (dx, dz)))
        // Not where the villager stands.
        .filter(|&offset| offset != (0, 0))
        .collect();
    offsets.sort_by_key(|(dx, dz)| dx * dx + dz * dz);

    offsets.into_iter().find_map(|(dx, dz)| {
        let (x, z) = (x + dx, z + dz);
        let floor = open_ground(world, x, z)?;
        ((floor + 1 - feet).abs() <= WORKSTATION_STEP).then_some(BlockPos { x, y: floor + 1, z })
    })
}

/// The height of the ground at a spot, if it's natural ground with two clear blocks above it.
/// Streets, houses, farms, wells and water are never used.
fn open_ground(world: &World, x: i32, z: i32) -> Option<i32> {
    let mut y = world.get_top_block_y(x, z);
    // Grass, flowers and snow layers sit on the ground, up to two blocks tall.
    for _ in 0..2 {
        if is_clear(world, x, y, z) {
            y -= 1;
        }
    }
    let block = world.get_block(BlockPos { x, y, z });
    let name = block.name.strip_prefix("minecraft:").unwrap_or(&block.name);
    if !GROUND.contains(&name) {
        return None;
    }
    (is_clear(world, x, y + 1, z) && is_clear(world, x, y + 2, z)).then_some(y)
}

/// Air, or a plant something can be placed over.
fn is_clear(world: &World, x: i32, y: i32, z: i32) -> bool {
    let state = world.get_block_state(BlockPos { x, y, z });
    state.is_air || state.replaceable && !state.is_liquid
}

async fn set(world: &World, pos: BlockPos, state: u16) {
    // Neighbours are told, as when a player places a block, so plants left floating break.
    world
        .set_block_state(
            pos,
            state,
            BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS,
        )
        .await;
}

register_plugin!(Megacities);
