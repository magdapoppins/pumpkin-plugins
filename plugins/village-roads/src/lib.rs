//! village-roads: paths run between neighbouring villages, so you can follow one to the next.
//!
//! Plugins can't add to Pumpkin's world generation, so roads are painted into chunks after they
//! load, as players come near. That works because vanilla picks village spots from the world
//! seed alone (see `layout.rs`): every chunk can work out which roads cross it without the land
//! in between existing yet, and neighbouring chunks always agree on where a road goes.

mod layout;

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use layout::{Point, Region};
use pumpkin_plugin_api_v0_2::{
    Context, Plugin, PluginMetadata, Result, Server, TextComponent,
    commands::CommandHandler,
    common::BlockPos,
    host::{
        biomes::Biome,
        command::{Command, CommandError, CommandSender, ConsumedArgs},
        permission::{Permission, PermissionDefault},
        world::{BlockFlags, World, get_block_by_name},
    },
    persistent_data::byte_tree,
    register_plugin,
    scheduler::schedule_repeating_task,
};

/// 20 ticks = 1 second.
const EVERY_TICKS: u64 = 2 * 20;
/// Chunks within this many chunks of a player get their roads.
const DRAW_RADIUS: i32 = 8;
/// Most chunks to handle per run, so a run never holds the server up for long.
const CHUNKS_PER_RUN: usize = 24;
/// Villages further apart than this, in blocks, never get a road. Without a limit a single
/// road could cross an ocean, and every chunk would need to know about villages far away.
const MAX_ROAD_LENGTH: i32 = 1000;
/// Roads are 3 blocks wide.
const ROAD_HALF_WIDTH: f64 = 1.5;
/// How far below the top block to look for the ground, through tree tops and plants.
const MAX_DEPTH: i32 = 40;
/// Blocks above the road that must be clear, so players can walk it.
const HEADROOM: i32 = 2;

/// Saved in each chunk once its roads are drawn, so they're only drawn once, even after a restart.
const NAMESPACE: &str = "village-roads";
/// Change this when the drawing rules change, so chunks drawn before get drawn again. Drawing
/// twice only fills in what's missing.
const DRAWN_KEY: &str = "drawn-v2";

/// Permission nodes must start with the plugin's name.
const PERMISSION: &str = "village-roads:command.roads";

/// Ground that becomes a dirt path.
const SOIL: [&str; 8] = [
    "grass_block",
    "dirt",
    "coarse_dirt",
    "podzol",
    "mycelium",
    "rooted_dirt",
    "moss_block",
    "pale_moss_block",
];
/// Plants that grow in water up to its surface. The bridge goes over them like over water.
const WATER_PLANTS: [&str; 5] = [
    "kelp",
    "kelp_plant",
    "seagrass",
    "tall_seagrass",
    "bubble_column",
];
/// Forest-floor plants the game doesn't count as replaceable, but that a road can clear.
const UNDERGROWTH: [&str; 13] = [
    "lily_pad",
    "bush",
    "firefly_bush",
    "sweet_berry_bush",
    "wildflowers",
    "leaf_litter",
    "moss_carpet",
    "pale_moss_carpet",
    "short_dry_grass",
    "tall_dry_grass",
    "brown_mushroom",
    "red_mushroom",
    "pink_petals",
];
/// Other natural ground that becomes gravel, since dirt paths would look out of place.
const ROCK: [&str; 15] = [
    "sand",
    "red_sand",
    "sandstone",
    "red_sandstone",
    "stone",
    "granite",
    "diorite",
    "andesite",
    "tuff",
    "calcite",
    "terracotta",
    "snow_block",
    "powder_snow",
    "clay",
    "mud",
];

struct Palette {
    air: u16,
    dirt_path: u16,
    gravel: u16,
    bridge: u16,
}

static PALETTE: OnceLock<Palette> = OnceLock::new();

/// What a block means for a road going through it.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Air,
    /// Grass, flowers, snow layers: cleared off the road.
    Plant,
    /// Looked through on the way down, and cleared if it's in the road's headroom.
    Leaves,
    /// Gets a plank bridge.
    Water,
    Soil,
    Rock,
    /// Anything else, including everything players build with. Never changed.
    Other,
}

#[derive(Default)]
struct Cache {
    /// Per world: each region's village, or `None` when the biome there can't hold one.
    villages: HashMap<(String, Region), Option<Point>>,
    /// Per world: whether two villages get a road.
    roads: HashMap<(String, Point, Point), bool>,
    /// What each block state is, so we only ask the server once.
    kinds: HashMap<u16, Kind>,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs can overlap if one is still waiting on chunks when the next is due. Only one at a time
/// may draw.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// A chunk this plugin needs couldn't be read yet. The work waits for a later run.
struct NotReady;

struct VillageRoads;

impl Plugin for VillageRoads {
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

