//! The maps and sets the layout uses internally.
//!
//! Keys are element ids and grid coordinates hashed many times per layout, where
//! SipHash costs a large share of the run. The ids come from the document, so the
//! hash starts from a seed chosen per process: without one, a file can hold ids
//! that all share a hash. `IndexMap` iterates in insertion order whatever the hasher, so swapping it
//! cannot change any output.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::OnceLock;

/// The multiply-rotate hash rustc uses for its own tables.
#[derive(Clone, Copy)]
pub struct FxHasher {
    hash: u64,
    /// [`SEED`] mixed with the process's seed.
    key: u64,
}

/// Builds hashers that share the process's seed.
#[derive(Clone, Copy)]
pub struct FxBuildHasher {
    seed: u64,
}

impl Default for FxBuildHasher {
    #[inline]
    fn default() -> Self {
        static PROCESS_SEED: OnceLock<u64> = OnceLock::new();
        FxBuildHasher {
            seed: *PROCESS_SEED.get_or_init(|| RandomState::new().hash_one(SEED)),
        }
    }
}

impl BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;

    #[inline]
    fn build_hasher(&self) -> FxHasher {
        FxHasher {
            hash: self.seed,
            key: self.seed.rotate_left(32) ^ SEED,
        }
    }
}

const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl FxHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(SEED);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        // Ids are mostly 8 to 16 bytes: two overlapping words cover one whole, so
        // a string costs one wide multiply instead of a round per word.
        let len = bytes.len();
        let mut acc = self.hash ^ len as u64;
        let mut rest = bytes;
        while rest.len() > 16 {
            let (a, b) = (word(&rest[..8]), word(&rest[8..16]));
            acc = fold(acc ^ a, b ^ self.key);
            rest = &rest[16..];
        }
        let (a, b) = match rest.len() {
            8..=16 => (word(&rest[..8]), word(&rest[rest.len() - 8..])),
            4..=7 => (
                u64::from(half(&rest[..4])),
                u64::from(half(&rest[rest.len() - 4..])),
            ),
            1..=3 => (
                u64::from(rest[0]) | u64::from(rest[rest.len() / 2]) << 8,
                u64::from(rest[rest.len() - 1]),
            ),
            _ => (0, 0),
        };
        self.hash = fold(acc ^ a, b ^ self.key);
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }

    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.add(i as u64);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

fn word(bytes: &[u8]) -> u64 {
    let mut w = [0u8; 8];
    w.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(w)
}

fn half(bytes: &[u8]) -> u32 {
    let mut w = [0u8; 4];
    w.copy_from_slice(&bytes[..4]);
    u32::from_le_bytes(w)
}

/// The high and low halves of the full product, xored: every input bit reaches
/// every output bit.
fn fold(a: u64, b: u64) -> u64 {
    let full = u128::from(a) * u128::from(b);
    (full as u64) ^ ((full >> 64) as u64)
}

pub type IndexMap<K, V> = indexmap::IndexMap<K, V, FxBuildHasher>;
pub type IndexSet<T> = indexmap::IndexSet<T, FxBuildHasher>;

#[cfg(test)]
mod tests {
    use super::*;

    /// Eight bytes that cancel the length mixed in first made the rest of the id irrelevant.
    #[test]
    fn ids_do_not_share_a_hash() {
        let hasher = FxBuildHasher::default();
        let hashes: std::collections::HashSet<u64> = (0..1000)
            .map(|i| hasher.hash_one(format!("\u{10}\0\0\0\0\0\0\0{i:08}")))
            .collect();
        assert!(hashes.len() > 990, "{} hashes for 1000 ids", hashes.len());
    }
}
