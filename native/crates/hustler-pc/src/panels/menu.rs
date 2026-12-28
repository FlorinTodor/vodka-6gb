// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-28. Share HDR calibration from skuzadev, somacoder and hodenbaer (1c0235c5).
// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' touchpad controls via skuzadev (9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Preview native menu and overlay appearance changes.
// VODKA Continued, 2026-12-27. Clear only the failed overlay save on a successful retry.
// VODKA Continued, 2026-12-26. Keep the selected multiplier separate from DLSS-G output.
// VODKA Continued, 2026-12-26. Report unavailable NVIDIA settings in the Picture menu.
//! The player's settings on a panel: where the choice stands, what a key does to it, and how it looks. What comes of a change is not done here:
//! every key is answered with what is to be done ([`Act`]).
use std::time::{Duration, Instant};

use super::page::*;
use crate::render::framegen::Output;

/// How many lines there are for settings; with more of them the page moves along.
const LINES: usize = 14;
/// A value stands for so long before it counts: whoever goes through many of them means the last one.
const RESTS: Duration = Duration::from_millis(450);

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Is {
    /// One of several, and which. The first is what it is if the player says nothing.
    One { of: Vec<String>, at: usize },
    /// A file value between two choices. The first turn selects its lower or upper neighbour.
    Custom { of: Vec<String>, value: String, next: usize },
    /// A key, or a button of the mouse.
    Key(String),
    Pad { seat: Option<usize>, button: usize, value: String, hint: &'static str },
    /// It does something when it is told to.
    Does,
    /// An environment variable says it.
    Fixed { value: String, by: &'static str },
    /// A status row, without actions or a save path.
    Unavailable(&'static str),
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Item {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) about: String,
    /// What there is to say of when a change counts; nothing: at once.
    pub(super) when: Option<&'static str>,
    pub(super) is: Is,
}

/// One of the menu's pages.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Leaf {
    pub(super) name: &'static str,
    pub(super) items: Vec<Item>,
}

/// What the player wants of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Do {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    LeafBefore,
    LeafAfter,
}

/// What comes of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Act {
    /// A setting gets another value: which one of [`Is::One`].
    Set { key: &'static str, to: usize },
    /// A control gets a key; none: it has none any more.
    Bind { key: &'static str, to: Option<u8> },
    Pad { key: &'static str, seat: Option<usize>, button: usize, at: usize },
    /// An [`Is::Does`] was told to.
    Told(&'static str),
    /// The next key is for a control, whatever it is; or not any more.
    Listen(bool),
    Close,
}

const ESCAPE: u8 = 0x1b;
const DELETE: u8 = 0x2e;

enum Notice {
    Good,
    Warning,
    Failed(&'static str),
}

struct Capture {
    key: &'static str,
    seat: Option<usize>,
    button: usize,
    deadline: Instant,
    ignored: Option<u16>,
}

pub(super) struct Menu {
    leaves: Vec<Leaf>,
    leaf: usize,
    /// For each leaf: the item the player is at, and the first one that is seen.
    places: Vec<(usize, usize)>,
    /// The item the player is at has got another value, and nobody knows of it yet: since when.
    changed: Option<Instant>,
    listening: bool,
    capture: Option<Capture>,
    /// What there is to say of the last change, and whether it went wrong.
    said: Option<(String, Notice)>,
    hdr_peak: u32,
    generation: Option<Output>,
    next_generation: Option<Instant>,
}

impl Menu {
    pub(super) fn new(leaves: Vec<Leaf>) -> Menu {
        let places = vec![(0, 0); leaves.len()];
        Menu { leaves, leaf: 0, places, changed: None, listening: false, capture: None, said: None, hdr_peak: 0, generation: None, next_generation: None }
    }

    /// The settings as they are by now. The player stays where they are.
    pub(super) fn renew(&mut self, leaves: Vec<Leaf>) {
        self.places.resize(leaves.len(), (0, 0));
        self.leaves = leaves;
        self.leaf = self.leaf.min(self.leaves.len().saturating_sub(1));
        for (leaf, place) in self.leaves.iter().zip(&mut self.places) {
            place.0 = place.0.min(leaf.items.len().saturating_sub(1));
        }
        self.changed = None;
    }

    /// A connected pad can switch from short to full reports. Rebuild the
    /// controller page on that transition, never over a pending choice.
    pub(super) fn connection_changed(&self, key: &str, status: impl FnOnce() -> Option<&'static str>) -> bool {
        if self.changed.is_some() {
            return false;
        }
        let Some(row) = self.leaves.get(self.leaf).and_then(|leaf| leaf.items.iter().find(|i| i.key == key)) else {
            return false;
        };
        let shown = match row.is {
            Is::Unavailable(reason) => Some(reason),
            _ => None,
        };
        status() != shown
    }

    /// Refresh just the facts. Rebuilding the menu here would discard a pending edit.
    pub(super) fn refresh_generation(&mut self, now: Instant, read: impl FnOnce() -> Option<Output>) -> bool {
        if !self.item().is_some_and(|i| matches!(i.key, "frame_generation" | "frame_generator") && !matches!(i.is, Is::Unavailable(_))) {
            self.next_generation = None;
            return self.generation.take().is_some();
        }
        if self.next_generation.is_some_and(|next| now < next) {
            return false;
        }
        self.next_generation = Some(now + Duration::from_millis(250));
        let Some(state) = read() else { return false };
        self.generation.replace(state) != Some(state)
    }

    pub(super) fn refresh_hdr(&mut self, peak: u32) -> bool {
        std::mem::replace(&mut self.hdr_peak, peak) != peak
    }

    /// How it went with a change.
    pub(super) fn went(&mut self, key: &'static str, how: Result<(), String>) {
        let label = self.leaves.iter().flat_map(|leaf| &leaf.items).find(|item| item.key == key).map_or("", |item| item.label);
        let here = self.item().filter(|item| item.key == key).map(|item| item.when.unwrap_or_default());
        self.said = match (how, here) {
            (Err(why), _) => Some((format!("{label}: {why}"), Notice::Failed(key))),
            (Ok(()), Some(when)) => Some((format!("Kept. {when}").trim_end().to_owned(), Notice::Good)),
            // (The player has gone on already.)
            (Ok(()), None) => return,
        };
    }

    /// The shortcut works on any row. A successful retry clears its own
    /// warning only. A temporary mode change need not have written anything.
    pub(super) fn cycled(&mut self, result: Result<(), String>) {
        match result {
            Err(why) => self.went("perf_overlay", Err(why)),
            Ok(()) if matches!(self.said, Some((_, Notice::Failed("perf_overlay")))) => self.said = None,
            Ok(()) => {}
        }
    }

    /// Something is wrong that the player should know of.
    pub(super) fn tells(&mut self, wrong: String) {
        self.said = Some((wrong, Notice::Warning));
    }

    /// The next key is for a control.
    pub(super) fn listens(&self) -> bool {
        self.listening
    }

    pub(super) fn resetting(&mut self) -> Option<Act> {
        let item = self.item()?;
        let Is::Pad { seat, button, .. } = item.is else { return None };
        Some(Act::Pad { key: item.key, seat, button, at: button })
    }

    pub(super) fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Ignore the confirming press and anything already down when it lifts.
    /// The next button counts, including B. Escape and timeout never save.
    pub(super) fn capture(&mut self, held: u16, cancel: bool, now: Instant) -> Option<Act> {
        let c = self.capture.as_mut()?;
        if cancel || now >= c.deadline {
            self.capture = None;
            self.said = Some(("Rebind cancelled.".into(), Notice::Good));
            return None;
        }
        let Some(ignored) = &mut c.ignored else {
            if held & 1 == 0 {
                c.ignored = Some(held);
            }
            return None;
        };
        *ignored &= held;
        let fresh = held & !*ignored;
        if fresh == 0 {
            return None;
        }
        let capture = self.capture.take()?;
        Some(Act::Pad {
            key: capture.key, seat: capture.seat, button: capture.button, at: fresh.trailing_zeros() as usize,
        })
    }

    fn item(&mut self) -> Option<&mut Item> {
        let at = self.places.get(self.leaf)?.0;
        self.leaves.get_mut(self.leaf)?.items.get_mut(at)
    }

    /// Drawing can preview a choice while an arrow is held. Only settle writes it.
    pub(super) fn preview(&mut self) -> Option<(&'static str, Option<usize>)> {
        self.changed?;
        let item = self.item()?;
        if let Is::One { at, .. } = item.is { Some((item.key, at.checked_sub(1))) } else { None }
    }

    /// The value that nobody knows of yet, if it has stood long enough.
    pub(super) fn due(&mut self, now: Instant) -> Option<Act> {
        self.changed.filter(|&since| now.saturating_duration_since(since) >= RESTS)?;
        self.settle()
    }

    /// ... or at once.
    pub(super) fn settle(&mut self) -> Option<Act> {
        self.changed.take()?;
        let item = self.item()?;
        if let Is::One { at, .. } = item.is { Some(Act::Set { key: item.key, to: at }) } else { None }
    }

    pub(super) fn act(&mut self, what: Do, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        if !matches!(what, Do::Left | Do::Right | Do::Enter) {
            acts.extend(self.settle());
        }
        self.said = None;
        match what {
            Do::Up | Do::Down => self.go(what == Do::Down),
            Do::LeafBefore | Do::LeafAfter => {
                let n = self.leaves.len().max(1);
                self.leaf = (self.leaf + if what == Do::LeafAfter { 1 } else { n - 1 }) % n;
            }
            Do::Back => acts.push(Act::Close),
            Do::Left | Do::Right | Do::Enter => acts.extend(self.turn(what, now)),
        }
        acts
    }

    fn go(&mut self, down: bool) {
        let (Some(leaf), Some((at, top))) = (self.leaves.get(self.leaf), self.places.get_mut(self.leaf)) else { return };
        let n = leaf.items.len().max(1);
        *at = (*at + if down { 1 } else { n - 1 }) % n;
        *top = (*top).clamp((*at + 1).saturating_sub(LINES), *at);
    }

    /// Something is done to the item the player is at.
    fn turn(&mut self, what: Do, now: Instant) -> Option<Act> {
        let item = self.item()?;
        let key = item.key;
        match &mut item.is {
            Is::Custom { of, next, .. } => {
                let at = if what == Do::Left { *next - 1 } else { *next };
                item.is = Is::One { of: std::mem::take(of), at };
                self.changed = Some(now);
                None
            }
            Is::One { of, at } => {
                let n = of.len().max(1);
                *at = (*at + if what == Do::Left { n - 1 } else { 1 }) % n;
                self.changed = Some(now);
                None
            }
            Is::Pad { seat, button, .. } if what == Do::Enter => {
                self.capture = Some(Capture {
                    key, seat: *seat, button: *button, deadline: now + Duration::from_secs(5), ignored: None,
                });
                None
            }
            Is::Key(_) if what == Do::Enter => {
                self.listening = true;
                Some(Act::Listen(true))
            }
            Is::Does if what == Do::Enter => Some(Act::Told(key)),
            Is::Fixed { by, .. } => {
                let said = format!("{by} in the environment says it; it is not changed here.");
                self.said = Some((said, Notice::Warning));
                None
            }
            Is::Pad { .. } | Is::Key(_) | Is::Does | Is::Unavailable(_) => None,
        }
    }

    /// The key that was waited for: a key's or a mouse button's number.
    pub(super) fn heard(&mut self, vk: u8) -> Vec<Act> {
        self.listening = false;
        let mut acts = vec![Act::Listen(false)];
        match (self.item().map(|item| item.key), vk) {
            (_, ESCAPE) => self.said = Some(("It stays as it was.".into(), Notice::Good)),
            (Some(key), DELETE) => acts.push(Act::Bind { key, to: None }),
            (Some(key), vk) => acts.push(Act::Bind { key, to: Some(vk) }),
            (None, _) => {}
        }
        acts
    }

    pub(super) fn page(&self) -> Page {
        const WIDTH: f32 = 46.0;
        const MARGIN: f32 = 1.2;
        const INSIDE: f32 = WIDTH - 2.0 * MARGIN;
        const HIGH: f32 = 1.75;
        let mut p = Page::wide(WIDTH);
        let y = p.more(3.0);
        p.fill([0.0, y], [WIDTH, 3.0], HEAD);
        p.words([MARGIN, y], [10.0, 3.0], "Settings", How::of(TEXT).em(1.45).bold());
        let mut x = WIDTH - MARGIN;
        for (i, leaf) in self.leaves.iter().enumerate().rev() {
            let wide = 0.62 * leaf.name.chars().count() as f32 + 1.4;
            x -= wide;
            let this = i == self.leaf;
            let how = How::of(if this { TEXT } else { QUIET }).at(Side::Middle);
            p.words([x, y], [wide, 3.0], leaf.name, if this { how.bold() } else { how });
            if this {
                p.fill([x + 0.4, y + 2.86], [wide - 0.8, 0.14], ACCENT);
            }
        }
        p.more(0.5);
        let (items, (at, top)) = match (self.leaves.get(self.leaf), self.places.get(self.leaf)) {
            (Some(leaf), Some(&place)) => (&leaf.items[..], place),
            _ => (&[][..], (0, 0)),
        };
        for line in 0..LINES {
            let y = p.more(HIGH);
            let Some(item) = items.get(top + line) else { continue };
            let this = top + line == at;
            if this {
                p.fill([0.5, y], [WIDTH - 1.0, HIGH], CHOSEN);
                p.fill([0.5, y], [0.22, HIGH], ACCENT);
            }
            let label = How::of(if this { TEXT } else { QUIET });
            p.words([MARGIN, y], [24.0, HIGH], item.label, if this { label.bold() } else { label });
            let (value, colour) = match &item.is {
                _ if this && self.capturing() => ("Press a pad button".into(), WARN),
                _ if this && self.listening => ("press a key or a mouse button".into(), WARN),
                // (What nobody chose stands back.)
                Is::One { of, at } => (of.get(*at).cloned().unwrap_or_default(), if *at == 0 { QUIET } else { VALUE }),
                Is::Custom { value, .. } => (value.clone(), VALUE),
                Is::Pad { value: key, .. } | Is::Key(key) => (key.clone(), VALUE),
                Is::Does => ("Enter".into(), QUIET),
                Is::Fixed { value, .. } => (value.clone(), QUIET),
                Is::Unavailable(reason) => (reason.to_string(), WARN),
            };
            let room = ([25.6, y], [INSIDE - 24.4 - 1.5, HIGH]);
            p.words(room.0, room.1, value, How::of(if this && colour == QUIET { TEXT } else { colour }).at(Side::Right));
            if this && matches!(item.is, Is::One { .. } | Is::Custom { .. }) {
                p.words([24.2, y], [1.2, HIGH], "\u{2039}", How::of(ACCENT).em(1.3).bold());
                p.words([WIDTH - MARGIN - 1.2, y], [1.2, HIGH], "\u{203a}", How::of(ACCENT).em(1.3).bold().at(Side::Right));
            }
        }
        // How far along the page is, at its right side.
        if items.len() > LINES {
            let (all, high) = (LINES as f32 * HIGH, items.len() as f32);
            let from = p.size[1] - all;
            p.fill([WIDTH - 0.32, from], [0.12, all], LINE);
            p.fill([WIDTH - 0.32, from + all * top as f32 / high], [0.12, all * LINES as f32 / high], EDGE);
        }
        p.more(0.4);
        p.rule(MARGIN);
        p.more(0.35);
        let y = p.more(2.9);
        let item = items.get(at);
        let about = match item {
            Some(Item { is: Is::Pad { hint, .. }, .. }) if self.capturing() => *hint,
            _ => item.map_or("", |i| i.about.as_str()),
        };
        p.words([MARGIN, y], [INSIDE, 2.9], about, How::of(TEXT).wrap());
        let y = p.more(1.5);
        let when = || item.and_then(|i| i.when).map(|when| (when.to_owned(), QUIET));
        let wrong = matches!(self.said, Some((_, Notice::Warning | Notice::Failed(_))));
        let said = self.said.as_ref().map(|(text, _)| (text.clone(), if wrong { BAD } else { GOOD }));
        if let Some(output) = self.generation.filter(|_| !wrong) {
            let g = output.frames;
            let rate = |n: u32| if n == 0 { "--".to_string() } else { format!("{n}x") };
            let accepted = if g.accepted == 0 { "Off".to_string() } else { rate(g.accepted) };
            let kept = if said.is_some() { "Kept.   " } else { "" };
            let line = if output == Output::NONE {
                format!("{kept}No active frame generator")
            } else {
                let max = if output.name == "FSR" { "Maximum" } else { "Driver max" };
                format!("{kept}{}   {max} {}   Accepted {accepted}   Last shown {}", output.name, rate(g.limit), rate(g.shown))
            };
            p.words([MARGIN, y], [INSIDE, 1.5], line, How::of(QUIET).em(0.9));
        } else if !wrong && let Some(line) = item.and_then(|i| crate::render::hdr::calibration_status(i.key, self.hdr_peak)) {
            let kept = if said.is_some() { "Kept.   " } else { "" };
            p.words([MARGIN, y], [INSIDE, 1.5], format!("{kept}{line}"), How::of(QUIET).em(0.9));
        } else if let Some((text, colour)) = said.or_else(when) {
            p.words([MARGIN, y], [INSIDE, 1.5], text, How::of(colour));
        }
        p.more(0.3);
        let y = p.more(2.0);
        p.fill([0.0, y], [WIDTH, 2.0], HEAD);
        let keys = match item.map(|i| &i.is) {
            _ if self.capturing() => "Press a controller button within 5 seconds      Esc  cancel",
            Some(Is::Pad { .. }) => "Enter / A  change      Delete  reset      Tab  next page      Esc  close",
            _ if self.listening => "Esc  as it was      Delete  no key",
            Some(Is::Unavailable(_) | Is::Fixed { .. }) => "Up/Down  move      Tab  next page      Esc  close",
            Some(Is::Key(_)) => "Up/Down  move      Enter  another key      Tab  next page      Esc  close",
            Some(Is::Does) => "Up/Down  move      Enter  do it      Tab  next page      Esc  close",
            _ => "Up/Down  move      Left/Right  change      Tab  next page      Esc  close",
        };
        p.words([MARGIN, y], [INSIDE, 2.0], keys, How::of(QUIET).em(0.9));
        if !items.is_empty() {
            p.words([MARGIN, y], [INSIDE, 2.0], format!("{} of {}", at + 1, items.len()), How::of(QUIET).em(0.9).at(Side::Right));
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &'static str, is: Is) -> Item {
        Item { key, label: key, about: format!("about {key}"), when: None, is }
    }

    fn one(key: &'static str, n: usize) -> Item {
        item(key, Is::One { of: (0..n).map(|i| format!("{key}{i}")).collect(), at: 0 })
    }

    fn menu() -> Menu {
        let keys = vec![item("Jump", Is::Key("Space".into())), item("back", Is::Does), item("set", Is::Fixed { value: "on".into(), by: "LARP_SET" })];
        let many: Vec<Item> = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p"].into_iter().map(|k| one(k, 3)).collect();
        Menu::new(vec![Leaf { name: "Picture", items: many }, Leaf { name: "Keys", items: keys }])
    }

    #[test]
    fn edge_rows_follow_full_reports_without_discarding_a_pending_edit() {
        let t = Instant::now();
        let key = "controller_edge_left_fn";
        let page = |row| vec![Leaf { name: "Controller", items: vec![row] }];
        let mut m = Menu::new(page(item(key, Is::Unavailable("No Edge report"))));
        assert!(!m.connection_changed(key, || Some("No Edge report")));
        assert!(m.act(Do::Right, t).is_empty());
        assert_eq!(m.settle(), None);
        assert!(m.connection_changed(key, || None));
        m.renew(page(one(key, 18)));
        assert!(!m.connection_changed(key, || None));
        m.act(Do::Right, t);
        assert!(!m.connection_changed(key, || Some("No Edge report")));
        assert_eq!(m.due(t + RESTS), Some(Act::Set { key, to: 1 }));
        assert!(m.connection_changed(key, || Some("No Edge report")));
        assert!(!menu().connection_changed(key, || panic!("unrelated page")));
    }

    #[test]
    fn calibration_status_tracks_the_output_and_yields_to_save_errors() {
        let key = "hdr_peak_brightness";
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![one(key, 3)] }]);
        let has = |text: &str, m: &Menu| m.page().marks.iter().any(|mark| {
            matches!(mark, Mark::Words { text: t, .. } if t.contains(text))
        });
        assert!(has("No effect while HDR10 is inactive.", &menu));
        assert!(menu.refresh_hdr(950));
        assert!(!menu.refresh_hdr(950));
        assert!(has("950 nits", &menu));
        menu.went(key, Ok(()));
        assert!(has("950 nits", &menu) && has("Kept.", &menu));
        assert!(menu.refresh_hdr(0));
        assert!(has("HDR10 is inactive", &menu) && !has("950 nits", &menu));
        menu.went(key, Err("read only".into()));
        assert!(has("read only", &menu) && !has("HDR10 is inactive", &menu));
    }

    #[test]
    fn both_generation_rows_follow_completed_presents_even_while_editing() {
        use crate::render::streamline::Generation;
        let mut now = Instant::now();
        let has = |m: &Menu, text: &str| m.page().marks.iter().any(|mark| matches!(mark, Mark::Words { text: t, .. } if t.contains(text)));
        for key in ["frame_generation", "frame_generator"] {
            let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![one(key, 3)] }]);
            let fsr = Output { name: "FSR", frames: Generation { limit: 2, accepted: 2, shown: 1 } };
            assert!(menu.refresh_generation(now, || Some(fsr)));
            assert!(has(&menu, "FSR   Maximum 2x   Accepted 2x   Last shown 1x"));
            now += Duration::from_millis(250);
            assert!(!menu.refresh_generation(now, || None));
            assert!(has(&menu, "FSR   Maximum"));
            now += Duration::from_millis(250);
            let intel = Output { name: "XeSS", frames: Generation { limit: 4, accepted: 3, shown: 2 } };
            assert!(menu.refresh_generation(now, || Some(intel)));
            assert!(has(&menu, "XeSS   Driver max 4x   Accepted 3x   Last shown 2x"));
            now += Duration::from_millis(250);
            let unknown = Output { frames: Generation { shown: 0, ..intel.frames }, ..intel };
            assert!(menu.refresh_generation(now, || Some(unknown)));
            assert!(has(&menu, "Last shown --"));
            assert!(!has(&menu, "DLSS-G"));
            now += Duration::from_millis(250);
            assert!(menu.refresh_generation(now, || Some(Output::NONE)));
            assert!(has(&menu, "No active frame generator") && !has(&menu, "Last shown"));
        }
    }

    #[test]
    fn generation_refresh_preserves_a_pending_choice_and_save_errors() {
        let now = Instant::now();
        let choices = ["default", "off", "2x", "3x", "4x"].map(String::from).to_vec();
        let row = item("frame_generation", Is::One { of: choices, at: 3 });
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![row, one("other", 2)] }]);
        let has = |m: &Menu, text: &str| m.page().marks.iter().any(|mark| matches!(mark, Mark::Words { text: t, .. } if t.contains(text)));
        use crate::render::streamline::Generation;
        let dlss = |frames| Output { name: "DLSS-G", frames };
        let low = Generation { limit: 2, accepted: 2, shown: 1 };
        assert!(menu.refresh_generation(now, || Some(dlss(low))));
        assert!(has(&menu, "Driver max 2x   Accepted 2x   Last shown 1x"));
        assert!(menu.act(Do::Right, now).is_empty());
        assert!(!menu.refresh_generation(now, || panic!("polled too soon")));
        let later = now + Duration::from_millis(250);
        assert!(menu.refresh_generation(later, || Some(dlss(Generation { limit: 4, ..low }))));
        assert!(has(&menu, "4x") && has(&menu, "Driver max 4x   Accepted 2x"));
        assert_eq!(menu.due(now + RESTS), Some(Act::Set { key: "frame_generation", to: 4 }));
        menu.went("frame_generation", Ok(()));
        assert!(has(&menu, "Kept.   DLSS-G"));
        menu.went("frame_generation", Err("read only".into()));
        assert!(has(&menu, "read only") && !has(&menu, "Driver max"));
        menu.act(Do::Down, later);
        menu.refresh_generation(later, || panic!("unrelated row"));
        assert!(!has(&menu, "Driver max"));
    }

    #[test]
    fn unavailable_settings_have_no_change_prompt_or_save_action() {
        let now = Instant::now();
        let status = item("Frame generation", Is::Unavailable("Unsupported"));
        let mut menu = Menu::new(vec![Leaf { name: "Picture", items: vec![status, one("Scale", 3)] }]);
        let page = menu.page();
        assert!(page.text().contains(&"Unsupported"));
        assert!(!page.text().iter().any(|s| s.contains("change") || *s == "‹" || *s == "›"));
        for action in [Do::Left, Do::Right, Do::Enter] {
            assert!(menu.act(action, now).is_empty());
            assert_eq!(menu.due(now + RESTS), None);
        }
        assert!(menu.act(Do::Down, now).is_empty());
        assert!(menu.act(Do::Right, now).is_empty());
        assert_eq!(menu.due(now + RESTS), Some(Act::Set { key: "Scale", to: 1 }));
    }

    #[test]
    fn a_custom_value_can_be_changed_in_either_direction() {
        for (turn, to) in [(Do::Left, 1), (Do::Right, 2)] {
            let mut m = menu();
            let of = vec!["default".into(), "30%".into(), "40%".into()];
            m.item().unwrap().is = Is::Custom { of, value: "35%".into(), next: 2 };
            assert!(m.page().text().contains(&"35%"));
            m.act(turn, Instant::now());
            assert_eq!(m.settle(), Some(Act::Set { key: "a", to }));
        }
    }

    #[test]
    fn a_value_counts_once_it_stands_or_the_player_goes_on() {
        let (mut m, t) = (menu(), Instant::now());
        let later = |ms| t + Duration::from_millis(ms);
        assert_eq!(m.act(Do::Right, t), []);
        assert_eq!(m.act(Do::Right, later(200)), []);
        assert!(m.changed.is_some() && m.page().text().contains(&"a2"));
        assert_eq!(m.due(later(400)), None, "not that long since the last key");
        assert_eq!(m.due(later(700)), Some(Act::Set { key: "a", to: 2 }));
        assert_eq!((m.due(later(9000)), m.changed.is_some()), (None, false));
        // Round and round; and whoever goes on has made up their mind.
        assert_eq!(m.act(Do::Right, later(1000)), []);
        assert_eq!(m.act(Do::Left, later(1100)), []);
        assert_eq!(m.act(Do::Down, later(1200)), [Act::Set { key: "a", to: 2 }]);
        assert_eq!(m.act(Do::Left, later(1300)), []);
        assert_eq!(m.act(Do::Back, later(1400)), [Act::Set { key: "b", to: 2 }, Act::Close]);
        assert_eq!(m.act(Do::LeafAfter, later(1500)), []);
    }

    /// Keys and mouse have nothing on their page when they are switched off (`LARP_MNK=0`): a page with a text of no letters, which ended the game.
    #[test]
    fn a_page_with_nothing_on_it_is_drawn() {
        let mut m = Menu::new(vec![Leaf { name: "Picture", items: vec![one("a", 2)] }, Leaf { name: "Keys and mouse", items: Vec::new() }]);
        assert_eq!(m.act(Do::LeafAfter, Instant::now()), []);
        let page = m.page();
        assert!(page.text().contains(&""));
        super::super::paint::paint(&page, 20.0).unwrap();
    }

    #[test]
    fn the_page_moves_along_with_the_player() {
        let (mut m, t) = (menu(), Instant::now());
        let seen = |m: &Menu| m.page().text().iter().filter(|t| t.len() == 1 && t.is_ascii()).map(ToString::to_string).collect::<String>();
        assert_eq!(seen(&m), "abcdefghijklmn");
        for _ in 0..14 {
            m.act(Do::Down, t);
        }
        assert_eq!((seen(&m).as_str(), m.item().unwrap().key), ("bcdefghijklmno", "o"));
        m.act(Do::Down, t);
        m.act(Do::Down, t);
        assert_eq!((seen(&m).as_str(), m.item().unwrap().key), ("abcdefghijklmn", "a"), "the first follows the last");
        m.act(Do::Up, t);
        assert_eq!((seen(&m).as_str(), m.item().unwrap().key), ("cdefghijklmnop", "p"));
        assert!(m.page().text().contains(&"16 of 16"));
        // Fewer of them: nobody stands beside the page.
        let mut fewer = menu().leaves;
        fewer[0].items.truncate(3);
        m.renew(fewer);
        assert_eq!(m.item().unwrap().key, "c");
        m.renew(Vec::new());
        assert!(m.item().is_none() && m.act(Do::Down, t).is_empty() && m.act(Do::Right, t).is_empty());
        m.page();
    }

    #[test]
    fn pad_capture_waits_for_confirm_and_ignores_holds_then_accepts_cancel_button() {
        let row = item("Jump", Is::Pad { seat: Some(0), button: 2, value: "Square".into(), hint: "Capture help" });
        let mut m = Menu::new(vec![Leaf { name: "Controller", items: vec![row] }]);
        let t = Instant::now();
        let bind = |at| Act::Pad { key: "Jump", seat: Some(0), button: 2, at };
        assert_eq!(m.resetting(), Some(bind(2)));
        assert!(m.act(Do::Enter, t).is_empty());
        let hint = "Capture help";
        assert!(m.page().text().contains(&hint));
        for held in [1, 5, 4, 4] {
            assert_eq!(m.capture(held, false, t), None);
            assert!(m.capturing());
        }
        assert_eq!(m.capture(6, false, t), Some(bind(1)));
        assert!(!m.page().text().contains(&hint));
        assert!(!m.capturing());
        for (cancel, time) in [(true, t), (false, t + Duration::from_secs(5))] {
            m.act(Do::Enter, t);
            assert_eq!(m.capture(0, false, t), None);
            assert_eq!(m.capture(1, cancel, time), None);
            assert!(!m.capturing());
        }
    }

    #[test]
    fn a_control_gets_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.act(Do::LeafAfter, t);
        assert_eq!(m.act(Do::Right, t), [], "only Enter begins that");
        assert_eq!(m.act(Do::Enter, t), [Act::Listen(true)]);
        assert!(m.listens() && m.page().text().contains(&"press a key or a mouse button"));
        assert_eq!(m.heard(b'E'), [Act::Listen(false), Act::Bind { key: "Jump", to: Some(b'E') }]);
        assert!(!m.listens());
        m.act(Do::Enter, t);
        assert_eq!(m.heard(DELETE), [Act::Listen(false), Act::Bind { key: "Jump", to: None }]);
        m.act(Do::Enter, t);
        assert_eq!(m.heard(ESCAPE), [Act::Listen(false)]);
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Enter, t), [Act::Told("back")]);
        // What the environment says stays.
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Right, t), []);
        assert!(m.changed.is_none() && m.page().text().iter().any(|t| t.contains("LARP_SET")));
        // The one that does something is told by Enter alone, and the last page is followed by the first.
        m.act(Do::Up, t);
        assert_eq!(m.act(Do::Left, t), []);
        m.act(Do::LeafAfter, t);
        assert_eq!(m.item().unwrap().key, "a");
    }

    #[test]
    fn preview_does_not_commit_a_held_setting_or_lose_default() {
        let mut m = Menu::new(vec![Leaf { name: "Picture", items: vec![one("panel_position", 7)] }]);
        let now = Instant::now();
        assert!(m.preview().is_none());
        assert!(m.act(Do::Left, now).is_empty());
        assert_eq!(m.preview(), Some(("panel_position", Some(5))));
        assert!(m.act(Do::Right, now).is_empty());
        assert_eq!(m.preview(), Some(("panel_position", None)));
        assert_eq!(m.due(now + RESTS), Some(Act::Set { key: "panel_position", to: 0 }));
        assert!(m.preview().is_none());
    }

    #[test]
    fn overlay_retry_clears_its_warning_even_on_another_row() {
        let rows = || vec![Leaf { name: "Picture", items: vec![one("scale", 3), one("perf_overlay", 4)] }];
        let mut m = Menu::new(rows());
        m.cycled(Err("read only".into()));
        assert!(m.page().text().contains(&"perf_overlay: read only"));
        m.renew(rows());
        m.cycled(Ok(()));
        assert!(m.said.is_none());
        m.went("scale", Err("disk full".into()));
        m.cycled(Ok(()));
        assert!(m.page().text().contains(&"scale: disk full"));
        m.act(Do::Down, Instant::now());
        m.went("perf_overlay", Err("writer busy".into()));
        m.cycled(Ok(()));
        assert!(m.said.is_none());
    }

    #[test]
    fn what_went_wrong_is_said_until_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.leaves[0].items[0].when = Some("from the next start on");
        assert!(m.page().text().contains(&"from the next start on"));
        m.went("a", Err("the disk is full".into()));
        let page = m.page();
        assert!(page.text().contains(&"a: the disk is full") && !page.text().contains(&"from the next start on"));
        m.act(Do::Down, t);
        assert!(!m.page().text().contains(&"a: the disk is full"));
        // It went well: that is said where the player is, not of what they have left.
        m.went("a", Ok(()));
        assert!(m.said.is_none());
        m.went("b", Ok(()));
        assert!(m.page().text().contains(&"Kept."));
        m.act(Do::Up, t);
        m.went("a", Ok(()));
        assert!(m.page().text().contains(&"Kept. from the next start on"));
    }
}