    async fn on_load(&self, context: Context) -> Result<()> {
        // A permission nobody registered is denied to everyone, so register it as allowed.
        context.register_permission(&Permission {
            node: PERMISSION.into(),
            description: "Use /roads to find the nearest village and road".into(),
            default: PermissionDefault::Allow,
            children: Vec::new(),
        })?;
        let roads = Command::new(
            &["roads".to_string()],
            "Shows the way to the nearest village and road",
        )
        .execute(ShowWay);
        context.register_command(roads, PERMISSION);

        let state = |name| get_block_by_name(name).map(|block| block.default_state_id);
        let (Some(air), Some(dirt_path), Some(gravel), Some(bridge)) = (
            state("air"),
            state("dirt_path"),
            state("gravel"),
            state("oak_planks"),
        ) else {
            tracing::error!("village-roads couldn't find its blocks and won't draw roads");
            return Ok(());
        };
        let _ = PALETTE.set(Palette {
            air,
            dirt_path,
            gravel,
            bridge,
        });

        schedule_repeating_task(EVERY_TICKS, EVERY_TICKS, draw_roads);

        tracing::info!("village-roads loaded");
        Ok(())
    }
}

/// Draws roads into the not-yet-drawn chunks around each player, nearest first.
async fn draw_roads(server: Server) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    // Clears the flag however this function ends.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::Release);
        }
    }
    let _done = Done;

    let Some(palette) = PALETTE.get() else {
        return;
    };
    let mut budget = CHUNKS_PER_RUN;

    for player in server.get_all_players() {
        let world = player.get_world();
        // Villages only exist in the overworld.
        if world.get_dimension() != "minecraft:overworld" {
            continue;
        }
        let (x, _, z) = player.get_position();
        let player_chunk = ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);

        for (chunk_x, chunk_z) in chunks_nearest_first(player_chunk) {
            if budget == 0 {
                return;
            }
            let needs_roads = world
                .get_chunk(chunk_x, chunk_z)
                .is_some_and(|chunk| !chunk.has_custom_data(NAMESPACE, DRAWN_KEY));
            if !needs_roads {
                continue;
            }
            budget -= 1;

            let Ok(roads) = roads_through_chunk(&world, chunk_x, chunk_z).await else {
                continue;
            };
            if !roads.is_empty() {
                tracing::info!(
                    "village-roads is drawing roads in chunk {chunk_x} {chunk_z} (blocks {} {})",
                    chunk_x * 16,
                    chunk_z * 16
                );
            }
            draw_chunk(&world, chunk_x, chunk_z, &roads, palette).await;

            // If the chunk unloaded while we drew, it isn't marked and the next visit draws it
            // again. Drawing twice only fills in what's missing.
            if let Some(chunk) = world.get_chunk(chunk_x, chunk_z) {
                chunk.set_custom_data(NAMESPACE, DRAWN_KEY, &byte_tree(1));
            }
        }
    }
}

fn chunks_nearest_first(center: (i32, i32)) -> Vec<(i32, i32)> {
    let mut offsets: Vec<(i32, i32)> = (-DRAW_RADIUS..=DRAW_RADIUS)
        .flat_map(|dx| (-DRAW_RADIUS..=DRAW_RADIUS).map(move |dz| (dx, dz)))
        .collect();
    offsets.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
    offsets
        .into_iter()
        .map(|(dx, dz)| (center.0 + dx, center.1 + dz))
        .collect()
}

/// The roads, as pairs of village positions, that pass through a chunk.
async fn roads_through_chunk(
    world: &World,
    chunk_x: i32,
    chunk_z: i32,
) -> std::result::Result<Vec<(Point, Point)>, NotReady> {
    let center = (chunk_x * 16 + 8, chunk_z * 16 + 8);
    // Both ends of a road crossing this chunk are within a road's length of it.
    let mut villages = Vec::new();
    for region in layout::regions_around(center, MAX_ROAD_LENGTH + 16) {
        villages.extend(village_in_region(world, region).await?);
    }

    // The chunk's corners are about 11.3 blocks from its center.
    let reach = 11.4 + ROAD_HALF_WIDTH;
    let center = (f64::from(center.0), f64::from(center.1));
    let max_length = i64::from(MAX_ROAD_LENGTH).pow(2);

    let mut roads = Vec::new();
    for (i, &a) in villages.iter().enumerate() {
        for &b in &villages[i + 1..] {
            if layout::distance_squared(a, b) <= max_length
                && layout::distance_to_road(center, a, b) <= reach
                && is_road(world, a, b).await?
            {
                roads.push((a, b));
            }
        }
    }
    Ok(roads)
}

