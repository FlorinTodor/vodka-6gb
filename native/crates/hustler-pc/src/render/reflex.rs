// VODKA Continued, 2026-12-28. Match Normal's Reflex and Anti-Lag 2 controls and live feedback in Native F10.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Reflex: the driver holds the engine's update at the beginning of a frame until the card can take what it makes, so that the player's input is
//! read as late as it can be. It has to hear where each frame's simulation, submission and present begin and end, under one number; frame
//! generation needs the same. (The way of larp-dilih 1.2.2: GPL-3.0.)
//!
//! The number is given at the engine's tick ([`tick`]), waits for the render thread when the frame heaps turn ([`built`]), joins a row when that
//! thread begins the frame ([`posted`]), and the thread that feeds the queues takes the oldest ([`submits`]) for its present ([`present`]).
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use windows::Win32::System::Threading::GetCurrentThread;
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

use super::streamline;

/// Streamline's numbers for what a marker says.
const SIMULATION: [u32; 2] = [0, 1];
const SUBMISSION: [u32; 2] = [2, 3];
const PRESENT: [u32; 2] = [4, 5];
/// More frames than these are never on their way: what is older did not come to its present.
const POSTED: usize = 4;

static LAST: AtomicU64 = AtomicU64::new(0);
static TICK: AtomicU64 = AtomicU64::new(0);
static FLIPPED: AtomicU64 = AtomicU64::new(0);
static BUILT: AtomicU64 = AtomicU64::new(0);

/// Frames, and whether a tick gave their number.
#[derive(Default)]
struct Row {
    posted: VecDeque<(u64, bool)>,
    current: Option<(u64, bool)>,
}
static ROW: Mutex<Option<Row>> = Mutex::new(None);

/// Sleeps, microseconds slept; presents under a tick's number and under one of their own; refused.
static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn row() -> MutexGuard<'static, Option<Row>> {
    let mut row = ROW.lock().unwrap_or_else(PoisonError::into_inner);
    row.get_or_insert_with(Row::default);
    row
}

fn number() -> u64 {
    LAST.fetch_add(1, Relaxed) + 1
}

/// How long the two threads that make a frame take for it, and how much of that they work: the game's tick on its update thread, and the render thread
/// from one frame's beginning to the next. (Microseconds, the processor's own count of clocks, and how many. Whoever is at work all the time is what
/// the frame waits for.)
struct Took {
    of: [AtomicU64; 3],
}
static TICKED: Took = Took { of: [const { AtomicU64::new(0) }; 3] };
static BETWEEN: Took = Took { of: [const { AtomicU64::new(0) }; 3] };
static DRAWN: Took = Took { of: [const { AtomicU64::new(0) }; 3] };

/// A moment on this thread: the time, and what the thread has worked so far.
#[derive(Clone, Copy)]
struct Moment(Instant, u64);

impl Moment {
    fn now() -> Moment {
        let mut clocks = 0;
        // SAFETY: this thread's own handle and a number of ours.
        let _ = unsafe { QueryThreadCycleTime(GetCurrentThread().0, &mut clocks) };
        Moment(Instant::now(), clocks)
    }
}

impl Took {
    fn add(&self, from: Moment, to: Moment) {
        let time = to.0.saturating_duration_since(from.0).as_micros() as u64;
        // (A loading screen is no frame.)
        if time < 250_000 {
            for (sum, more) in self.of.iter().zip([time, to.1.saturating_sub(from.1), 1]) {
                sum.fetch_add(more, Relaxed);
            }
        }
    }

    /// Since the last time it was asked.
    fn said(&self, clocks_a_microsecond: f64) -> String {
        let [time, clocks, count] = self.of.each_ref().map(|n| n.swap(0, Relaxed) as f64);
        format!("{:.1} ms ({:.0} % of it at work)", time / count.max(1.0) / 1000.0, 100.0 * clocks / clocks_a_microsecond / time.max(1.0))
    }
}

