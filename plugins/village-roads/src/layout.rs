//! Where villages can be and which pairs of them get a road.
//!
//! Everything here is plain maths on the world seed, with no server calls, so the whole road
//! network is fixed before any of the land it crosses exists.

/// A block position on the map, (x, z). Roads ignore height until they're drawn.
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
    regions_in_box(
        (center.0 - radius, center.1 - radius),
        (center.0 + radius, center.1 + radius),
    )
}

/// The regions whose village could stop `a` and `b` from getting a road. Such a village is
/// closer to both ends than they are to each other, so it lies within that distance of both.
pub fn regions_that_could_block(a: Point, b: Point) -> Vec<Region> {
    let length = (distance_squared(a, b) as f64).sqrt().ceil() as i32;
    regions_in_box(
        (a.0.max(b.0) - length, a.1.max(b.1) - length),
        (a.0.min(b.0) + length, a.1.min(b.1) + length),
    )
}

fn regions_in_box(min: Point, max: Point) -> Vec<Region> {
    let (min_rx, min_rz) = (
        min.0.div_euclid(REGION_BLOCKS),
        min.1.div_euclid(REGION_BLOCKS),
    );
    let (max_rx, max_rz) = (
        max.0.div_euclid(REGION_BLOCKS),
        max.1.div_euclid(REGION_BLOCKS),
    );
    (min_rx..=max_rx)
        .flat_map(|rx| (min_rz..=max_rz).map(move |rz| (rx, rz)))
        .collect()
}

/// Roads follow the "relative neighbourhood" rule: two villages are joined unless a third
/// village is closer to both of them than they are to each other. Every village links to its
/// natural neighbours, without long roads running alongside shorter ones.
pub fn blocks_road(a: Point, b: Point, other: Point) -> bool {
    let road = distance_squared(a, b);
    distance_squared(a, other) < road && distance_squared(b, other) < road
}

pub fn distance_squared(a: Point, b: Point) -> i64 {
    let dx = i64::from(a.0) - i64::from(b.0);
    let dz = i64::from(a.1) - i64::from(b.1);
    dx * dx + dz * dz
}

/// How far `p` is from the straight road between `a` and `b`.
pub fn distance_to_road(p: (f64, f64), a: Point, b: Point) -> f64 {
    let (cx, cz) = closest_point_on_road(p, a, b);
    ((p.0 - cx).powi(2) + (p.1 - cz).powi(2)).sqrt()
}

/// The point on the straight road between `a` and `b` that is closest to `p`.
pub fn closest_point_on_road(p: (f64, f64), a: Point, b: Point) -> (f64, f64) {
    let (ax, az) = (f64::from(a.0), f64::from(a.1));
    let (dx, dz) = (f64::from(b.0) - ax, f64::from(b.1) - az);
    let length_squared = dx * dx + dz * dz;
    // How far along the road the closest point is, from 0 at `a` to 1 at `b`.
    let t = if length_squared == 0.0 {
        0.0
    } else {
        (((p.0 - ax) * dx + (p.1 - az) * dz) / length_squared).clamp(0.0, 1.0)
    };
    (ax + t * dx, az + t * dz)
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
}
