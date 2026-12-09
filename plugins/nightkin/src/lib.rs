//! nightkin: eat sweet berries and, for a few minutes, monsters treat you as one of their own.
//! They won't attack you, and right-clicking one opens its shop.
//!
//! Pumpkin's villager trading screen isn't available to plugins, so a shop is a one-row chest
//! instead. Each slot shows what you get, its description says what it costs, and clicking it
//! makes the trade.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use pumpkin_plugin_api_v0_2::{
    Context, EntityType, EventPriority, ItemStack, ItemStackExt, Player, Plugin, PluginMetadata,
    Result, Screen, Server, TextComponent,
    events::{
        EntityDamageByEntityEvent, EntityTargetEvent, EventHandler, EventRef, InventoryClickEvent,
        InventoryCloseEvent, PlayerInteractEntityEvent, PlayerItemConsumeEvent, PlayerLeaveEvent,
    },
    host::{
        common::{ClickType, GameMode, NamedColor},
        event::EntityInteractionAction,
        gui::Gui,
        sounds::{Sound, SoundCategory},
        status_effect::{StatusEffectInstance, StatusEffectType},
    },
    register_plugin,
    scheduler::{cancel_task, schedule_delayed_task},
};

/// 20 ticks = 1 second.
const NIGHTKIN_TICKS: u32 = 3 * 60 * 20;
/// Eating takes 1.6 seconds (32 ticks). We check whether it worked a little after that.
const EAT_CHECK_TICKS: u64 = 40;
/// Monsters this close that were already chasing you stop when you become nightkin, in blocks.
const CALM_RADIUS: f64 = 32.0;
/// How many of its `sells` trades each monster offers.
const OFFERS: usize = 3;

/// Players who are nightkin right now, by entity id, with the task that will end it.
/// Events about targets and damage only tell us entity ids, so that's what we key on.
static NIGHTKIN: Mutex<BTreeMap<i32, u32>> = Mutex::new(BTreeMap::new());
/// The trades each player has open, by entity id, in slot order.
static OPEN_SHOPS: Mutex<BTreeMap<i32, Vec<&'static Trade>>> = Mutex::new(BTreeMap::new());

