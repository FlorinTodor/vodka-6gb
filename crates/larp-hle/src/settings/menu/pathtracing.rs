//! F1: the menu of the path tracing. It takes the input as F10 does, one of the
//! two at a time, and is closed by the same rules.

use super::*;
use larp_gpu::path_tracing::{self as tracing_, PROFILES};
use larp_overlay::pathtracing::{Choice, PathTracingView, Target as At};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

const F1: u8 = 0x70;
/// Of the path tracing, as its pack is named.
pub(super) const VERSION: &str = "0.3.4";
/// The pictures the launcher can start the game with: its word for each, a name,
/// a line, and from which part of the shown size on it is that one.
pub(super) const PICTURES: [(&str, &str, &str, f32); 4] = [
    ("performance", "Performance", "Half size, most FPS", 0.0),
    ("balanced", "Balanced", "58 % size, more FPS", 0.54),
    ("quality", "Quality", "67 % size, recommended", 0.62),
    ("dlaa", "DLAA", "Full size, for 12 GB cards", 0.95),
];
/// The VODKA settings the launcher can start the game with: its word for each, and a name.
pub(super) const LOOKS: [(&str, &str); 2] = [("pathtracing", "Optimised"), ("mine", "Your own")];
/// What sets them apart.
pub(super) const ABOUT: &str = "Optimised: lights on Low, more FPS. Your own: only to compare. Path tracing goes over both.";
/// DLAA goes up to this many pixels.
pub(super) const DLAA_MOST: u32 = 4_980_736;
const KEYS: [(&str, &str); 9] = [
    ("F1", "This menu"),
    ("F2", "Side by side"),
    ("F3", "Path tracing on or off"),
    ("F5", "On-foot controls"),
    ("F6", "Lock or free the cursor"),
    ("F7", "First person view"),
    ("F8", "Camera behind vehicles"),
    ("F9", "Performance panel"),
    ("F10", "VODKA settings"),
];

/// What it does to VODKA's settings, in short; the tab in F10 has each of them
/// ([`larp_gpu::path_tracing::TAKEN`]).
const TAKES: [(&str, &str); 4] = [
    ("Forced on", "Ray Reconstruction. Upscaling must be DLSS"),
    ("Switched off", "The game's own global illumination and reflections: ours take their place"),
    ("Replaced", "Sun shadows, local light shadows, water lighting near you"),
    ("Keep off", "Frame generation, Raw reflections, Neural Rendering. Soft shadows: Low"),
];

struct Menu {
    open: bool,
    key: bool,
    held: u32,
    picked: Option<usize>,
    look: Option<usize>,
    sure: bool,
    focus: Option<At>,
    hover: Option<At>,
    status: Option<(String, bool)>,
    shown: Option<PathTracingView>,
    sampled: Option<Instant>,
    stats: (Option<f32>, Option<Vram>),
}

fn menu() -> MutexGuard<'static, Menu> {
    static MENU: Mutex<Menu> = Mutex::new(Menu {
        open: false, key: false, held: 0, picked: None, look: None, sure: false, focus: None, hover: None,
        status: None, shown: None, sampled: None, stats: (None, None),
    });
    MENU.lock().unwrap_or_else(|e| e.into_inner())
}

/// The launcher that started this game and can do it again.
pub(super) fn launcher() -> Option<PathBuf> {
    std::env::var_os("VODKA_PT_LAUNCHER").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file())
}

/// Which of [`LOOKS`] this game was started with; `None` if there is no choice.
pub(super) fn look() -> Option<usize> {
    let word = std::env::var("VODKA_PT_SETTINGS").ok().filter(|_| launcher().is_some())?;
    LOOKS.iter().position(|l| l.0 == word)
}

/// Another window is in front: it stays, and takes nothing. False if it is closed.
pub(super) fn suspend() -> bool {
    let mut m = menu();
    // What is still down on return is not a new press.
    (m.held, m.key) = (!0, true);
    pointer::cancel();
    m.open
}

