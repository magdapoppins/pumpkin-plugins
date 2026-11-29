# rainbow-flowers

Every 5 seconds, flowers near players randomly turn into other flowers: a red poppy might become a blue cornflower, then a white tulip.

Minecraft draws each flower in fixed colors, so a plugin can't repaint one. Swapping the flower type is how it changes color.

## Things to know

- **Only flowers close to a player change**: within 8 blocks sideways and 3 blocks up or down.
- **Each flower has a 1 in 4 chance** to change every 5 seconds.
- **Only one-block flowers are used**: dandelion, poppy, blue orchid, allium, azure bluet, the four tulips, oxeye daisy, cornflower and lily of the valley. Tall flowers like sunflowers and roses are left alone, and so is the wither rose.
- **Changes are permanent.** The new flower stays after the server restarts.

To adjust any of this, change the constants at the top of [`src/lib.rs`](src/lib.rs).

## Build

```sh
cargo build --release -p rainbow-flowers
```

Then copy `target/wasm32-wasip3/release/rainbow_flowers.wasm` into your server's `plugins/` folder.
