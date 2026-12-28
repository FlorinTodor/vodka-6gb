// VODKA Continued, 2026-12-28. Use the shared notice panels from ClemEsBot1 (6ada08ad).
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Native version of the in-game batch rule
// from skuzadev on main (0585b408) and skuza-oss's hide setting (8c65543e).
//! Progress for the live pipeline queue. Pre-play has its own interactive window.
use larp_overlay::Notice;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct Progress {
    pub(super) hidden: bool,
    pub(super) next: Option<Instant>,
    // Finished work as of the last observed empty queue.
    baseline: u64,
    visible: Option<(u64, u64)>,
}

pub(super) fn hidden(desktop: bool, hide: &str, mode: &str) -> bool {
    desktop
        || matches!(
            hide.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
        || matches!(
            mode.trim().to_ascii_lowercase().as_str(),
            "off" | "0" | "startup"
        )
}

impl Progress {
    // Exclude work finished before the panels came online, as main does.
    pub(super) fn start(&mut self, hidden: bool, read: impl FnOnce() -> (u64, u64)) {
        self.hidden = hidden;
        if !hidden {
            self.baseline = read().0;
        }
    }

    // Read only the queue counters, on the panel worker. No redraw on a
    // static queue. Processed work includes failures, not just successful builds.
    pub(super) fn tick(&mut self, now: Instant, read: impl FnOnce() -> (u64, u64)) -> bool {
        if self.hidden || self.next.is_some_and(|at| now < at) {
            return false;
        }
        self.next = Some(now + TICK);
        let (finished, waiting) = read();
        if waiting == 0 {
            self.baseline = finished;
        }
        let done = finished.saturating_sub(self.baseline);
        let total = done.saturating_add(waiting);
        let batch = (waiting != 0 && total >= 10).then_some((done, total));
        std::mem::replace(&mut self.visible, batch) != batch
    }

    // Native counts work processed, including any failures, independently of F11.
    pub(super) fn notice(&self) -> Option<Notice> {
        Some(Notice::Progress {
            headline: "Preparing shaders".into(),
            detail: None,
            done: Some(self.visible?),
            warning: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_launches_do_not_poll_or_schedule_a_timer() {
        assert!(!hidden(false, "", ""));
        for (desktop, hide, mode) in [
            (true, "", ""),
            (false, "YES ", ""),
            (false, "1", ""),
            (false, "", "off"),
            (false, "", "startup"),
        ] {
            let mut p = Progress::default();
            p.start(hidden(desktop, hide, mode), || panic!("hidden start"));
            assert!(!p.tick(Instant::now(), || panic!("hidden")));
            assert!(p.next.is_none());
        }
    }

    #[test]
    fn only_poll_when_due_and_clear_each_drained_batch() {
        let mut p = Progress::default();
        let t = Instant::now();
        p.start(false, || (95, 1));
        assert!(!p.tick(t, || (95, 1)));
        assert!(!p.tick(t + TICK / 2, || panic!("early")));
        assert!(!p.tick(t + TICK, || (97, 7)));
        assert!(p.tick(t + TICK * 2, || (98, 7)));
        assert_eq!(p.visible, Some((3, 10)));
        assert!(!p.tick(t + TICK * 3, || (98, 7)));
        assert!(p.tick(t + TICK * 4, || (102, 7)));
        assert_eq!(p.visible, Some((7, 14)));
        assert!(p.tick(t + TICK * 5, || (109, 0)));
        assert!(!p.tick(t + TICK * 6, || (109, 1)));
        assert!(p.notice().is_none());
    }

    #[test]
    fn live_batches_use_the_normal_progress_card() {
        let mut p = Progress::default();
        let t = Instant::now();
        assert!(p.tick(t, || (0, 12)));
        assert!(matches!(p.notice(), Some(Notice::Progress { done: Some((0, 12)), .. })));
        assert!(p.tick(t + TICK, || (6, 6)));
        assert_eq!(p.notice(), Some(Notice::Progress {
            headline: "Preparing shaders".into(), detail: None, done: Some((6, 12)), warning: None,
        }));
    }
}
