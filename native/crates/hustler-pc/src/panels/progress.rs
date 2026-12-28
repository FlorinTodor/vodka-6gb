// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Native version of the in-game batch rule
// from skuzadev on main (0585b408) and skuza-oss's hide setting (8c65543e).
//! Progress for the live pipeline queue. Pre-play has its own interactive window.
use super::page::*;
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

    // Share the existing top notice. Leave its F11 action to the advisor.
    pub(super) fn notice(&self, mut page: Option<Page>) -> Option<Page> {
        if let Some((done, total)) = self.visible {
            let p = page.get_or_insert_with(|| Page::wide(35.0));
            let y = p.more(2.6);
            let width = p.size[0] - 1.6;
            p.words(
                [0.8, y],
                [width, 1.6],
                format!("Shader pipelines processed   {done} / {total}"),
                How::of(TEXT).em(0.9),
            );
            p.fill([0.8, y + 1.6], [width, 0.4], LINE);
            if done > 0 {
                p.fill(
                    [0.8, y + 1.6],
                    [width * (done as f32 / total as f32), 0.4],
                    ACCENT,
                );
            }
        }
        page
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
        assert!(p.notice(None).is_none());
    }

    #[test]
    fn progress_preserves_an_existing_warning_and_uses_its_width() {
        let mut p = Progress::default();
        let t = Instant::now();
        assert!(p.tick(t, || (0, 12)));
        assert_eq!(p.notice(None).unwrap().marks.len(), 2);
        assert!(p.tick(t + TICK, || (6, 6)));
        let mut warning = Page::wide(35.0);
        warning.more(2.0);
        warning.words([0.8, 0.0], [15.0, 1.6], "Warning", How::of(WARN));
        let page = p.notice(Some(warning)).unwrap();
        assert_eq!(
            page.text(),
            ["Warning", "Shader pipelines processed   6 / 12"]
        );
        let Mark::Box {
            at,
            size,
            colour: ACCENT,
        } = page.marks[3]
        else {
            panic!()
        };
        assert!(at[1] >= 2.0 && at[1] + size[1] <= page.size[1]);
        assert!((size[0] - (page.size[0] - 1.6) * 0.5).abs() < 0.001);
    }
}
