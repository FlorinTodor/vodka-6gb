//! The engine's allocators for command lists, which nothing of ours records into but the engine still hands around ("Lists" in
//! docs/PC_RENDER.md).
//!
//! The engine has as many of them as pages of the frames' memory. One is noted on the page its context uses as it is taken, and comes back
//! when that page is used again; nobody looks whether one is left, and the one after the last is a null pointer that is called. So a page
//! must not get a second one. The engine sees to it at a segment's end: the context's allocator stays for the next segment as long as the
//! page stays. But only where a list is open at that moment, which one always was; with our lists in place of its own a segment often ends
//! without one, and each time the context would take another allocator on the same page.
use std::cell::Cell;
use std::fmt::Write;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use super::engine::{block, rva};
use crate::title::get;

/// Counts how often a page was taken into use.
const PAGE_TURNS: usize = 0x24;

/// What a context's block says: the open list, the allocator, the page with the allocator's note, and the page in use.
///
/// # Safety
/// `b` is the block of a context of the engine's, on the thread that has it.
unsafe fn says(b: usize) -> [usize; 4] {
    // SAFETY: the caller's.
    [block::LIST, block::OBJECT, block::NOTED, block::PAGE].map(|at| unsafe { get(b + at) })
}

/// The allocator of a context whose segment ended without an open list. One for each context.
#[derive(Default)]
pub(super) struct Kept(Cell<Option<(usize, usize, u32)>>);

/// How often an allocator stayed that the engine would have let go of.
static STAYED: AtomicU64 = AtomicU64::new(0);

impl Kept {
    /// The segment is about to end.
    ///
    /// # Safety
    /// As [`says`].
    pub(super) unsafe fn ends(&self, b: usize) {
        // SAFETY: the caller's; a page's record is there for good.
        self.0.set(match unsafe { says(b) } {
            // (Nothing was recorded since the last end either: what stayed then still does.)
            [0, 0, ..] => return,
            [0, object, noted, page] if page != 0 && noted == page => Some((object, page, unsafe { get(page + PAGE_TURNS) })),
            _ => None,
        });
    }

    /// The engine is about to take a list.
    ///
    /// # Safety
    /// As [`says`].
    pub(super) unsafe fn takes(&self, b: usize) {
        let Some((object, page, turns)) = self.0.take() else { return };
        // SAFETY: as above. (A page with other turns came back in between, and the object with it.)
        unsafe {
            if let [_, 0, noted, now] = says(b)
                && (noted, now) == (page, page)
                && get::<u32>(page + PAGE_TURNS) == turns
            {
                ((b + block::OBJECT) as *mut usize).write(object);
                STAYED.fetch_add(1, Relaxed);
            }
        }
    }
}

const QUEUES: [&str; 2] = ["graphics", "compute"];

struct Samples {
    least: AtomicU32,
    zero_hits: AtomicU64,
    first_zero_ms: AtomicU64,
    zero_episodes: AtomicU64,
    zero_run: AtomicU64,
    longest_zero_run: AtomicU64,
}

impl Samples {
    const fn new() -> Self {
        Self {
            least: AtomicU32::new(u32::MAX),
            zero_hits: AtomicU64::new(0),
            first_zero_ms: AtomicU64::new(u64::MAX),
            zero_episodes: AtomicU64::new(0),
            zero_run: AtomicU64::new(0),
            longest_zero_run: AtomicU64::new(0),
        }
    }

    fn note(&self, kind: &'static str, frame: u64, ms: u64, free: u32, total: u32) {
        self.least.fetch_min(free, Relaxed);
        if free != 0 {
            self.zero_run.store(0, Relaxed);
            return;
        }
        // There may never be another frame to trigger the periodic report.
        if self.first_zero_ms.compare_exchange(u64::MAX, ms, Relaxed, Relaxed).is_ok() {
            tracing::warn!(kind, ms, frame, free, total, "PC renderer: first empty allocator queue");
        }
        let run = self.zero_run.fetch_add(1, Relaxed) + 1;
        if run == 1 {
            self.zero_episodes.fetch_add(1, Relaxed);
        }
        self.longest_zero_run.fetch_max(run, Relaxed);
        self.zero_hits.fetch_add(1, Release);
    }
}

