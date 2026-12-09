# Pumpkin Plugins 🎃

Plugins for [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), the Minecraft server written in Rust.

Welcome to read, copy and change. 

| Plugin | What it does |
| --- | --- |
| [welcome-message](plugins/welcome-message) | Greets players privately when they join |
| [bed-teleport](plugins/bed-teleport) | `/bed` teleports you back to your bed |
| [rainbow-flowers](plugins/rainbow-flowers) | Flowers near players keep changing into other flowers |
| [village-roads](plugins/village-roads) | Paths run between neighbouring villages, so you can follow one to the next |
| [megacities](plugins/megacities) | Villages full of homes, with a villager of every profession and iron golems to guard them |
| [nightkin](plugins/nightkin) | Eat sweet berries and monsters leave you alone and trade with you for a while |

## Requirements

- [Rust](https://rustup.rs) installed with `rustup`.
- A Pumpkin server built from the **same commit** these plugins are pinned to (see `rev` in [`Cargo.toml`](Cargo.toml)), with v0.2 plugin support switched on:

  ```sh
  cargo build --release --features plugin-v0_2   # in your Pumpkin checkout
  ```

  Without the feature, the server logs `this server was built without the plugin-v0_2 feature` and skips the plugins.

Plugins use Pumpkin's v0.2 plugin API, which is still in preview. A plugin built against one version of it may not load on another, so keep the plugins and the server in step.

You don't need to install the WebAssembly target yourself. `rust-toolchain.toml` tells `rustup` to add `wasm32-wasip3` on your first build.

## Build

```sh
# All plugins
cargo build --release

# Just one
cargo build --release -p welcome-message
```

The plugins end up in `target/wasm32-wasip3/release/`, one `.wasm` file each (for example `welcome_message.wasm`).

## Install

1. Copy the `.wasm` file into the `plugins/` folder next to your Pumpkin server. Create the folder if it doesn't exist.
2. Restart the server.
3. Look for a line like `welcome-message loaded` in the server log.

## Write your own

1. Copy a plugin folder, e.g. `cp -r plugins/welcome-message plugins/my-plugin`.
2. Change `name` and `description` in `plugins/my-plugin/Cargo.toml`.
3. Edit `src/lib.rs`, then build with `cargo build --release -p my-plugin`.

New folders under `plugins/` are picked up by the workspace automatically.

Every plugin has the same shape:

- A struct that implements `Plugin`, with `metadata()` describing the plugin.
- `on_load()`, where you register commands and event handlers.
- One small struct per command or event handler.
- `register_plugin!(YourPlugin);` at the bottom.

## Updating Pumpkin

1. Change `rev` in the root `Cargo.toml` to the commit your server runs.
2. Run `cargo update -p pumpkin-plugin-api-v0_2` and `cargo build --release`.
3. Fix whatever the compiler points out. The API is in preview, so expect small changes.

## License

[MIT](LICENSE). Copy the plugins into your own projects freely.

Pumpkin itself is GPL-3.0, but these plugins don't link any of its GPL code. They're WebAssembly components built only against Pumpkin's plugin API crate (`pumpkin-plugin-api-v0_2`), which is licensed MIT OR Apache-2.0, and the server loads them at runtime. That's why MIT works here.
