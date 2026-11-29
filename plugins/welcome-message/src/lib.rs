//! welcome-message: sends each player a private welcome when they join.

use pumpkin_plugin_api_v0_2::{
    Context, EventPriority, Plugin, PluginMetadata, Result, Server, TextComponent,
    events::{EventHandler, EventRef, PlayerJoinEvent},
    register_plugin,
};

struct WelcomeMessage;

impl Plugin for WelcomeMessage {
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
        // `false` = we only read the event, we never change or cancel it.
        context.register_event_handler::<PlayerJoinEvent, _>(Welcome, EventPriority::Normal, false);

        tracing::info!("welcome-message loaded");
        Ok(())
    }
}

/// Runs every time a player joins.
struct Welcome;

impl EventHandler<PlayerJoinEvent> for Welcome {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        let Ok(join) = event.get() else {
            return;
        };

        let name = join.player.get_name();
        let message = TextComponent::text(&format!("Welcome to this Pumpkin server, {name}! 🎃"));

        // `false` = show it in chat, not above the hotbar.
        join.player.send_system_message(message, false);
    }
}

register_plugin!(WelcomeMessage);