fn nightkin() -> MutexGuard<'static, BTreeMap<i32, u32>> {
    NIGHTKIN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn open_shops() -> MutexGuard<'static, BTreeMap<i32, Vec<&'static Trade>>> {
    OPEN_SHOPS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_nightkin(entity_id: i32) -> bool {
    nightkin().contains_key(&entity_id)
}

/// Events use signed entity ids, entity handles unsigned ones. They're the same number.
fn entity_id(player: &Player) -> i32 {
    player.as_entity().get_id() as i32
}

/// One trade: give `pay_count` of `pay`, get `get_count` of `get`.
struct Trade {
    pay: &'static str,
    pay_count: u8,
    get: &'static str,
    get_count: u8,
}

const fn trade(pay_count: u8, pay: &'static str, get_count: u8, get: &'static str) -> Trade {
    Trade {
        pay,
        pay_count,
        get,
        get_count,
    }
}

struct Shop {
    name: &'static str,
    /// Every monster of this kind offers this, so there's always a way to earn emeralds.
    buys: Trade,
    /// Each monster offers its own `OFFERS` of these, so it's worth visiting more than one.
    sells: &'static [Trade],
}

impl Shop {
    /// The trades one monster offers, in slot order.
    ///
    /// The picks are seeded with the monster's entity id, so the same monster always offers
    /// the same trades. Otherwise closing and reopening its shop would reroll them.
    fn trades_of(&'static self, monster_id: i32) -> Vec<&'static Trade> {
        let mut rng = fastrand::Rng::with_seed(monster_id as u64);
        let mut trades = vec![&self.buys];
        trades.extend(rng.choose_multiple(self.sells, OFFERS));
        trades
    }
}

// Each monster buys one thing for an emerald, mostly what it drops, and sells things that suit it.
static ZOMBIE: Shop = Shop {
    name: "Zombie",
    buys: trade(8, "rotten_flesh", 1, "emerald"),
    sells: &[
        trade(1, "emerald", 2, "carrot"),
        trade(1, "emerald", 2, "potato"),
        trade(1, "emerald", 1, "carved_pumpkin"),
        trade(1, "emerald", 4, "feather"),
        trade(2, "emerald", 1, "iron_ingot"),
        trade(3, "emerald", 1, "iron_shovel"),
        trade(4, "emerald", 1, "iron_sword"),
        trade(5, "emerald", 1, "iron_helmet"),
    ],
};
static SKELETON: Shop = Shop {
    name: "Skeleton",
    buys: trade(10, "bone", 1, "emerald"),
    sells: &[
        trade(1, "emerald", 16, "arrow"),
        trade(1, "emerald", 8, "bone_meal"),
        trade(2, "emerald", 4, "spectral_arrow"),
        trade(3, "emerald", 1, "bow"),
        trade(3, "emerald", 1, "chainmail_boots"),
        trade(4, "emerald", 1, "crossbow"),
        trade(4, "emerald", 1, "chainmail_helmet"),
        trade(12, "emerald", 1, "skeleton_skull"),
    ],
};
static CREEPER: Shop = Shop {
    name: "Creeper",
    buys: trade(5, "gunpowder", 1, "emerald"),
    sells: &[
        trade(1, "emerald", 8, "sand"),
        trade(1, "emerald", 2, "fire_charge"),
        trade(1, "emerald", 3, "firework_rocket"),
        trade(2, "emerald", 1, "flint_and_steel"),
        trade(3, "emerald", 1, "tnt"),
        trade(8, "emerald", 1, "music_disc_cat"),
        trade(8, "emerald", 1, "music_disc_13"),
        trade(12, "emerald", 1, "creeper_head"),
    ],
};
static SPIDER: Shop = Shop {
    name: "Spider",
    buys: trade(8, "string", 1, "emerald"),
    sells: &[
        trade(1, "emerald", 2, "cobweb"),
        trade(1, "emerald", 2, "spider_eye"),
        trade(1, "emerald", 2, "brown_mushroom"),
        trade(1, "emerald", 4, "white_wool"),
        trade(2, "emerald", 1, "lead"),
        trade(2, "emerald", 1, "fishing_rod"),
        trade(2, "emerald", 1, "fermented_spider_eye"),
        trade(4, "emerald", 1, "saddle"),
    ],
};
static ENDERMAN: Shop = Shop {
    name: "Enderman",
    buys: trade(2, "ender_pearl", 1, "emerald"),
    sells: &[
        trade(1, "emerald", 4, "chorus_fruit"),
        trade(1, "emerald", 4, "grass_block"),
        trade(1, "emerald", 8, "end_stone"),
        trade(1, "emerald", 4, "purpur_block"),
        trade(2, "emerald", 2, "obsidian"),
        trade(4, "emerald", 1, "ender_pearl"),
        trade(8, "emerald", 1, "ender_eye"),
        trade(10, "emerald", 1, "shulker_shell"),
    ],
};
static WITCH: Shop = Shop {
    name: "Witch",
    buys: trade(16, "sweet_berries", 1, "emerald"),
    sells: &[
        trade(1, "emerald", 4, "redstone"),
        trade(1, "emerald", 4, "glowstone_dust"),
        trade(1, "emerald", 3, "glass_bottle"),
        trade(1, "emerald", 4, "sugar"),
        trade(2, "emerald", 2, "nether_wart"),
        trade(3, "emerald", 1, "blaze_powder"),
        trade(3, "emerald", 1, "glistering_melon_slice"),
        trade(4, "emerald", 1, "brewing_stand"),
    ],
};

/// Monster variants share a shop: a husk sells what a zombie sells.
fn shop_for(kind: EntityType) -> Option<&'static Shop> {
    match kind {
        EntityType::Zombie
        | EntityType::Husk
        | EntityType::Drowned
        | EntityType::ZombieVillager => Some(&ZOMBIE),
        EntityType::Skeleton | EntityType::Stray | EntityType::Bogged => Some(&SKELETON),
        EntityType::Creeper => Some(&CREEPER),
        EntityType::Spider | EntityType::CaveSpider => Some(&SPIDER),
        EntityType::Enderman => Some(&ENDERMAN),
        EntityType::Witch => Some(&WITCH),
        _ => None,
    }
}

/// The mobs nightkin are friends with. Iron golems and wolves aren't fooled.
fn is_monster(kind: EntityType) -> bool {
    matches!(
        kind,
        EntityType::Blaze
            | EntityType::Bogged
            | EntityType::Breeze
            | EntityType::CaveSpider
            | EntityType::Creaking
            | EntityType::Creeper
            | EntityType::Drowned
            | EntityType::ElderGuardian
            | EntityType::Enderman
            | EntityType::Endermite
            | EntityType::Evoker
            | EntityType::Ghast
            | EntityType::Guardian
            | EntityType::Hoglin
            | EntityType::Husk
            | EntityType::Illusioner
            | EntityType::MagmaCube
            | EntityType::Parched
            | EntityType::Phantom
            | EntityType::Piglin
            | EntityType::PiglinBrute
            | EntityType::Pillager
            | EntityType::Ravager
            | EntityType::Shulker
            | EntityType::Silverfish
            | EntityType::Skeleton
            | EntityType::Slime
            | EntityType::Spider
            | EntityType::Stray
            | EntityType::Vex
            | EntityType::Vindicator
            | EntityType::Warden
            | EntityType::Witch
            | EntityType::Wither
            | EntityType::WitherSkeleton
            | EntityType::Zoglin
            | EntityType::Zombie
            | EntityType::ZombieVillager
            | EntityType::ZombifiedPiglin
    )
}

/// Finds an online player by entity id.
fn find_player(server: &Server, entity_id: i32) -> Option<Player> {
    server
        .get_all_players()
        .into_iter()
        .find(|player| self::entity_id(player) == entity_id)
}

/// Whether the entity with this id, in the player's world, is a monster.
fn is_monster_near(player: &Player, entity_id: i32) -> bool {
    player
        .get_world()
        .get_entity_by_id(entity_id)
        .is_some_and(|entity| is_monster(entity.get_type()))
}

/// Turns `rotten_flesh` into `Rotten Flesh`.
fn display_name(item: &str) -> String {
    item.split('_')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn colored(text: &str, color: NamedColor) -> TextComponent {
    TextComponent::text(text).color_named(color)
}

struct Nightkin;

impl Plugin for Nightkin {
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
        // `true` = the handler may cancel the event, `false` = it only reads it.
        context.register_event_handler::<PlayerItemConsumeEvent, _>(
            EatSweetBerries,
            EventPriority::Normal,
            false,
        );
        context.register_event_handler::<EntityTargetEvent, _>(
            IgnoreNightkin,
            EventPriority::Normal,
            true,
        );
        context.register_event_handler::<EntityDamageByEntityEvent, _>(
            KeepTheTruce,
            EventPriority::Normal,
            true,
        );
        context.register_event_handler::<PlayerInteractEntityEvent, _>(
            OpenShop,
            EventPriority::Normal,
            false,
        );
        context.register_event_handler::<InventoryClickEvent, _>(
            ShopClick,
            EventPriority::Normal,
            true,
        );
        context.register_event_handler::<InventoryCloseEvent, _>(
            CloseShop,
            EventPriority::Normal,
            false,
        );
        context.register_event_handler::<PlayerLeaveEvent, _>(Forget, EventPriority::Normal, false);

        tracing::info!("nightkin loaded");
        Ok(())
    }
}

/// Makes the player nightkin, or starts their time again if they already are.
async fn become_nightkin(player: &Player) {
    let id = entity_id(player);
    let uuid = player.get_id();
    let end_task = schedule_delayed_task(u64::from(NIGHTKIN_TICKS), move |server| async move {
        if nightkin().remove(&id).is_none() {
            return;
        }
        if let Some(player) = server.get_player_by_uuid(uuid) {
            player.send_system_message(
                colored("You are no longer nightkin.", NamedColor::Gray),
                false,
            );
        }
    });
    // Eating more sweet berries starts the time again, so the old ending must not happen.
    let earlier_end = nightkin().insert(id, end_task);
    if let Some(task) = earlier_end {
        cancel_task(task);
    }

    // Night vision suits the night, and its icon shows the player how much time is left.
    player
        .add_effect(StatusEffectInstance {
            effect_type: StatusEffectType::NightVision,
            duration: NIGHTKIN_TICKS,
            amplifier: 0,
            ambient: false,
            show_particles: false,
            show_icon: true,
        })
        .await;

    // Stopping new attacks isn't enough: monsters already chasing you keep their target.
    let player_entity = player.as_entity();
    for entity in player_entity.get_nearby_entities(CALM_RADIUS, CALM_RADIUS / 2.0, CALM_RADIUS) {
        let Some(mob) = entity.as_mob() else {
            continue;
        };
        let chasing_player = mob
            .get_target()
            .is_some_and(|target| target.get_id() == player_entity.get_id());
        if chasing_player && is_monster(entity.get_type()) {
            mob.set_target(None);
        }
    }

    if earlier_end.is_none() {
        player.send_system_message(
            colored(
                "The night accepts you. Monsters leave you alone, and will trade if you right-click them.",
                NamedColor::DarkPurple,
            ),
            false,
        );
    }
}

/// Starts nightkin when a player eats sweet berries.
struct EatSweetBerries;

impl EventHandler<PlayerItemConsumeEvent> for EatSweetBerries {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerItemConsumeEvent>) {
        let Ok(eat) = event.get() else {
            return;
        };
        let item = eat.item_name.trim_start_matches("minecraft:");
        if eat.cancelled || item != "sweet_berries" {
            return;
        }

        // This event fires when the player starts eating, and even when they can't eat at all
        // because they're full. So wait until eating would be done, and only count it if their
        // hunger bar went up. Hunger never changes in Creative, so there we skip that check.
        let food_before = eat.player.get_food_level();
        let uuid = eat.player.get_id();
        schedule_delayed_task(EAT_CHECK_TICKS, move |server| async move {
            let Some(player) = server.get_player_by_uuid(uuid) else {
                return; // They logged out.
            };
            let creative = player.get_gamemode() == GameMode::Creative;
            if creative || player.get_food_level() > food_before {
                become_nightkin(&player).await;
            }
        });
    }
}