/// How many objects the engine has left, by kind of queue.
pub(super) struct Left {
    base: usize,
    samples: [Samples; 2],
}

impl Left {
    pub(super) fn new(base: usize) -> Left {
        Left { base, samples: [const { Samples::new() }; 2] }
    }

    /// Goes through the free ones, which the engine chains by number. (Others take and give meanwhile: the count is about right.)
    ///
    /// # Safety
    /// The engine's image, past the setting up of its lists.
    unsafe fn free(&self, kind: usize) -> Option<(u32, u32)> {
        // SAFETY: the caller's: the engine's variables, its objects one after the other, never given back; numbers past the end are the end.
        unsafe {
            let all = get::<u32>(self.base + rva::OBJECTS_NUMBER);
            let (first, mut at) = (get::<usize>(self.base + rva::OBJECTS[kind]), get::<u32>(self.base + rva::OBJECTS[kind] + 8));
            if first == 0 {
                return None;
            }
            let mut n = 0;
            while at < all && n < all {
                at = get(first + 0x30 * at as usize + 0x2c);
                n += 1;
            }
            Some((n, all))
        }
    }

    /// # Safety
    /// As [`Self::free`].
    pub(super) unsafe fn look_at(&self, frame: u64, ms: u64) {
        for (kind, samples) in self.samples.iter().enumerate() {
            // SAFETY: the caller's.
            if let Some((free, total)) = unsafe { self.free(kind) } {
                samples.note(QUEUES[kind], frame, ms, free, total);
            }
        }
    }