/// The menu's share of a poll: `None` leaves it to F10, else whether the title
/// is to get nothing of it.
pub(super) fn poll(s: &mut State, held: u32, raw_vks: &[u8], now: Instant) -> Option<bool> {
    let mut m = menu();
    let key = raw_vks.contains(&F1);
    // (the exchange first: letting go of the key has to be noted too)
    let pressed = !std::mem::replace(&mut m.key, key) && key;
    if !m.open {
        // Someone who gave F10's part to F1 keeps it there.
        if !pressed || crate::modules::gameinput::menu_key() == F1 || tracing_::status().is_none() {
            return None;
        }
        if s.menu.open {
            act(s, Action::Close(0), now);
        }
        *m = Menu {
            open: true, key: true, held, picked: None, look: None, sure: false, focus: None, hover: None,
            status: None, shown: None, sampled: None, stats: (None, None),
        };
        s.menu.held = held;
        s.menu.swallow = None;
        s.menu.repeat = None;
        pointer::set_open(true);
        refresh(&mut m, now, true);
        return Some(true);
    }
    let mut fresh = held & !m.held & !BACK_SOURCES;
    let back = held & BACK_SOURCES != 0 && m.held & BACK_SOURCES == 0;
    m.held = held;
    let toggle = fresh & TOGGLE != 0;
    if pressed || back || toggle {
        m.open = false;
        m.shown = None;
        // What closed it must not reach the title, nor be new to F10; F10's own
        // key opens that one instead.
        s.menu.held = if toggle { held & !TOGGLE } else { held };
        input::close(s, BACK_SOURCES, now);
        return (!toggle).then_some(true);
    }
    s.menu.held = held;
    fresh = input::repeat(&mut s.menu, held, fresh, now);
    let mut dirty = false;
    let along = |more: u32, less: u32| i32::from(fresh & more != 0) - i32::from(fresh & less != 0);
    let (x, y) = (along(RIGHT, LEFT), along(DOWN, UP));
    if x != 0 || y != 0 {
        if let Some(view) = &m.shown {
            m.focus = Some(if m.focus.is_none() { At::Power } else { view.step(x, y) });
        }
        m.hover = None;
        dirty = true;
    } else if fresh & CONFIRM != 0 {
        if let Some(at) = m.focus {
            choose(&mut m, at, true);
            dirty = true;
        }
    } else if let Some(p) = pointer::take() {
        let at = overlay::settings_transform().map(|t| t.point(p.at));
        let on = at.and_then(|at| m.shown.as_ref()?.target(at));
        if p.moved || p.pressed {
            dirty |= std::mem::replace(&mut m.hover, on) != on;
        }
        if p.pressed {
            m.focus = None;
            dirty = true;
            match on {
                Some(At::Close) => {
                    m.open = false;
                    m.shown = None;
                    input::close(s, BACK_SOURCES, now);
                    return Some(true);
                }
                Some(at) => choose(&mut m, at, false),
                None => m.sure = false,
            }
        }
    }
    refresh(&mut m, now, dirty);
    Some(true)
}

fn choose(m: &mut Menu, at: At, by_key: bool) {
    let Some(status) = tracing_::status() else { return };
    if at != At::Relaunch {
        m.sure = false;
    }
    m.status = None;
    match at {
        At::Close => (),
        At::Power => {
            tracing_::turn(!status.on);
            m.status = Some((format!("Path tracing {}", if status.on { "off" } else { "on" }), false));
        }
        At::Split => tracing_::side_by_side(!status.split),
        At::Profile(i) => {
            tracing_::take(i);
            m.status = PROFILES.get(i).map(|p| (format!("Profile: {}", p.0), false));
        }
        At::Picture(i) => {
            if PICTURES[i].0 == "dlaa" && status.sizes.is_some_and(|[_, _, w, h]| w * h > DLAA_MOST) {
                m.status = Some(("DLAA goes up to 2560 x 1440 (3440 x 1440 on wide screens).".into(), true));
                return;
            }
            m.picked = Some(i);
            if by_key && launcher().is_some() {
                m.focus = Some(At::Relaunch);
            }
        }
        At::Look(i) => m.look = Some(i),
        At::Relaunch if !m.sure => m.sure = true,
        At::Relaunch => {
            m.sure = false;
            let picture = m.picked.or_else(|| picture(status.sizes)).unwrap_or(2);
            let profile = status.profile.map_or("normal".into(), |i| PROFILES[i].0.to_lowercase());
            m.status = Some(match relaunch(&profile, PICTURES[picture].0, m.look) {
                Ok(()) => ("The game closes and starts again...".into(), false),
                Err(why) => (format!("Not restarted: {why}"), true),
            });
        }
    }
}