/// Stops monsters from choosing a nightkin player as their target.
struct IgnoreNightkin;

impl EventHandler<EntityTargetEvent> for IgnoreNightkin {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityTargetEvent>) {
        let Ok(target) = event.get() else {
            return;
        };
        let Some(player_id) = target.target_id.filter(|id| is_nightkin(*id)) else {
            return;
        };
        let Some(player) = find_player(&server, player_id) else {
            return;
        };
        if is_monster_near(&player, target.entity_id) {
            // Cancelling keeps the monster's previous target, which is never the player:
            // we cleared those when they became nightkin.
            let _ = event.update(|target| target.cancelled = true);
        }
    }
}

/// Monsters can't hurt nightkin. A nightkin who hurts a monster breaks the truce.
struct KeepTheTruce;

impl EventHandler<EntityDamageByEntityEvent> for KeepTheTruce {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageByEntityEvent>) {
        let Ok(hit) = event.get() else {
            return;
        };

        // A monster can be mid-swing at the moment the player becomes nightkin.
        if is_nightkin(hit.entity_id) {
            if let Some(player) = find_player(&server, hit.entity_id)
                && is_monster_near(&player, hit.damager_id)
            {
                let _ = event.update(|hit| hit.cancelled = true);
            }
            return;
        }

