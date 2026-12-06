"""Builds the megacities datapack: village house pools with more homes and no empty lots.

Reads the vanilla pools from your server's copy of the game data, so this repository doesn't
carry Mojang's files and the pools always match the game version your server runs.

    python3 make_datapack.py <vanilla datapack folder> <world folder>/datapacks/megacities

The vanilla datapack folder is the one holding `data/minecraft`, for example
`Pumpkin/assets/datapack` in a Pumpkin checkout.
"""

import json
import re
import sys
from pathlib import Path

BIOMES = ["plains", "desert", "savanna", "snowy", "taiga"]
# Homes are the only village buildings with beds, and each one brings a villager per bed.
HOME = re.compile(r"_(small|medium|big)_house_\d+$")
HOME_WEIGHT_MULTIPLIER = 3
# Any pack_format loads; Pumpkin doesn't check it.
PACK_FORMAT = 61


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    vanilla, out = Path(sys.argv[1]), Path(sys.argv[2])

    for biome in BIOMES:
        relative = Path("data/minecraft/worldgen/template_pool/village") / biome / "houses.json"
        pool = json.loads((vanilla / relative).read_text())

        elements = []
        homes = 0
        for entry in pool["elements"]:
            element = entry["element"]
            # Empty lots leave gaps along the streets. Without them every lot gets a building.
            if element["element_type"] == "minecraft:empty_pool_element":
                continue
            if HOME.search(element.get("location", "")):
                entry = {**entry, "weight": entry["weight"] * HOME_WEIGHT_MULTIPLIER}
                homes += 1
            elements.append(entry)

        target = out / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(json.dumps({**pool, "elements": elements}, indent=2) + "\n")
        print(f"{biome}: {homes} kinds of home, {len(elements)} buildings in the pool")

    meta = {
        "pack": {
            "description": "megacities: more homes and no empty lots in villages",
            "pack_format": PACK_FORMAT,
        }
    }
    (out / "pack.mcmeta").write_text(json.dumps(meta, indent=2) + "\n")
    print(f"Wrote {out}")


main()