/// Whether the launcher starts this picture with its large program, which takes
/// more memory: DLAA, and at 4K all but Performance.
pub(super) fn large(which: usize, sizes: Option<[u32; 4]>) -> bool {
    const PART: [f32; 4] = [0.25, 0.34, 0.4475, 1.0];
    PICTURES[which].0 == "dlaa" || sizes.is_some_and(|[_, _, w, h]| (w * h) as f32 * PART[which] > 2_097_152.0)
}

/// What is said of a picture, for this screen.
pub(super) fn line_of(which: usize, sizes: Option<[u32; 4]>) -> String {
    let (key, _, line, _) = PICTURES[which];
    match line.split_once(',') {
        Some((size, _)) if key != "dlaa" && large(which, sizes) => format!("{size}, for 12 GB cards"),
        _ => line.to_owned(),
    }
}

/// Which of [`PICTURES`] this size is.
pub(super) fn picture(sizes: Option<[u32; 4]>) -> Option<usize> {
    let [w, _, shown, _] = sizes.filter(|s| s.iter().all(|v| *v != 0))?;
    let part = w as f32 / shown as f32;
    PICTURES.iter().rposition(|p| part >= p.3)
}

/// Starts the launcher, which waits for this game to be gone, then closes the
/// game as its window's own button does.
pub(super) fn relaunch(profile: &str, picture: &str, look: Option<usize>) -> Result<(), String> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading as th, UI::WindowsAndMessaging as wm};
    let script = launcher().ok_or("the launcher was not found")?;
    let window = pointer::foreground().ok_or("the game is not in front")?;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let shell = format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let look = look.map_or(String::new(), |i| format!(" -Settings {}", LOOKS[i].0));
    let line = format!(
        "\"{shell}\" -NoProfile -ExecutionPolicy Bypass -File \"{}\" -Preset {profile} -Image {picture}{look} -NoWait -After {}",
        script.display(),
        std::process::id()
    );
    tracing::info!(%line, "PT full: starting again");
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    // SAFETY: a writable, ended command line; plain structures, and the handles
    // it gives are closed here. It gets none of ours, so the log is let go of.
    unsafe {
        let start = th::STARTUPINFOW { cb: size_of::<th::STARTUPINFOW>() as u32, ..std::mem::zeroed() };
        let mut made = std::mem::zeroed::<th::PROCESS_INFORMATION>();
        use std::ptr::null;
        if th::CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 0, th::CREATE_NEW_CONSOLE, null(), null(), &start, &mut made) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        CloseHandle(made.hThread);
        CloseHandle(made.hProcess);
        wm::PostMessageW(window, wm::WM_CLOSE, 0, 0);
    }
    Ok(())
}

