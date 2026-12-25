//! Room for more texture sets on Series 1.0.2.1.
//!
//! The title keeps the textures that each object in view asks for as sorted sets of names, in 48-byte nodes of one
//! pool (title+0x3e42c80 makes them, by the count the title's own configuration gives, 104,000). When no node is
//! free, it stops itself: a breakpoint at title+0x3e42d40, reported from an RTX 5080 with the texture and object
//! distances at 4 to 8 times the title's. In the same flight those took 56,000 nodes where the title's own took
//! 27,000.
//!
//! Only the count of this pool changes, at the call that asks for it at startup. A node's number has 18 bits
//! wherever it is kept, 0 for none, and nothing else is sized by this count. Twice the title's is 5 MB more.

use std::sync::atomic::{AtomicUsize, Ordering};

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const CALL: usize = 0x1d4_b890;
const ORIGINAL: [u8; 5] = [0xe8, 0xab, 0x36, 0x38, 0x03];
const POOL_SIZE: usize = 0x50c_ef40;
/// The most nodes that 18 bits can number, with 0 for none.
const MOST: u32 = 0x3_FFFF;
static LOOKUP: AtomicUsize = AtomicUsize::new(0);

fn nodes(own: u32) -> u32 {
    own.saturating_mul(2).min(MOST).max(own)
}

extern "system" fn count(table: usize, buckets: u32, pool: u32, default: u32) -> u32 {
    // SAFETY: install publishes the original target with this ABI before redirecting the call.
    let lookup: extern "system" fn(usize, u32, u32, u32) -> u32 =
        unsafe { std::mem::transmute(LOOKUP.load(Ordering::Acquire)) };
    let own = lookup(table, buckets, pool, default);
    let nodes = nodes(own);
    tracing::info!(own, nodes, "texture sets: pool size");
    nodes
}

/// # Safety
/// The image for `hash` must be mapped at `base` and title execution must not have started.
pub(super) unsafe fn install(hash: &str, base: usize) {
    if hash != BUILD {
        return;
    }
    LOOKUP.store(base + POOL_SIZE, Ordering::Release);
    // SAFETY: the mapped build and original call bytes identify the lookup.
    // The hook takes its four arguments and returns the same count type.
    if let Err(error) = unsafe { larp_loader::call_site(base + CALL, &ORIGINAL, count as *const () as usize) } {
        tracing::warn!(%error, "texture sets: the pool keeps the title's size");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_call_targets_the_pool_size_lookup() {
        assert_eq!(ORIGINAL[0], 0xe8);
        let displacement = i32::from_le_bytes(ORIGINAL[1..].try_into().unwrap());
        assert_eq!((CALL + 5).wrapping_add_signed(displacement as isize), POOL_SIZE);
    }

    #[test]
    fn doubles_the_lookups_count_within_its_18_bits() {
        extern "system" fn lookup(table: usize, buckets: u32, pool: u32, default: u32) -> u32 {
            u32::from((table, buckets, pool, default) == (0x1_2345_6789, 16, 73, 1)) * 104_000
        }
        LOOKUP.store(lookup as *const () as usize, Ordering::Release);
        assert_eq!(count(0x1_2345_6789, 16, 73, 1), 208_000);
        for (own, expected) in [(0, 0), (1, 2), (200_000, MOST), (300_000, 300_000)] {
            assert_eq!(nodes(own), expected);
        }
    }
}