        if is_nightkin(hit.damager_id)
            && let Some(player) = find_player(&server, hit.damager_id)
            && is_monster_near(&player, hit.entity_id)
        {
            let Some(end_task) = nightkin().remove(&hit.damager_id) else {
                return;
            };
            cancel_task(end_task);
            player.remove_effect(StatusEffectType::NightVision);
            player.send_system_message(
                colored(
                    "You attacked a monster. The night turns against you.",
                    NamedColor::DarkRed,
                ),
                false,
            );
        }
    }
}

/// Opens a monster's shop when a nightkin player right-clicks it.
struct OpenShop;

impl EventHandler<PlayerInteractEntityEvent> for OpenShop {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerInteractEntityEvent>) {
        let Ok(click) = event.get() else {
            return;
        };
        let player = click.player;
        let id = entity_id(&player);
        // Clients before 26.1 send both `interact` and `interact-at` for one right-click, while
        // newer ones only send `interact-at`. So take either; the check below skips repeats.
        if click.cancelled || click.action == EntityInteractionAction::Attack || !is_nightkin(id) {
            return;
        }

        let Some(entity) = player.get_world().get_entity_by_id(click.entity_id) else {
            return;
        };
        let kind = entity.get_type();
        if !is_monster(kind) {
            return;
        }
        let Some(shop) = shop_for(kind) else {
            player.send_system_message(
                colored("This one has nothing to trade.", NamedColor::Gray),
                true,
            );
            return;
        };