    /// # Safety
    /// As [`Self::free`].
    pub(super) unsafe fn line(&self) -> String {
        // SAFETY: the caller's.
        let of = [0, 1].map(|k| match unsafe { self.free(k) } {
            Some((n, all)) => format!("{n} of {all} free, {} at the least", self.samples[k].least.load(Relaxed)),
            None => "none".into(),
        });
        let mut line = format!(
            "the engine's allocators: graphics {}; compute {}; {} stayed over a segment's end; free is live, minima and zero counts are sampled",
            of[0], of[1], STAYED.load(Relaxed)
        );
        for (name, samples) in QUEUES.iter().zip(&self.samples) {
            let hits = samples.zero_hits.load(Acquire);
            if hits != 0 {
                let first = samples.first_zero_ms.load(Relaxed) as f64 / 1000.0;
                let episodes = samples.zero_episodes.load(Relaxed);
                let longest = samples.longest_zero_run.load(Relaxed);
                let _ = write!(line, "; {name} zero_hits={hits} first_zero_s={first:.3} zero_episodes={episodes} longest_zero_run={longest}");
            }
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gets_no_second_object() {
        let mut memory = vec![0u64; 0x40];
        let (b, pages) = (memory.as_mut_ptr() as usize, [memory.as_mut_ptr() as usize + 0x100, memory.as_mut_ptr() as usize + 0x140]);
        // SAFETY: words of the test's memory.
        let put = |at: usize, what: usize| unsafe { ((b + at) as *mut usize).write(what) };
        let object = || unsafe { get::<usize>(b + block::OBJECT) };
        let kept = Kept::default();
        // A segment's end as the engine has it: an open list decides whether the object stays.
        let ends = || {
            // SAFETY: the test's block.
            unsafe { kept.ends(b) };
            if unsafe { get::<usize>(b + block::LIST) == 0 || get::<usize>(b + block::NOTED) != get::<usize>(b + block::PAGE) } {
                put(block::OBJECT, 0);
            }
            put(block::LIST, 0);
        };
        // Taking a list as the engine has it: without an object there is a new one, noted on the page in use.
        let new = Cell::new(0x1000);
        let takes = || {
            // SAFETY: as above.
            unsafe { kept.takes(b) };
            if object() == 0 {
                new.set(new.get() + 0x30);
                put(block::OBJECT, new.get());
                // SAFETY: as above.
                put(block::NOTED, unsafe { get(b + block::PAGE) });
            }
            put(block::LIST, 1);
            object()
        };
        put(block::PAGE, pages[0]);
        let first = takes();
        ends();
        assert_eq!(object(), first, "a list was open: it stays by itself");
        ends();
        assert_eq!((object(), takes()), (0, first), "an end without a list, on the same page");
        put(block::LIST, 0);
        (0..3).for_each(|_| ends());
        assert_eq!((object(), takes()), (0, first), "three of them");
        // Another page, before the end or after it: another object.
        put(block::LIST, 0);
        put(block::PAGE, pages[1]);
        ends();
        let third = takes();
        assert_ne!(third, first);
        put(block::LIST, 0);
        ends();
        put(block::PAGE, pages[0]);
        let fourth = takes();
        assert_ne!(fourth, third);
        // The same page, but it came back in between.
        put(block::LIST, 0);
        ends();
        // SAFETY: the test's page.
        unsafe { ((pages[0] + PAGE_TURNS) as *mut u32).write(7) };
        assert_ne!(takes(), fourth);
    }

    #[test]
    fn zero_samples_keep_the_first_time_per_queue_after_recovery() {
        let mut objects = [[0u32; 12]; 1];
        objects[0][11] = 1;
        let mut image = [0u64; 24];
        let base = (image.as_mut_ptr() as usize).wrapping_sub(rva::OBJECTS_NUMBER);
        let left = Left::new(base);
        // SAFETY: both queue records and their one object are in the test's memory.
        unsafe {
            ((base + rva::OBJECTS_NUMBER) as *mut u32).write(1);
            let queue = |k: usize| (base + rva::OBJECTS[k]) as *mut [usize; 2];
            queue(0).write([objects.as_ptr() as usize, 1]);
            left.look_at(1, 0);
            assert_eq!(left.samples[1].first_zero_ms.load(Relaxed), u64::MAX);
            let line = left.line();
            assert!(line.contains("graphics zero_hits=1 first_zero_s=0.000"), "{line}");
            assert!(!line.contains("compute zero_hits"), "{line}");
            queue(0).write([objects.as_ptr() as usize, 0]);
            queue(1).write([objects.as_ptr() as usize, 1]);
            left.look_at(2, 1250);
            queue(0).write([objects.as_ptr() as usize, 1]);
            left.look_at(3, 2500);
            queue(1).write([objects.as_ptr() as usize, 0]);
            left.look_at(4, 4000);
            let line = left.line();
            assert!(line.contains("graphics zero_hits=3 first_zero_s=0.000 zero_episodes=2 longest_zero_run=2"), "{line}");
            assert!(line.contains("compute zero_hits=2 first_zero_s=1.250 zero_episodes=1 longest_zero_run=2"), "{line}");
        }
    }

    #[test]
    fn the_free_ones_are_counted() {
        let mut objects = [[0u32; 12]; 5];
        // 3 is free first, then 1 and 4; 5 is the end.
        for (at, next) in [(3, 1), (1, 4), (4, 5)] {
            objects[at][11] = next;
        }
        let mut image = vec![0u64; 24];
        let base = image.as_mut_ptr() as usize;
        let of = |rva: usize| base + rva - rva::OBJECTS_NUMBER;
        // SAFETY: words of the test's memory.
        unsafe {
            (of(rva::OBJECTS_NUMBER) as *mut u32).write(5);
            // (The number of changes stands above the first one's.)
            (of(rva::OBJECTS[0]) as *mut [usize; 2]).write([objects.as_ptr() as usize, 9 << 32 | 3]);
        }
        let left = Left::new(base.wrapping_sub(rva::OBJECTS_NUMBER));
        // SAFETY: the variables are there, by this base.
        unsafe {
            left.look_at(1, 0);
            (of(rva::OBJECTS[0]) as *mut [usize; 2]).write([objects.as_ptr() as usize, 1]);
            assert_eq!(left.free(0), Some((2, 5)));
            left.look_at(2, 10);
            (of(rva::OBJECTS[0]) as *mut [usize; 2]).write([objects.as_ptr() as usize, 3]);
            left.look_at(3, 20);
            let line = left.line();
            assert!(line.contains("graphics 3 of 5 free, 2 at the least; compute none"), "{line}");
            assert!(!line.contains("zero_hits"), "{line}");
        }
    }
}