fn refresh(m: &mut Menu, now: Instant, dirty: bool) {
    let due = m.sampled.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(500));
    if !dirty && !due {
        return;
    }
    if due {
        let stats = overlay::settings_stats();
        // The first sample has no rate yet.
        m.stats = (stats.0.or(m.stats.0), stats.1);
        m.sampled = Some(now);
    }
    let Some(status) = tracing_::status() else { return };
    let current = picture(status.sizes);
    let picked = *m.picked.get_or_insert(current.unwrap_or(2));
    let size = |w: u32, h: u32| format!("{w} x {h}");
    let mut stats = vec![];
    if let Some([w, h, to_w, to_h]) = status.sizes {
        stats.push(("Rendered at".to_owned(), size(w, h)));
        stats.push(("Shown at".to_owned(), size(to_w, to_h)));
    }
    if let Some(i) = current {
        let name = PICTURES[i].1;
        stats.push(("Upscaling".to_owned(), if i == 3 { name.to_owned() } else { format!("DLSS {name}") }));
    }
    stats.push(("Denoiser".to_owned(), if status.denoised { "Ray Reconstruction" } else { "Not running" }.to_owned()));
    let paths = if !status.on {
        "None".to_owned()
    } else {
        format!("{}, up to {} bounces", status.paths, status.bounces)
    };
    stats.push(("Paths a pixel".to_owned(), paths));
    if let Some(busy) = status.busy {
        stats.push(("Graphics card".to_owned(), format!("{busy:.0} % busy")));
    }
    let view = PathTracingView {
        version: format!("{VERSION} for VODKA {}", overlay::version()),
        on: status.on,
        running: status.running,
        hindered: status.hindered.map(str::to_owned),
        split: status.split,
        fps: m.stats.0,
        vram: m.stats.1.clone(),
        stats,
        profiles: PROFILES.iter().map(|p| Choice { name: p.0.into(), line: p.1.into() }).collect(),
        profile: status.profile,
        pictures: PICTURES.iter().enumerate().map(|(i, p)| Choice { name: p.1.into(), line: line_of(i, status.sizes) }).collect(),
        picture: current,
        looks: if look().is_some() { LOOKS.iter().map(|l| l.1.into()).collect() } else { vec![] },
        look: m.look.or_else(look).unwrap_or(0),
        about: ABOUT.into(),
        picked,
        launcher: launcher().is_some(),
        sure: m.sure,
        takes: TAKES.iter().map(|t| (t.0.into(), t.1.into())).collect(),
        keys: KEYS.iter().map(|k| (k.0.into(), k.1.into())).collect(),
        status: m.status.clone(),
        focus: m.focus,
        hover: m.hover,
    };
    if m.shown.as_ref() != Some(&view) {
        overlay::show_path_tracing(view.clone());
        m.shown = Some(view);
    }
}

#[test]
fn a_size_tells_its_picture() {
    let of = |w, h| picture(Some([w, h, 2560, 1440])).map(|i| PICTURES[i].0);
    assert_eq!(of(1280, 720), Some("performance"));
    assert_eq!(of(1488, 840), Some("balanced"));
    assert_eq!(of(1712, 960), Some("quality"));
    assert_eq!(of(2560, 1440), Some("dlaa"));
    assert_eq!(picture(Some([0, 0, 0, 0])), None);
    let heavy = |w, h| [0, 1, 2, 3].map(|i| large(i, Some([1, 1, w, h])));
    assert_eq!(heavy(2560, 1440), [false, false, false, true]);
    assert_eq!(heavy(3440, 1440), [false, false, true, true]);
    assert_eq!(heavy(3840, 2160), [false, true, true, true]);
    assert_eq!(line_of(2, Some([1, 1, 2560, 1440])), PICTURES[2].2);
    assert_eq!(line_of(2, Some([1, 1, 3840, 2160])), "67 % size, for 12 GB cards");
}

/// The key goes through what every poll of the input does, focus included.
#[test]
fn f1_opens_and_closes_it_every_time() {
    if !super::tests::isolated(&[("VODKA_PT_FULL", "1")]) {
        return;
    }
    let mut s = super::tests::closed_menu();
    let now = Instant::now();
    let press = |s: &mut State| {
        let down = poll(s, 0, &[F1], now);
        let held = poll(s, 0, &[F1], now);
        let open = menu().open;
        poll(s, 0, &[], now);
        (down, held, open)
    };
    // The launcher's window is in front while the game starts.
    assert!(!suspend());
    assert_eq!(poll(&mut s, 0, &[], now), None);
    for _ in 0..3 {
        assert_eq!(press(&mut s), (Some(true), Some(true), true));
        assert_eq!(press(&mut s).2, false);
    }
    // The title gets none of the three keys.
    use crate::modules::gameinput::{path_tracing_key, shortcut};
    assert!([0x70, 0x71, 0x72].into_iter().all(|vk| path_tracing_key(vk) && shortcut(vk)));
    assert!(!path_tracing_key(0x73) && !shortcut(0x73));
    // F1 held while the player comes back is not a press.
    assert!(!suspend());
    assert_eq!(poll(&mut s, 0, &[F1], now), None);
    assert!(!menu().open);
}