/// What the processor counts in a microsecond, from the count itself.
fn clocks() -> f64 {
    static OF: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *OF.get_or_init(|| {
        let from = Moment::now();
        while from.0.elapsed().as_micros() < 2000 {
            std::hint::spin_loop();
        }
        let to = Moment::now();
        ((to.1 - from.1) as f64 / to.0.duration_since(from.0).as_micros().max(1) as f64).max(1.0)
    })
}

thread_local! {
    static LATELY: std::cell::Cell<Option<Moment>> = const { std::cell::Cell::new(None) };
}

/// Last attempt. Publish mode and result together so F10 never pairs a
/// rejection with another mode. Only a new mode makes another driver call.
static GIVEN: AtomicU64 = AtomicU64::new(u64::MAX);

fn attempt(mode: u32, code: i32) -> u64 {
    u64::from(mode) | (u64::from(code as u32) << 32)
}

pub(crate) fn status() -> String {
    let (chosen, mode) = streamline::reflex_modes();
    status_for(chosen, mode, super::xefg::presents(), streamline::reflex_ready(), GIVEN.load(Relaxed)).into()
}

fn status_for(chosen: u32, mode: u32, paused: bool, ready: bool, given: u64) -> &'static str {
    if paused {
        return if chosen == 0 { "" } else { "Paused while XeSS owns presentation." };
    }
    if !ready {
        return if chosen == 0 { "" } else { "Not available: NVIDIA Reflex needs Streamline." };
    }
    if given as u32 != mode {
        return "Given to the driver at the title's next frame.";
    }
    if given >> 32 != 0 {
        return "The driver refused the mode.";
    }
    if chosen != mode { "DLSS frame generation requires Reflex On." } else { "" }
}

/// Whether Streamline is there; it hears the mode first.
fn on() -> bool {
    if super::xefg::presents() || !streamline::reflex_ready() {
        return false;
    }
    static TELLS: Mutex<()> = Mutex::new(());
    if GIVEN.load(Relaxed) as u32 != streamline::low_latency() {
        let _one = TELLS.lock().unwrap_or_else(PoisonError::into_inner);
        let mode = streamline::low_latency();
        if GIVEN.load(Relaxed) as u32 != mode {
            let said = streamline::reflex_mode(mode);
            GIVEN.store(attempt(mode, said), Relaxed);
            tracing::info!("Reflex: {} (Streamline says {said})", ["off, only its markers are given", "on", "on with boost"][mode.min(2) as usize]);
        }
    }
    true
}

fn mark(kind: u32, frame: u64) {
    COUNTS[4].fetch_add((streamline::reflex_marker(kind, frame) != 0).into(), Relaxed);
}

/// The engine's functions as they were.
pub(crate) static TICKS: AtomicUsize = AtomicUsize::new(0);
pub(crate) static POSTS: AtomicUsize = AtomicUsize::new(0);

/// In place of the engine's tick, on its update thread.
pub(crate) extern "system" fn tick(state: usize) -> usize {
    // SAFETY: the function whose place this took.
    let function: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(TICKS.load(Acquire)) };
    let engine = |state| {
        super::antilag::tick_start();
        let from = Moment::now();
        if let Some(last) = LATELY.get() {
            BETWEEN.add(last, from);
        }
        let result = function(state);
        let to = Moment::now();
        TICKED.add(from, to);
        LATELY.set(Some(to));
        result
    };
    if !on() {
        return engine(state);
    }
    let frame = number();
    let began = Instant::now();
    COUNTS[4].fetch_add((streamline::reflex_sleep(frame) != 0).into(), Relaxed);
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[1].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    TICK.store(frame, Relaxed);
    mark(SIMULATION[0], frame);
    let result = engine(state);
    TICK.store(0, Relaxed);
    mark(SIMULATION[1], frame);
    result
}