        // One right-click can reach us more than once (per hand, and per packet kind above).
        // Only the first one opens the shop.
        let trades = shop.trades_of(click.entity_id);
        if open_shops().insert(id, trades.clone()).is_some() {
            return;
        }

        let title = TextComponent::text(&format!("{}'s Trades", shop.name));
        let gui = Gui::new(Screen::Generic9x1, title);
        gui.set_allow_grab_items(false).await;
        gui.set_allow_put_items(false).await;
        for (slot, trade) in (0..).zip(trades) {
            gui.set_item(slot, trade_icon(trade).await).await;
        }
        player.open_gui(gui).await;
    }
}

/// What the player sees in the shop: the item they'd get, with the price underneath.
async fn trade_icon(trade: &Trade) -> ItemStack {
    // Item descriptions are purple and italic unless told otherwise.
    let line = |text: &str, color| colored(text, color).italic(false);
    let price = format!("Costs {} {}", trade.pay_count, display_name(trade.pay));

    let icon = ItemStack::of(trade.get, trade.get_count);
    icon.set_lore(vec![
        line(&price, NamedColor::Gray),
        line("Click to trade", NamedColor::Yellow),
    ])
    .await;
    icon
}

/// Handles clicks while a shop is open.
struct ShopClick;

impl EventHandler<InventoryClickEvent> for ShopClick {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryClickEvent>) {
        let Ok(click) = event.get() else {
            return;
        };
        let Some(trades) = open_shops().get(&entity_id(&click.player)).cloned() else {
            return;
        };
        // Shops are one-row chests. If some other window is open, we missed the shop closing,
        // and blocking this click would lock the player out of their inventory.
        if click.window_type != Some(Screen::Generic9x1) {
            return;
        }

        // Nothing moves while a shop is open, not even in the player's own inventory.
        // Otherwise tricks like double-clicking an emerald could pull the emerald icon out of
        // the shop. We hand out the goods ourselves.
        let _ = event.update(|click| click.cancelled = true);

        // Slots 0-8 are the shop row. A click from an outdated window has no `clicked-item`.
        let plain_click = matches!(click.click_type, ClickType::Left | ClickType::Right);
        let Some(trade) = usize::try_from(click.slot)
            .ok()
            .and_then(|slot| trades.get(slot).copied())
        else {
            return;
        };
        if !plain_click || click.clicked_item.is_none() {
            return;
        }

        // Let the server finish undoing the click before we change the inventory, so our
        // changes aren't undone with it.
        let uuid = click.player.get_id();
        schedule_delayed_task(1, move |server| async move {
            if let Some(player) = server.get_player_by_uuid(uuid) {
                make_trade(&player, trade).await;
            }
        });
    }
}

async fn make_trade(player: &Player, trade: &Trade) {
    let inventory = player.get_inventory();
    let storage = inventory.as_inventory();

    if storage.count_item(trade.pay) < u32::from(trade.pay_count) {
        let message = format!("You need {} {}.", trade.pay_count, display_name(trade.pay));
        player.send_system_message(colored(&message, NamedColor::Red), true);
        player.play_sound(Sound::EntityVillagerNo, SoundCategory::Neutral, 1.0, 0.6);
        return;
    }

    storage
        .remove_by_id(trade.pay.into(), u32::from(trade.pay_count))
        .await;
    // A full inventory drops the goods at the player's feet.
    inventory
        .give_item(ItemStack::of(trade.get, trade.get_count), true)
        .await;
    inventory.sync();
    // A low pitch makes the villager's "yes" sound like a monster's.
    player.play_sound(Sound::EntityVillagerYes, SoundCategory::Neutral, 1.0, 0.6);
}

/// Forgets the open shop when it closes.
struct CloseShop;

impl EventHandler<InventoryCloseEvent> for CloseShop {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        let Ok(close) = event.get() else {
            return;
        };
        open_shops().remove(&entity_id(&close.player));
    }
}

/// Entity ids change when a player rejoins, so forget everything about players who leave.
struct Forget;

impl EventHandler<PlayerLeaveEvent> for Forget {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        let Ok(leave) = event.get() else {
            return;
        };
        let id = entity_id(&leave.player);
        open_shops().remove(&id);
        let end_task = nightkin().remove(&id);
        if let Some(task) = end_task {
            cancel_task(task);
        }
    }
}

register_plugin!(Nightkin);