async fn is_road(world: &World, a: Point, b: Point) -> std::result::Result<bool, NotReady> {
    let (a, b) = (a.min(b), a.max(b));
    let key = (world.get_id(), a, b);
    if let Some(&road) = cache().roads.get(&key) {
        return Ok(road);
    }

    let mut road = true;
    for region in layout::regions_that_could_block(a, b) {
        if let Some(other) = village_in_region(world, region).await?
            && layout::blocks_road(a, b, other)
        {
            road = false;
            break;
        }
    }
    cache().roads.insert(key, road);
    Ok(road)
}

/// Where the region's village starts, if it has one.
async fn village_in_region(
    world: &World,
    region: Region,
) -> std::result::Result<Option<Point>, NotReady> {
    let key = (world.get_id(), region);
    if let Some(&village) = cache().villages.get(&key) {
        return Ok(village);
    }

    // Vanilla only builds the village if the biome at its start allows one, and plugins can only
    // read a biome from a loaded chunk. This generates the chunk if nobody has been there yet,
    // once per region.
    let (chunk_x, chunk_z) = layout::village_chunk(world.get_seed(), region);
    // No player is near this chunk, so the server would unload it again right away, often
    // before we get to read it. Force-loading keeps it until we're done.
    let forced_by_someone_else = world.is_chunk_force_loaded(chunk_x, chunk_z);
    if !forced_by_someone_else {
        world.set_chunk_force_loaded(chunk_x, chunk_z, true);
    }
    let loaded = world.load_chunk(chunk_x, chunk_z, true).await.is_some();
    // The village's town center is built around the corner of its start chunk.
    let (x, z) = (chunk_x * 16, chunk_z * 16);
    // An unloaded chunk reads as plains, so only trust the biome if the chunk is loaded.
    let biome = (loaded && world.is_chunk_loaded(chunk_x, chunk_z)).then(|| {
        let y = world.get_top_block_y(x, z);
        world.get_biome(BlockPos { x, y, z })
    });
    if !forced_by_someone_else {
        world.set_chunk_force_loaded(chunk_x, chunk_z, false);
    }
    let Some(biome) = biome else {
        tracing::warn!("village-roads couldn't load the village spot at {x} {z}, will retry");
        return Err(NotReady);
    };

    // The biomes in vanilla's `has_structure/village_*` tags.
    let has_village = matches!(
        biome,
        Biome::Plains
            | Biome::Meadow
            | Biome::Desert
            | Biome::Savanna
            | Biome::SnowyPlains
            | Biome::Taiga
    );
    let village = has_village.then_some((x, z));
    let mut cache = cache();
    cache.villages.insert(key, village);
    let (checked, found) = cache.village_counts(&world.get_id());
    drop(cache);
    if has_village {
        tracing::info!(
            "village-roads found a village at {x} {z} ({found} villages in {checked} spots checked)"
        );
    } else if checked % 10 == 0 {
        tracing::info!("village-roads has checked {checked} village spots, found {found} villages");
    }
    Ok(village)
}

impl Cache {
    /// How many village spots in a world have been checked, and how many held a village.
    fn village_counts(&self, world_id: &str) -> (usize, usize) {
        let spots = self.villages.iter().filter(|((id, _), _)| id == world_id);
        let (checked, found) = spots.fold((0, 0), |(checked, found), (_, village)| {
            (checked + 1, found + usize::from(village.is_some()))
        });
        (checked, found)
    }
}

/// Runs when a player types `/roads`. It only reports what the plugin already knows, so it
/// answers instantly and never makes the server generate anything.
struct ShowWay;

