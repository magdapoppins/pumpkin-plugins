//! village-roads: paths run between neighbouring villages, so you can follow one to the next.
//!
//! Plugins can't add to Pumpkin's world generation, so roads are painted into chunks after they
//! load, as players come near. That works because vanilla picks village spots from the world
//! seed alone (see `layout.rs`): every chunk can work out which roads cross it without the land
//! in between existing yet, and neighbouring chunks always agree on where a road goes.
//!
//! So the roads between villages stand out from village streets, lantern posts line them, and
//! each village gets a sign for every road leaving it, saying where that road goes.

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
        world::{BlockFlags, World, get_block_by_name, resolve_block_state},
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
/// Lantern posts stand beside every road this many blocks apart, so it can be followed at night.
const POST_SPACING: i32 = 32;
/// How far a post stands from the middle of the road: just past its edge, out of the way.
const POST_OFFSET: f64 = ROAD_HALF_WIDTH + 1.0;
/// No posts this close to either end, where the road runs through the village.
const POST_CLEARANCE: f64 = 32.0;
/// A village's sign for a road stands on that road's line, between these distances from the
/// village center, so from the center every sign is in the direction of the village it names.
const SIGN_NEAREST: i32 = 4;
const SIGN_FURTHEST: i32 = 20;

/// Saved in each chunk once its roads are drawn, so they're only drawn once, even after a restart.
const NAMESPACE: &str = "village-roads";
/// Change this when the drawing rules change, so chunks drawn before get drawn again. Drawing
/// twice only fills in what's missing.
const DRAWN_KEY: &str = "drawn-v3";
/// Saved in a village's start chunk once the village's signs are up.
const SIGNS_KEY: &str = "signs-v1";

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
    post: u16,
    lantern: u16,
    /// A standing sign for each of its 16 rotations.
    signs: [u16; 16],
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
        let signs: Option<Vec<u16>> = (0..16)
            .map(|rotation| {
                resolve_block_state("oak_sign", &[("rotation".into(), rotation.to_string())])
            })
            .collect();
        let (
            Some(air),
            Some(dirt_path),
            Some(gravel),
            Some(bridge),
            Some(post),
            Some(lantern),
            Some(Ok(signs)),
        ) = (
            state("air"),
            state("dirt_path"),
            state("gravel"),
            state("oak_planks"),
            state("oak_fence"),
            state("lantern"),
            signs.map(<[u16; 16]>::try_from),
        )
        else {
            tracing::error!("village-roads couldn't find its blocks and won't draw roads");
            return Ok(());
        };
        let _ = PALETTE.set(Palette {
            air,
            dirt_path,
            gravel,
            bridge,
            post,
            lantern,
            signs,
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
            let Some(chunk) = world.get_chunk(chunk_x, chunk_z) else {
                continue;
            };
            let needs_roads = !chunk.has_custom_data(NAMESPACE, DRAWN_KEY);
            // Only the chunk a village could start in puts up its signs. Whether a village
            // really is there gets checked later, with the rest of the village lookups.
            let start_chunk = layout::village_chunk(
                world.get_seed(),
                layout::region_of_chunk((chunk_x, chunk_z)),
            ) == (chunk_x, chunk_z);
            let needs_signs = start_chunk && !chunk.has_custom_data(NAMESPACE, SIGNS_KEY);
            if !needs_roads && !needs_signs {
                continue;
            }
            budget -= 1;

            let Ok(roads) = roads_through_chunk(&world, chunk_x, chunk_z).await else {
                continue;
            };
            if needs_roads {
                if !roads.is_empty() {
                    tracing::info!(
                        "village-roads is drawing roads in chunk {chunk_x} {chunk_z} (blocks {} {})",
                        chunk_x * 16,
                        chunk_z * 16
                    );
                }
                draw_chunk(&world, chunk_x, chunk_z, &roads, palette).await;

                // If the chunk unloaded while we drew, it isn't marked and the next visit draws
                // it again. Drawing twice only fills in what's missing.
                if let Some(chunk) = world.get_chunk(chunk_x, chunk_z) {
                    chunk.set_custom_data(NAMESPACE, DRAWN_KEY, &byte_tree(1));
                }
            }
            if needs_signs
                && put_up_signs(&world, chunk_x, chunk_z, &roads, palette)
                    .await
                    .is_ok()
                && let Some(chunk) = world.get_chunk(chunk_x, chunk_z)
            {
                chunk.set_custom_data(NAMESPACE, SIGNS_KEY, &byte_tree(1));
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

/// Like "412 blocks north-east (at 300 -120)".
fn describe_way(from: (f64, f64), to: (f64, f64)) -> String {
    let blocks = distance(from, to).round();
    if blocks < 2.0 {
        return "right here".to_string();
    }
    format!(
        "{blocks} blocks {} (at {} {})",
        compass(from, to),
        to.0.round(),
        to.1.round()
    )
}

/// Which way `to` is from `from`, like "north-east". North is towards negative z, east towards
/// positive x.
fn compass(from: (f64, f64), to: (f64, f64)) -> &'static str {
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
    DIRECTIONS[sector]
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

    for &(a, b) in roads {
        for (x, z) in layout::post_spots(a, b, POST_SPACING, POST_OFFSET, POST_CLEARANCE) {
            if (x >> 4, z >> 4) == (chunk_x, chunk_z) {
                draw_post(world, x, z, palette).await;
            }
        }
    }
}

/// Turns the ground at one spot into road. Only natural ground changes, so houses, farms,
/// village streets and anything players built stay as they are, and drawing twice is harmless.
async fn draw_column(world: &World, x: i32, z: i32, palette: &Palette) {
    let Some((y, ground)) = find_ground(world, x, z) else {
        return;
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
    if make_headroom(world, x, y, z, palette).await {
        set(world, x, y, z, road).await;
    }
}

/// A fence post with a lantern on top, beside the road. Like the road, it only goes on natural
/// ground. On the second visit the post itself is the ground found, so nothing changes.
async fn draw_post(world: &World, x: i32, z: i32, palette: &Palette) {
    let Some((y, Kind::Soil | Kind::Rock)) = find_ground(world, x, z) else {
        return;
    };
    if make_headroom(world, x, y, z, palette).await {
        set(world, x, y + 1, z, palette.post).await;
        set(world, x, y + 2, z, palette.lantern).await;
    }
}

/// The first block from the top that isn't air, plants or leaves, and what kind it is.
fn find_ground(world: &World, x: i32, z: i32) -> Option<(i32, Kind)> {
    let top = world.get_top_block_y(x, z);
    let mut y = top;
    loop {
        if y < top - MAX_DEPTH {
            return None;
        }
        match kind_at(world, x, y, z) {
            Kind::Air | Kind::Plant | Kind::Leaves => y -= 1,
            kind => return Some((y, kind)),
        }
    }
}

/// Clears plants and leaves from the blocks above the ground at `y`. Returns false, changing
/// nothing, if anything else is in the way, which means something stands here.
async fn make_headroom(world: &World, x: i32, y: i32, z: i32, palette: &Palette) -> bool {
    let mut clear = Vec::new();
    for above in y + 1..=y + HEADROOM {
        match kind_at(world, x, above, z) {
            Kind::Air => {}
            Kind::Plant | Kind::Leaves => clear.push(above),
            _ => return false,
        }
    }
    // Top down, so a tall flower's upper half never floats on its own.
    for above in clear.into_iter().rev() {
        set(world, x, above, z, palette.air).await;
    }
    true
}

/// Puts up a sign for each road leaving the village that starts in this chunk, if one does.
async fn put_up_signs(
    world: &World,
    chunk_x: i32,
    chunk_z: i32,
    roads: &[(Point, Point)],
    palette: &Palette,
) -> std::result::Result<(), NotReady> {
    let region = layout::region_of_chunk((chunk_x, chunk_z));
    let Some(village) = village_in_region(world, region).await? else {
        return Ok(());
    };
    // Signs stand up to SIGN_FURTHEST blocks from the village's corner, which can be in the two
    // chunks before this one or the one after, in either direction. Only reading blocks from
    // loaded chunks gives the real ground, so wait until all of them are.
    let reach = (SIGN_FURTHEST + 15) / 16;
    for dx in -reach..=reach {
        for dz in -reach..=reach {
            if !world.is_chunk_loaded(chunk_x + dx, chunk_z + dz) {
                return Err(NotReady);
            }
        }
    }

    let mut signs = 0;
    for &(a, b) in roads {
        let other = match village {
            v if v == a => b,
            v if v == b => a,
            _ => continue,
        };
        if put_up_sign(world, village, other, palette).await {
            signs += 1;
        }
    }
    tracing::info!(
        "village-roads put up {signs} road signs in the village at {} {}",
        village.0,
        village.1
    );
    Ok(())
}

/// Puts up a sign on the road from `village` to `other`, facing back to the village center, and
/// says where the road goes. Returns false if there was nowhere to put it.
async fn put_up_sign(world: &World, village: Point, other: Point, palette: &Palette) -> bool {
    // Every spot along the road with solid ground and nothing but plants above it.
    let mut spots = Vec::new();
    for (x, z) in layout::columns_along(village, other, SIGN_NEAREST, SIGN_FURTHEST) {
        if let Some((y, ground)) = find_ground(world, x, z)
            && ground != Kind::Water
            && world.get_block_state(BlockPos { x, y, z }).is_solid
        {
            spots.push((x, y, z));
        }
    }
    // Roofs and walls stand well above the streets and yards around them, so the lowest ground
    // along the way is where people walk. The first spot about that low gets the sign.
    let Some(lowest) = spots.iter().map(|&(_, y, _)| y).min() else {
        tracing::warn!(
            "village-roads found no spot for the sign at {} {} pointing to {} {}",
            village.0,
            village.1,
            other.0,
            other.1
        );
        return false;
    };
    let Some(&(x, y, z)) = spots.iter().find(|&&(_, y, _)| y <= lowest + 1) else {
        return false;
    };
    if !make_headroom(world, x, y, z, palette).await {
        return false;
    }

    let rotation = layout::sign_rotation((x, z), village);
    let pos = BlockPos { x, y: y + 1, z };
    set(world, x, y + 1, z, palette.signs[usize::from(rotation)]).await;

    let to_f64 = |p: Point| (f64::from(p.0), f64::from(p.1));
    let blocks = layout::distance_squared(village, other).isqrt();
    let lines = [
        "Road to village".to_string(),
        compass(to_f64(village), to_f64(other)).to_string(),
        format!("{blocks} blocks"),
        format!("{} {}", other.0, other.1),
    ];
    if let Err(error) = world.set_block_entity_nbt(pos, &sign_nbt(&lines)) {
        tracing::warn!(
            "village-roads couldn't write the sign at {x} {} {z}: {error}",
            y + 1
        );
    }
    true
}

/// A sign's block entity as NBT, the game's binary format for saved data, which is what
/// `set_block_entity_nbt` reads. The same text goes on both sides, in glowing letters so it
/// can be read at night, and the sign is waxed so nobody edits it by accident.
fn sign_nbt(lines: &[String; 4]) -> Vec<u8> {
    // Each value starts with its type, and named ones follow it with their name.
    const END: u8 = 0;
    const BYTE: u8 = 1;
    const STRING: u8 = 8;
    const LIST: u8 = 9;
    const COMPOUND: u8 = 10;

    fn string(nbt: &mut Vec<u8>, text: &str) {
        // Sign lines here are plain ASCII, which NBT strings store as is.
        nbt.extend((text.len() as u16).to_be_bytes());
        nbt.extend(text.as_bytes());
    }
    fn named(nbt: &mut Vec<u8>, kind: u8, name: &str) {
        nbt.push(kind);
        string(nbt, name);
    }
    let side = |nbt: &mut Vec<u8>, name: &str| {
        named(nbt, COMPOUND, name);
        named(nbt, LIST, "messages");
        nbt.push(STRING);
        nbt.extend((lines.len() as i32).to_be_bytes());
        for line in lines {
            string(nbt, line);
        }
        named(nbt, STRING, "color");
        string(nbt, "black");
        named(nbt, BYTE, "has_glowing_text");
        nbt.push(1);
        nbt.push(END);
    };

    let mut nbt = vec![COMPOUND];
    named(&mut nbt, STRING, "id");
    string(&mut nbt, "minecraft:sign");
    side(&mut nbt, "front_text");
    side(&mut nbt, "back_text");
    named(&mut nbt, BYTE, "is_waxed");
    nbt.push(1);
    nbt.push(END);
    nbt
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
