# bed-teleport

Adds a command that takes you back to your bed:

```
/bed
```

Every player can use it.

## Things to know

- **Use a bed after installing.** The plugin only notices a bed at the moment it becomes your spawn point, which happens when you right-click it (you don't have to sleep). Beds set before the plugin was installed aren't known.
- **It has to be a new spawn.** Right-clicking the bed that's *already* your spawn doesn't count, because Pumpkin doesn't report a change. Use a different bed, or break and replace yours.
- **Only beds count.** Respawn anchors and spawn points set with `/spawnpoint` are ignored.
- **You arrive with 5 seconds of Slow Falling.** The ground around your bed can reach your game a moment after you do. If you fall through it, you can't get hurt, and after 3 seconds the plugin puts you back on the bed.
- **The bed is remembered across restarts.** It's saved with the player's data.
- **A broken bed still counts.** If the bed is destroyed, `/bed` still takes you to where it was.
- **It's `/bed`, not `/teleport`.** Pumpkin already has `/teleport` (and `/tp`), the regular command for moving players.

## Permission

| Permission | Default | Allows |
| --- | --- | --- |
| `bed-teleport:command.bed` | Everyone | Running `/bed` |

## Build

```sh
cargo build --release -p bed-teleport
```

Then copy `target/wasm32-wasip3/release/bed_teleport.wasm` into your server's `plugins/` folder.
