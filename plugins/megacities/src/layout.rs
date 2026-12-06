//! Where villages can be.
//!
//! Plain maths on the world seed, with no server calls, so the plugin knows where every village
//! starts without the land existing yet. Copied from village-roads, so each plugin stays
//! self-contained.

/// A block position on the map, (x, z).
pub type Point = (i32, i32);

/// One square of the grid vanilla uses to space out villages, 34x34 chunks.
pub type Region = (i32, i32);

/// Vanilla's `minecraft:villages` structure set: the world is cut into squares of 34x34 chunks,
/// and each square gets one village attempt somewhere in its first 26x26 chunks. The salt keeps
/// villages from landing on the same spots as other structures.
const VILLAGE_SPACING: i32 = 34;
const VILLAGE_SEPARATION: i32 = 8;
const VILLAGE_SALT: i64 = 10_387_312;

const REGION_BLOCKS: i32 = VILLAGE_SPACING * 16;

/// The chunk where a region's village starts, if the biome there allows one.
pub fn village_chunk(world_seed: i64, region: Region) -> (i32, i32) {
    start_chunk(
        world_seed,
        region,
        VILLAGE_SPACING,
        VILLAGE_SEPARATION,
        VILLAGE_SALT,
    )
}

/// Vanilla's "random spread" placement, shared by villages and most other structures.
fn start_chunk(
    world_seed: i64,
    region: Region,
    spacing: i32,
    separation: i32,
    salt: i64,
) -> (i32, i32) {
    let region_seed = i64::from(region.0)
        .wrapping_mul(341_873_128_712)
        .wrapping_add(i64::from(region.1).wrapping_mul(132_897_987_541))
        .wrapping_add(world_seed)
        .wrapping_add(salt);
    let mut random = JavaRandom::new(region_seed);
    let offset_x = random.next_int(spacing - separation);
    let offset_z = random.next_int(spacing - separation);
    (region.0 * spacing + offset_x, region.1 * spacing + offset_z)
}

/// Every region that overlaps the square of the given radius around `center`.
pub fn regions_around(center: Point, radius: i32) -> Vec<Region> {
    let (min_rx, min_rz) = (
        (center.0 - radius).div_euclid(REGION_BLOCKS),
        (center.1 - radius).div_euclid(REGION_BLOCKS),
    );
    let (max_rx, max_rz) = (
        (center.0 + radius).div_euclid(REGION_BLOCKS),
        (center.1 + radius).div_euclid(REGION_BLOCKS),
    );
    (min_rx..=max_rx)
        .flat_map(|rx| (min_rz..=max_rz).map(move |rz| (rx, rz)))
        .collect()
}

pub fn distance_squared(a: Point, b: Point) -> i64 {
    let dx = i64::from(a.0) - i64::from(b.0);
    let dz = i64::from(a.1) - i64::from(b.1);
    dx * dx + dz * dz
}

/// `java.util.Random`, which vanilla uses to place structures. Matching it exactly is what puts
/// our villages where the game puts them.
struct JavaRandom {
    seed: i64,
}

impl JavaRandom {
    const MULTIPLIER: i64 = 0x5_DEEC_E66D;
    const ADDEND: i64 = 0xB;
    const MASK: i64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        Self {
            seed: (seed ^ Self::MULTIPLIER) & Self::MASK,
        }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self
            .seed
            .wrapping_mul(Self::MULTIPLIER)
            .wrapping_add(Self::ADDEND)
            & Self::MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// A number from 0 up to, but not including, `bound`.
    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            // Java rejects the top values that would make small results more likely.
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values come from Pumpkin's own placement tests, which match vanilla.
    #[test]
    fn random_matches_vanilla() {
        let region_seed = 341_873_128_712 + 132_897_987_541 + 123 + 14_357_620;
        assert_eq!(JavaRandom::new(region_seed).next_int(32 - 8), 8);
    }

    #[test]
    fn start_chunk_matches_vanilla() {
        assert_eq!(start_chunk(123, (0, 0), 32, 8, 14_357_620), (5, 4));
    }

    #[test]
    fn regions_around_covers_neighbours() {
        // A point just inside region (0, 0) reaches into (-1, -1) with any radius past the edge.
        assert_eq!(
            regions_around((5, 5), 10),
            vec![(-1, -1), (-1, 0), (0, -1), (0, 0)]
        );
    }
}
