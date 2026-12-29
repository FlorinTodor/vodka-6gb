//! The end of a frame: which of the engine's contexts ends it, and whether it is time to say something in the log. (What the window shows then:
//! [`super::screen`].)
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use crate::title::get;

/// The graphics context, in the engine's thread-local data.
const CONTEXT: usize = 0x12a8;

pub(super) struct FrameEnd {
    frames: AtomicU64,
    /// Lines in the log every so many frames.
    every: u64,
    every_secs: u64,
    next_due_secs: AtomicU64,
    last_report: AtomicU64,
    /// One epoch for frame reports, allocator samples and hook failures.
    began: Instant,
}

impl FrameEnd {
    pub(super) fn new() -> FrameEnd {
        let every = std::env::var("LARP_PC_RENDER_EVERY").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(300);
        let secs = std::env::var("LARP_PC_RENDER_EVERY_SECS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(60);
        Self::with_cadence(every, secs)
    }

    fn with_cadence(every: u64, every_secs: u64) -> FrameEnd {
        FrameEnd {
            frames: AtomicU64::new(0),
            every: every.max(1),
            every_secs,
            next_due_secs: AtomicU64::new(every_secs),
            last_report: AtomicU64::new(0),
            began: Instant::now(),
        }
    }

    pub(super) fn elapsed_ms(&self) -> u64 {
        self.began.elapsed().as_millis() as u64
    }

    pub(super) fn cadence(&self) -> String {
        match self.every_secs {
            0 => format!("every {} frames, time disabled", self.every),
            secs => format!("every {} frames or {secs} s", self.every),
        }
    }

    /// The graphics context of the calling thread.
    pub(super) fn context(&self) -> usize {
        match crate::engine::thread_block() {
            0 => 0,
            // SAFETY: the engine's data of a thread that draws.
            block => unsafe { get::<usize>(block + CONTEXT) },
        }
    }

    /// Claim the report and return its actual span for the wait averages.
    fn report_at(&self, frame: u64, secs: u64) -> Option<u64> {
        let by_frame = frame.is_multiple_of(self.every);
        let due = self.next_due_secs.load(Relaxed);
        if !by_frame && (self.every_secs == 0 || secs < due) {
            return None;
        }
        if frame <= self.last_report.load(Relaxed) {
            return None;
        }
        if self.every_secs != 0 {
            let next = secs.saturating_add(self.every_secs);
            if by_frame {
                self.next_due_secs.fetch_max(next, Relaxed);
            } else if self.next_due_secs.compare_exchange(due, next, Relaxed, Relaxed).is_err() {
                // Another report already moved this deadline.
                return None;
            }
        }
        let last = self.last_report.fetch_max(frame, Relaxed);
        frame.checked_sub(last).filter(|&span| span != 0)
    }

    /// Called once at the end of each frame.
    pub(super) fn says(&self) -> bool {
        let frame = self.frames.fetch_add(1, Relaxed) + 1;
        let secs = if self.every_secs == 0 { 0 } else { self.began.elapsed().as_secs() };
        let Some(span) = self.report_at(frame, secs) else { return false };
        crate::system::waits::report(span);
        true
    }

    pub(super) fn line(&self) -> String {
        let frames = self.frames.load(Relaxed);
        format!("{frames} frames, {:.0} s", self.began.elapsed().as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{engine::rva, tokens::Left};
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use tracing::span::{Attributes, Id, Record};

    #[derive(Default)]
    struct Warnings(Mutex<Vec<BTreeMap<&'static str, String>>>);

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, meta: &tracing::Metadata<'_>) -> bool {
            *meta.level() == tracing::Level::WARN
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id { Id::from_u64(1) }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut fields = BTreeMap::new();
            event.record(&mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                fields.insert(field.name(), format!("{value:?}"));
            });
            self.0.lock().unwrap().push(fields);
        }
    }

    #[test]
    fn first_empty_queue_warns_before_another_frame_and_leaves_wait_averages_alone() {
        let end = FrameEnd::with_cadence(300, 60);
        let warnings = Arc::new(Warnings::default());
        let _guard = tracing::subscriber::set_default(warnings.clone());
        let mut objects = [[0u32; 12]; 2];
        objects[0][11] = 2;
        let mut image = [0u64; 24];
        let base = (image.as_mut_ptr() as usize).wrapping_sub(rva::OBJECTS_NUMBER);
        let left = Left::new(base);
        // SAFETY: both queue records and all objects belong to this fixture.
        unsafe {
            ((base + rva::OBJECTS_NUMBER) as *mut u32).write(2);
            let queue = |k: usize| (base + rva::OBJECTS[k]) as *mut [usize; 2];
            let pool = objects.as_ptr() as usize;
            queue(0).write([pool, 0]);
            queue(1).write([pool, 0]);
            left.look_at(300, 5000);
            assert_eq!(end.report_at(300, 5), Some(300));
            assert!(warnings.0.lock().unwrap().is_empty());
            queue(0).write([pool, 2]);
            left.look_at(301, 5020);
            // Stop here, before a report or another frame can flush anything.
            {
                let events = warnings.0.lock().unwrap();
                assert_eq!(events.len(), 1);
                assert_eq!(events[0]["kind"], "\"graphics\"");
                assert_eq!(events[0]["ms"], "5020");
                assert_eq!(events[0]["frame"], "301");
                assert_eq!(events[0]["free"], "0");
                assert_eq!(events[0]["total"], "2");
            }
            left.look_at(302, 5040);
            left.look_at(303, 5060);
            queue(0).write([pool, 0]);
            left.look_at(304, 5080);
            queue(0).write([pool, 2]);
            left.look_at(305, 5100);
            assert_eq!(warnings.0.lock().unwrap().len(), 1);
            queue(0).write([pool, 0]);
            queue(1).write([pool, 2]);
            left.look_at(306, 5120);
            left.look_at(307, 5140);
            let events = warnings.0.lock().unwrap();
            assert_eq!(events.len(), 2);
            assert_eq!(events[1]["kind"], "\"compute\"");
            assert_eq!(events[1]["frame"], "306");
            let line = left.line();
            assert!(line.contains("graphics 1 of 2 free, 0 at the least; compute 0 of 2 free, 0 at the least"), "{line}");
            assert!(line.contains("graphics zero_hits=4 first_zero_s=5.020 zero_episodes=2 longest_zero_run=3"), "{line}");
            assert!(line.contains("compute zero_hits=2 first_zero_s=5.120 zero_episodes=1 longest_zero_run=2"), "{line}");
            assert_eq!(end.report_at(307, 5), None);
            assert_eq!(end.report_at(600, 10), Some(300));
        }
    }

    #[test]
    fn slow_frames_report_at_sixty_seconds_and_keep_the_frame_boundary() {
        let end = FrameEnd::with_cadence(300, 60);
        assert_eq!(end.report_at(18, 59), None);
        assert_eq!(end.report_at(19, 60), Some(19));
        assert_eq!(end.report_at(20, 61), None);
        assert_eq!(end.report_at(299, 119), None);
        assert_eq!(end.report_at(300, 119), Some(281));
        assert_eq!(end.report_at(301, 120), None);
        assert_eq!(end.report_at(302, 179), Some(2));
    }

    #[test]
    fn time_can_be_disabled_without_disabling_frame_reports() {
        let end = FrameEnd::with_cadence(300, 0);
        assert_eq!(end.report_at(299, 600), None);
        assert_eq!(end.report_at(300, 601), Some(300));
        assert_eq!(end.report_at(301, 900), None);
    }

    #[test]
    fn coincident_and_repeated_checks_report_a_frame_once() {
        let end = FrameEnd::with_cadence(300, 60);
        assert_eq!(end.report_at(300, 60), Some(300));
        assert_eq!(end.report_at(300, 60), None);
        assert_eq!(end.report_at(300, 120), None);
        assert_eq!(end.report_at(301, 120), Some(1));
        assert_eq!(end.report_at(301, 120), None);
    }

    #[test]
    fn two_frames_can_only_claim_one_time_deadline() {
        let end = FrameEnd::with_cadence(300, 60);
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| end.report_at(1, 60));
            let b = end.report_at(2, 60);
            (a.join().unwrap(), b)
        });
        assert!(matches!((a, b), (Some(1), None) | (None, Some(2))));
        assert_eq!(end.report_at(3, 120), Some(3 - a.or(b).unwrap()));
    }
}
