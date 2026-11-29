# welcome-message

Sends each player a private chat message when they join. Other players don't see it, and the normal "joined the game" message is unchanged.

## Build

```sh
cargo build --release -p welcome-message
```

Then copy `target/wasm32-wasip3/release/welcome_message.wasm` into your server's `plugins/` folder.
