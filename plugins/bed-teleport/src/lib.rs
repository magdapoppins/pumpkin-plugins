//! bed-teleport: `/bed` teleports a player back to the bed they last used.
//!
//! The plugin API can't read a player's real respawn point, so we remember it ourselves:
//! whenever a player sets their spawn at a bed, we save the bed's position on the player.

use pumpkin_plugin_api_v0_2::{
    Context, EventPriority, PersistentDataHolder, Plugin, PluginMetadata, Result, Server,
    TextComponent,
    commands::CommandHandler,
    events::{EventHandler, EventRef, PlayerSpawnChangeEvent},
    host::{
        command::{Command, CommandError, CommandSender, ConsumedArgs},
        permission::{Permission, PermissionDefault},
        status_effect::{StatusEffectInstance, StatusEffectType},
    },
    register_plugin,
    scheduler::schedule_delayed_task,
};

/// Where the saved bed lives in each player's persistent data.
const DATA_NAMESPACE: &str = "bed-teleport";
const BED_KEY: &str = "bed";

/// Permission nodes must start with the plugin's name.
const PERMISSION: &str = "bed-teleport:command.bed";

/// 20 ticks = 1 second.
const SLOW_FALLING_TICKS: u32 = 5 * 20;
const CHECK_AFTER_TICKS: u64 = 3 * 20;

struct BedTeleport;

impl Plugin for BedTeleport {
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
            description: "Use /bed to teleport to your bed".into(),
            default: PermissionDefault::Allow,
            children: Vec::new(),
        })?;

        context.register_event_handler::<PlayerSpawnChangeEvent, _>(
            RememberBed,
            EventPriority::Normal,
            false,
        );

        let bed = Command::new(&["bed".to_string()], "Teleports you to your bed").execute(GoToBed);
        context.register_command(bed, PERMISSION);

        tracing::info!("bed-teleport loaded");
        Ok(())
    }
}

/// A saved bed: which world it's in and its block position.
struct Bed {
    world: String,
    x: i32,
    y: i32,
    z: i32,
}

impl Bed {
    /// Saved as one text value like `"62 63 -272 world"`, so world and position are always
    /// written together and can never get out of step.
    fn to_saved(&self) -> String {
        format!("{} {} {} {}", self.x, self.y, self.z, self.world)
    }

    fn from_saved(text: &str) -> Option<Self> {
        // The world name goes last because it's the only part that could contain spaces.
        let mut parts = text.splitn(4, ' ');
        Some(Self {
            x: parts.next()?.parse().ok()?,
            y: parts.next()?.parse().ok()?,
            z: parts.next()?.parse().ok()?,
            world: parts.next()?.to_string(),
        })
    }

    /// On top of the bed, in the middle of the block. A bed is 9/16 of a block tall.
    fn standing_spot(&self) -> (f64, f64, f64) {
        (
            f64::from(self.x) + 0.5,
            f64::from(self.y) + 0.5625,
            f64::from(self.z) + 0.5,
        )
    }
}

/// Saves the bed whenever a player sets their spawn at one.
struct RememberBed;

impl EventHandler<PlayerSpawnChangeEvent> for RememberBed {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerSpawnChangeEvent>) {
        let Ok(change) = event.get() else {
            return;
        };
        // Skip spawns another plugin cancelled, and ones set with /spawnpoint (`forced`),
        // which aren't beds and may even be in a different world than the player.
        if change.cancelled || change.forced {
            return;
        }
        let Some(pos) = change.new_spawn else {
            return;
        };

        // The player is standing next to the bed, so it's in their current world. Respawn
        // anchors also set your spawn; we only want beds.
        let world = change.player.get_world();
        if !world.get_block(pos).name.ends_with("_bed") {
            return;
        }

        let bed = Bed {
            world: world.get_name(),
            x: pos.x,
            y: pos.y,
            z: pos.z,
        };
        change
            .player
            .set_string(DATA_NAMESPACE, BED_KEY, &bed.to_saved())
            .await;
    }
}

/// Runs when a player types `/bed`.
struct GoToBed;

impl CommandHandler for GoToBed {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            sender.send_error(TextComponent::text("Only players have a bed."));
            return Ok(0);
        };

        let saved = player.get_string(DATA_NAMESPACE, BED_KEY).await;
        let Some(bed) = saved.as_deref().and_then(Bed::from_saved) else {
            sender.send_error(TextComponent::text(
                "You don't have a bed yet. Use one first.",
            ));
            return Ok(0);
        };
        let Some(world) = server.get_world_by_name(&bed.world) else {
            sender.send_error(TextComponent::text(
                "The world your bed is in isn't loaded.",
            ));
            return Ok(0);
        };

        player
            .teleport(bed.standing_spot(), None, None, world)
            .await;
        // Forget a fall already in progress (e.g. using /bed mid-air).
        player.as_entity().set_fall_distance(0.0);

        // The ground around the bed can reach the player's game a moment after they do, and
        // until then they may fall through it. Slow Falling means that fall can't hurt.
        player
            .add_effect(StatusEffectInstance {
                effect_type: StatusEffectType::SlowFalling,
                duration: SLOW_FALLING_TICKS,
                amplifier: 0,
                ambient: false,
                show_particles: false,
                show_icon: true,
            })
            .await;

        // Once the ground has loaded, put them back on the bed if they did fall.
        let player_id = player.get_id();
        schedule_delayed_task(CHECK_AFTER_TICKS, move |server| async move {
            let Some(player) = server.get_player_by_uuid(player_id) else {
                return; // They logged out.
            };
            let target = bed.standing_spot();
            let fell_below_bed = player.get_position().1 < target.1 - 1.0;
            if let (true, Some(world)) = (fell_below_bed, server.get_world_by_name(&bed.world)) {
                player.teleport(target, None, None, world).await;
                player.as_entity().set_fall_distance(0.0);
            }
        });

        sender.send_message(TextComponent::text("Teleported to your bed."));
        Ok(1)
    }
}

register_plugin!(BedTeleport);
