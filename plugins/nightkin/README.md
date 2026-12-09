# nightkin

Eat sweet berries and, for 3 minutes, you're **nightkin**: monsters treat you as one of their own. They won't attack you, and if you right-click one, it opens its shop.

## How it works

- **Becoming nightkin.** Eat sweet berries. Point away from the ground while you eat, or you plant a bush instead. You have to actually eat it, so in Survival you need to be hungry, just like with any food. In Creative you can eat it any time. You get Night Vision for the same 3 minutes, and its icon shows how much time is left. Eating more starts the 3 minutes again.
- **Monsters leave you alone.** They won't pick you as a target, and ones already chasing you within 32 blocks give up. A monster that was mid-swing when you ate can't hurt you either.
- **Don't start a fight.** If you hit a monster, you stop being nightkin straight away.
- **Trading.** Right-click a monster to open its shop. Each slot shows what you get, and its description says what it costs. Click it to trade. The payment comes out of your inventory, and if your inventory is full, the goods drop at your feet. Every monster has its own picks, so it pays to shop around.
- **Golems and wolves aren't fooled.** Only monsters are friendly.

## Shops

Monster variants share a shop: husks, drowned and zombie villagers trade like zombies, strays and bogged like skeletons, and cave spiders like spiders. Other monsters have nothing to trade.

Every monster buys one thing for an emerald, so you can always earn some. It also sells 3 things from its kind's list below. Which 3 depends on the monster, and the same monster always offers the same ones.

| Monster | Buys for 1 emerald | Sells 3 of these (price in emeralds) |
| --- | --- | --- |
| Zombie | 8 rotten flesh | 2 carrots (1), 2 potatoes (1), 1 carved pumpkin (1), 4 feathers (1), 1 iron ingot (2), 1 iron shovel (3), 1 iron sword (4), 1 iron helmet (5) |
| Skeleton | 10 bones | 16 arrows (1), 8 bone meal (1), 4 spectral arrows (2), 1 bow (3), 1 chainmail boots (3), 1 crossbow (4), 1 chainmail helmet (4), 1 skeleton skull (12) |
| Creeper | 5 gunpowder | 8 sand (1), 2 fire charges (1), 3 firework rockets (1), 1 flint and steel (2), 1 TNT (3), 1 music disc Cat (8), 1 music disc 13 (8), 1 creeper head (12) |
| Spider | 8 string | 2 cobwebs (1), 2 spider eyes (1), 2 brown mushrooms (1), 4 white wool (1), 1 lead (2), 1 fishing rod (2), 1 fermented spider eye (2), 1 saddle (4) |
| Enderman | 2 ender pearls | 4 chorus fruit (1), 4 grass blocks (1), 8 end stone (1), 4 purpur blocks (1), 2 obsidian (2), 1 ender pearl (4), 1 eye of ender (8), 1 shulker shell (10) |
| Witch | 16 sweet berries | 4 redstone dust (1), 4 glowstone dust (1), 3 glass bottles (1), 4 sugar (1), 2 nether wart (2), 1 blaze powder (3), 1 glistering melon slice (3), 1 brewing stand (4) |

To change the trades, edit the `Shop` tables near the top of [`src/lib.rs`](src/lib.rs). `OFFERS` sets how many of the `sells` list each monster offers.

## Things to know

- **It's a chest, not the villager trading screen.** Pumpkin doesn't let plugins open the real trading screen with their own trades, so each shop is a one-row chest. While a shop is open, nothing in your inventory can be moved.
- **Java players only.** Eating is noticed through an event that Pumpkin only fires for Java Edition players.
- **Milk ends the Night Vision, not nightkin.** You stay nightkin, you just lose the timer icon.
- **Only melee breaks the truce.** Shooting a monster with a bow doesn't count, because the arrow, not you, does the damage.
- **Nightkin doesn't last through a restart or a rejoin.** If you leave the server, you're no longer nightkin when you come back.
- **A monster's picks can change after a restart.** They follow its entity id, and the server hands out new ids when monsters are loaded again.

## Build

```sh
cargo build --release -p nightkin
```

Then copy `target/wasm32-wasip3/release/nightkin.wasm` into your server's `plugins/` folder.