/// The frame heaps turn: the tick has a frame for the render thread.
pub(super) fn built() {
    let frame = TICK.load(Relaxed);
    if frame != 0 && FLIPPED.swap(frame, Relaxed) != frame {
        BUILT.store(frame, Relaxed);
    }
}

/// In place of the engine's function with which its render thread begins a frame. (One that has its token already is shown again.)
pub(crate) extern "system" fn posted(token: u64) -> u64 {
    // SAFETY: the function whose place this took.
    let engine: extern "system" fn(u64) -> u64 = unsafe { std::mem::transmute(POSTS.load(Acquire)) };
    super::dlss::frame_begins();
    let now = Moment::now();
    if let Some(last) = LATELY.replace(Some(now)) {
        DRAWN.add(last, now);
    }
    let built = BUILT.swap(0, Relaxed);
    if token == 0 && !super::xefg::presents() && streamline::reflex_ready() {
        let frame = if built != 0 { (built, true) } else { (number(), false) };
        if let Some(row) = row().as_mut() {
            row.posted.push_back(frame);
            while row.posted.len() > POSTED {
                row.posted.pop_front();
            }
        }
    }
    engine(token)
}

/// The thread that feeds the queues begins a frame.
pub(super) fn submits() {
    if !on() {
        return;
    }
    let frame = {
        let mut row = row();
        let Some(row) = row.as_mut() else { return };
        let frame = row.posted.pop_front().unwrap_or_else(|| (number(), false));
        row.current = Some(frame);
        frame.0
    };
    mark(SUBMISSION[0], frame);
}

/// It is about to present one: its number (0: nobody wants to know).
pub(super) fn present() -> u64 {
    if !on() {
        return 0;
    }
    let (frame, ticked) = row().as_mut().and_then(|row| row.current.take()).unwrap_or_else(|| (number(), false));
    COUNTS[if ticked { 2 } else { 3 }].fetch_add(1, Relaxed);
    mark(SUBMISSION[1], frame);
    mark(PRESENT[0], frame);
    frame
}

pub(super) fn presented(frame: u64) {
    if frame != 0 {
        mark(PRESENT[1], frame);
    }
}

/// What the log says of it now and then.
pub(super) fn line() -> Option<String> {
    streamline::reflex_ready().then(|| {
        let [sleeps, slept, ticked, own, refused] = COUNTS.each_ref().map(|c| c.load(Relaxed));
        let clocks = clocks();
        let frame = format!(
            "a frame: the game's tick takes {}, between two {}; the render thread from one to the next {}",
            TICKED.said(clocks),
            BETWEEN.said(clocks),
            DRAWN.said(clocks)
        );
        format!(
            "{frame}; Reflex: {sleeps} sleeps of {:.2} ms on average; {ticked} presents under their tick's number, {own} under one of their own; {refused} calls refused",
            slept as f64 / 1000.0 / sleeps.max(1) as f64
        )
    })
}

#[cfg(test)]
mod feedback_tests {
    use super::*;

    #[test]
    fn feedback_tracks_the_last_attempt_including_refused_off_and_forced_on() {
        for mode in 0..=2 {
            let message = |last| status_for(mode, mode, false, true, last);
            assert!(message(u64::MAX).contains("next frame"));
            assert_eq!(message(attempt(mode, 0)), "");
            for code in [-1, 1, i32::MAX] {
                let last = attempt(mode, code);
                assert_eq!(last as u32, mode);
                assert!(message(last).contains("refused"));
                assert!(status_for(2, 2, false, true, attempt(1, code)).contains("next frame"));
            }
            assert_eq!(status_for(mode, mode, false, false, u64::MAX).contains("Streamline"), mode != 0);
            assert_eq!(status_for(mode, mode, true, false, u64::MAX).contains("XeSS"), mode != 0);
        }
        assert!(status_for(0, 1, false, true, attempt(1, 0)).contains("requires Reflex"));
        assert!(status_for(0, 1, false, true, attempt(1, 2)).contains("refused"));
    }
}
