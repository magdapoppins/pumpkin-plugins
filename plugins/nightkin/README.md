# nightkin

Eat sweet berries and, for 3 minutes, you're **nightkin**: monsters treat you as one of their own. They won't attack you, and if you right-click one, it opens its shop.

## How it works

- **Becoming nightkin.** Eat sweet berries. Point away from the ground while you eat, or you plant a bush instead. You have to actually eat it, so in Survival you need to be hungry, just like with any food. In Creative you can eat it any time. You get Night Vision for the same 3 minutes, and its icon shows how much time is left. Eating more starts the 3 minutes again.
- **Monsters leave you alone.** They won't pick you as a target, and ones already chasing you within 32 blocks give up. A monster that was mid-swing when you ate can't hurt you either.
- **Don't start a fight.** If you hit a monster, you stop being nightkin straight away.
- **Trading.** Right-click a monster to open its shop. Each slot shows what you get, and its description says what it costs. Click it to trade. The payment comes out of your inventory, and if your inventory is full, the goods drop at your feet.
- **Golems and wolves aren't fooled.** Only monsters are friendly.

## Shops

Monster variants share a shop: husks, drowned and zombie villagers trade like zombies, strays and bogged like skeletons, and cave spiders like spiders. Other monsters have nothing to trade.

| Monster | You pay | You get |
| --- | --- | --- |
| Zombie | 8 rotten flesh | 1 emerald |
| | 1 emerald | 2 carrots |
| | 2 emeralds | 1 iron ingot |
| Skeleton | 10 bones | 1 emerald |
| | 1 emerald | 16 arrows |
| | 3 emeralds | 1 bow |
| Creeper | 5 gunpowder | 1 emerald |
| | 3 emeralds | 1 TNT |
| | 8 emeralds | 1 music disc (Cat) |
| Spider | 8 string | 1 emerald |
| | 1 emerald | 2 cobwebs |
| | 4 emeralds | 1 saddle |
| Enderman | 1 emerald | 4 chorus fruit |
| | 4 emeralds | 1 ender pearl |
| Witch | 16 sweet berries | 1 emerald |
| | 1 emerald | 4 redstone dust |
| | 1 emerald | 4 glowstone dust |

To change the trades, edit the `Shop` tables near the top of [`src/lib.rs`](src/lib.rs).

## Things to know

- **It's a chest, not the villager trading screen.** Pumpkin doesn't let plugins open the real trading screen with their own trades, so each shop is a one-row chest. While a shop is open, nothing in your inventory can be moved.
- **Java players only.** Eating is noticed through an event that Pumpkin only fires for Java Edition players.
- **Milk ends the Night Vision, not nightkin.** You stay nightkin, you just lose the timer icon.
- **Only melee breaks the truce.** Shooting a monster with a bow doesn't count, because the arrow, not you, does the damage.
- **Nightkin doesn't last through a restart or a rejoin.** If you leave the server, you're no longer nightkin when you come back.

## Build

```sh
cargo build --release -p nightkin
```

Then copy `target/wasm32-wasip3/release/nightkin.wasm` into your server's `plugins/` folder.