impl CommandHandler for ShowWay {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            sender.send_error(TextComponent::text("Only players can look for roads."));
            return Ok(0);
        };
        let world = player.get_world();
        if world.get_dimension() != "minecraft:overworld" {
            sender.send_error(TextComponent::text(
                "Villages and roads are only in the overworld.",
            ));
            return Ok(0);
        }
        let world_id = world.get_id();
        let (x, _, z) = player.get_position();
        let here = (x, z);

        let cache = cache();
        let (checked, found) = cache.village_counts(&world_id);
        let nearest_village = cache
            .villages
            .iter()
            .filter(|((id, _), _)| *id == world_id)
            .filter_map(|(_, village)| *village)
            .map(|(vx, vz)| (f64::from(vx), f64::from(vz)))
            .min_by(|a, b| distance(here, *a).total_cmp(&distance(here, *b)));
        let nearest_road = cache
            .roads
            .iter()
            .filter(|((id, _, _), road)| *id == world_id && **road)
            .map(|((_, a, b), _)| layout::closest_point_on_road(here, *a, *b))
            .min_by(|a, b| distance(here, *a).total_cmp(&distance(here, *b)));
        drop(cache);

        let Some(village) = nearest_village else {
            sender.send_message(TextComponent::text(&format!(
                "No villages found yet ({checked} spots checked). Roads are worked out while \
                 players are online, so try again in a minute."
            )));
            return Ok(0);
        };
        sender.send_message(TextComponent::text(&format!(
            "Nearest village: {}.",
            describe_way(here, village)
        )));
        match nearest_road {
            Some(road) => sender.send_message(TextComponent::text(&format!(
                "Nearest road: {}.",
                describe_way(here, road)
            ))),
            None => sender.send_message(TextComponent::text(
                "No roads worked out yet. They appear once two villages near each other are found.",
            )),
        }
        sender.send_message(TextComponent::text(&format!(
            "{found} villages found in {checked} spots checked so far."
        )));
        Ok(1)
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Like "412 blocks north-east (at 300 -120)". North is towards negative z, east towards
/// positive x.
fn describe_way(from: (f64, f64), to: (f64, f64)) -> String {
    let blocks = distance(from, to).round();
    if blocks < 2.0 {
        return "right here".to_string();
    }
    const DIRECTIONS: [&str; 8] = [
        "east",
        "north-east",
        "north",
        "north-west",
        "west",
        "south-west",
        "south",
        "south-east",
    ];
    let angle = (from.1 - to.1).atan2(to.0 - from.0).to_degrees();
    let sector = ((angle + 360.0 + 22.5) / 45.0) as usize % 8;
    format!(
        "{blocks} blocks {} (at {} {})",
        DIRECTIONS[sector],
        to.0.round(),
        to.1.round()
    )
}

async fn draw_chunk(
    world: &World,
    chunk_x: i32,
    chunk_z: i32,
    roads: &[(Point, Point)],
    palette: &Palette,
) {
    for local_x in 0..16 {
        for local_z in 0..16 {
            let (x, z) = (chunk_x * 16 + local_x, chunk_z * 16 + local_z);
            let middle = (f64::from(x) + 0.5, f64::from(z) + 0.5);
            if roads
                .iter()
                .any(|&(a, b)| layout::distance_to_road(middle, a, b) <= ROAD_HALF_WIDTH)
            {
                draw_column(world, x, z, palette).await;
            }
        }
    }
}

/// Turns the ground at one spot into road. Only natural ground changes, so houses, farms,
/// village streets and anything players built stay as they are, and drawing twice is harmless.
async fn draw_column(world: &World, x: i32, z: i32, palette: &Palette) {
    let top = world.get_top_block_y(x, z);
    let mut y = top;
    let ground = loop {
        if y < top - MAX_DEPTH {
            return;
        }
        match kind_at(world, x, y, z) {
            Kind::Air | Kind::Plant | Kind::Leaves => y -= 1,
            kind => break kind,
        }
    };

    let road = match ground {
        Kind::Water => {
            // A bridge level with the water.
            set(world, x, y, z, palette.bridge).await;
            return;
        }
        Kind::Soil => palette.dirt_path,
        Kind::Rock => palette.gravel,
        _ => return,
    };

    // Plants and bushes make way. Anything else above means something stands here.
    let mut clear = Vec::new();
    for above in y + 1..=y + HEADROOM {
        match kind_at(world, x, above, z) {
            Kind::Air => {}
            Kind::Plant | Kind::Leaves => clear.push(above),
            _ => return,
        }
    }
    // Top down, so a tall flower's upper half never floats on its own.
    for above in clear.into_iter().rev() {
        set(world, x, above, z, palette.air).await;
    }
    set(world, x, y, z, road).await;
}

async fn set(world: &World, x: i32, y: i32, z: i32, state: u16) {
    // NOTIFY_LISTENERS shows the change to players. Neighbours aren't told, so sand and gravel
    // don't start falling and water doesn't start flowing.
    world
        .set_block_state(BlockPos { x, y, z }, state, BlockFlags::NOTIFY_LISTENERS)
        .await;
}

fn kind_at(world: &World, x: i32, y: i32, z: i32) -> Kind {
    let pos = BlockPos { x, y, z };
    let state_id = world.get_block_state_id(pos);
    if let Some(&kind) = cache().kinds.get(&state_id) {
        return kind;
    }

    let block = world.get_block(pos);
    let state = world.get_block_state(pos);
    let name = block.name.strip_prefix("minecraft:").unwrap_or(&block.name);
    let kind = if state.is_air {
        Kind::Air
    } else if name == "water" || WATER_PLANTS.contains(&name) {
        Kind::Water
    } else if state.is_liquid {
        Kind::Other
    } else if name.ends_with("_leaves") {
        Kind::Leaves
    } else if SOIL.contains(&name) {
        Kind::Soil
    } else if ROCK.contains(&name) {
        Kind::Rock
    } else if state.replaceable || UNDERGROWTH.contains(&name) {
        Kind::Plant
    } else {
        Kind::Other
    };
    cache().kinds.insert(state_id, kind);
    kind
}

register_plugin!(VillageRoads);
