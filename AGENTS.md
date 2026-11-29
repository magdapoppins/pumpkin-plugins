# Agent instructions

Small, readable example plugins for the Pumpkin Minecraft server. Read [README.md](README.md) first: it covers requirements, building, installing and the shape every plugin follows.

## Finding the plugins

Each folder under `plugins/` is one plugin and one crate in the Cargo workspace. List them with `ls plugins/`. Don't rely on the README table, which can lag behind. Each plugin's own `README.md` says what it does and how it works.

## Building

Run all commands from the repo root. `.cargo/config.toml` sets the target to `wasm32-wasip3`, and `rust-toolchain.toml` installs it on the first build, so don't pass `--target`.

```sh
cargo build --release                 # every plugin
cargo build --release -p <plugin>     # one plugin, <plugin> = folder name under plugins/
```

Output: `target/wasm32-wasip3/release/<plugin>.wasm`, with hyphens in the name turned into underscores (`welcome-message` → `welcome_message.wasm`).

Before calling a change done, run:

```sh
cargo build --release
cargo clippy --release
cargo fmt --check
```

Report any failures as they are. Nothing here can run the plugins in a server, so say so rather than claiming a plugin works in-game.

## Conventions

- One plugin teaches one idea, ideally in a single `src/lib.rs`. Prefer clear code over clever code. Write comments that explain *why*, aimed at a reader new to Pumpkin.
- A new plugin gets a folder under `plugins/` with a `Cargo.toml` that inherits workspace fields, a `README.md`, and a row in the root README's plugin table.
- Use only `pumpkin-plugin-api-v0_2` and workspace dependencies. Add new dependencies to `[workspace.dependencies]`, pinned.
- Don't change the Pumpkin `rev` in `Cargo.toml` unless asked. It must match the user's server.
- The plugin API is a preview and changes between commits. Check the API source at the pinned `rev` rather than guessing signatures from memory.
- License is MIT. Don't copy code from Pumpkin's GPL crates into this repo.
