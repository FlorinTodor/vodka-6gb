//! Native mods: every `.dll` and `.asi` in the `mods` folder beside
//! the installation or program (after the configured folder) is loaded before the title
//! starts. Ported from LarpCity's `apps/larp/src/mods.rs` (the `mods\`
//! loader; its MFG Unlocker, `winmm.dll` and host-name parts are not part of
//! this port). `LARP_NO_MODS=1` turns it off.
//!
//! The `.asi` files beside a plugin host ([`ASI_HOSTS`], ViceHook) are left
//! to that host, which loads them itself once it has loaded; if it fails to
//! load, they are loaded here as without it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Plugin hosts that load the `.asi` files beside them themselves.
const ASI_HOSTS: &[&str] = &["vicehook.dll"];

/// What happened to one mod file in [`load_folders`].
#[derive(Debug, PartialEq, Eq)]
enum ModEvent {
    /// Loaded.
    Loaded(PathBuf),
    /// `LoadLibraryW` failed with this Windows error.
    Failed(PathBuf, u32),
    /// An `.asi` beside a plugin host that loaded: the host loads it. Loaded
    /// here as well, it would run twice, or fail with error 126 when it sorts
    /// before the host DLL it imports.
    LeftToHost { asi: PathBuf, host: PathBuf },
}

#[cfg(windows)]
fn load_library(path: &Path) -> Result<(), u32> {
    use std::os::windows::ffi::OsStrExt;
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
        fn LoadLibraryExW(name: *const u16, file: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
        fn GetLastError() -> u32;
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if path.is_absolute() {
        for ch in &mut wide {
            if *ch == b'/' as u16 {
                *ch = b'\\' as u16;
            }
        }
    }
    wide.push(0);
    // SAFETY: a NUL-terminated UTF-16 path; altered search path resolves sibling DLLs (such as vise_core.dll) beside an absolute module path.
    let handle = unsafe {
        if path.is_absolute() {
            LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH)
        } else {
            LoadLibraryW(wide.as_ptr())
        }
    };
    if handle.is_null() {
        // SAFETY: plain query of this thread's last error.
        Err(unsafe { GetLastError() })
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn load_library(_path: &Path) -> Result<(), u32> {
    Err(0)
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Loads the mods of `folders` (each one's `.dll` and `.asi` files, the
/// folders in search order) with `load`, by file name within a folder, a file
/// name already seen in an earlier folder skipped, and tells `event` what
/// happened to each. In a folder with a plugin host, the `.asi` files wait
/// for the host's result: left to the host once it has loaded, else loaded
/// after it, as without a host.
fn load_folders(folders: Vec<Vec<PathBuf>>, mut load: impl FnMut(&Path) -> Result<(), u32>, mut event: impl FnMut(ModEvent)) {
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let mut seen: HashSet<String> = HashSet::new();
    let mut load_one = |path: PathBuf, event: &mut dyn FnMut(ModEvent)| -> bool {
        match load(&path) {
            Ok(()) => {
                event(ModEvent::Loaded(path));
                true
            }
            Err(code) => {
                event(ModEvent::Failed(path, code));
                false
            }
        }
    };
    for mut files in folders {
        files.sort();
        let host = files
            .iter()
            .find(|p| lower(p).is_some_and(|n| ASI_HOSTS.contains(&n.as_str()) && !seen.contains(&n)))
            .cloned();
        let mut waiting: Vec<PathBuf> = Vec::new();
        let mut host_loaded = false;
        for path in files {
            let Some(name) = lower(&path) else { continue };
            if !seen.insert(name) {
                continue;
            }
            if host.is_some() && has_ext(&path, "asi") {
                waiting.push(path);
            } else if host.as_ref() == Some(&path) {
                host_loaded = load_one(path, &mut event);
            } else {
                load_one(path, &mut event);
            }
        }
        for asi in waiting {
            match &host {
                Some(host) if host_loaded => event(ModEvent::LeftToHost { asi, host: host.clone() }),
                _ => {
                    load_one(asi, &mut event);
                }
            }
        }
    }
}

fn enabled(key: &str) -> bool {
    std::env::var(key).is_ok_and(|v| v.trim() == "1")
}

fn folder(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn beside_program(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(name))
}

/// Only publish a target after the image and every required patch agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UltrawideTarget {
    pub output: (u32, u32),
    pub ui: (u32, u32),
}

static TARGET: std::sync::OnceLock<UltrawideTarget> = std::sync::OnceLock::new();

pub(crate) fn ultrawide_target() -> Option<UltrawideTarget> {
    TARGET.get().copied()
}

/// The optional map hooks can use a separate UI plane on Series X once
/// the host has successfully sized both back-buffer sets.
static UI_PLANE: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();

pub(crate) fn approve_ui_plane(ui: (u32, u32)) {
    let small = std::env::var("LARP_CONSOLE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("series-s"));
    if !small && larp_ultrawide::enable_ui_plane() {
        let _ = UI_PLANE.set(ui);
    }
}

pub(crate) fn approved_ui_plane() -> Option<(u32, u32)> {
    UI_PLANE.get().copied()
}

#[derive(Debug, PartialEq, Eq)]
enum ResolutionPath {
    Title,
    Preset((u32, u32)),
    Ini,
}

fn resolution_path(requested: Option<(u32, u32)>, toggled: bool) -> ResolutionPath {
    match requested {
        Some((w, h)) if larp_game::settings::title_lists(w, h) => ResolutionPath::Title,
        Some(size) => ResolutionPath::Preset(size),
        None if toggled => ResolutionPath::Ini,
        None => ResolutionPath::Title,
    }
}

/// # Safety
/// The native program has passed the build check and no title code is running.
pub(crate) unsafe fn start_ultrawide(game_dir: &Path, info: &larp_pe::ImageInfo) -> Option<larp_ultrawide::Started> {
    let requested = std::env::var("LARP_RESOLUTION").ok().and_then(|v| larp_game::settings::output_choice(&v));
    let custom = match resolution_path(requested, enabled("LARP_ULTRAWIDE")) {
        ResolutionPath::Title => return None,
        ResolutionPath::Preset(size) => Some(size),
        ResolutionPath::Ini => None,
    };
    let dir = folder("VODKA_NATIVE_ULTRAWIDE_DIR").or_else(|| beside_program("ultrawide"))?;
    // SAFETY: the hash was checked in start, and info describes the original sections.
    let started = unsafe {
        larp_ultrawide::start_native_at(dir, game_dir.to_owned(), custom, crate::system::window::first_screen, (info.timestamp, info.size_of_image))
    };
    tracing::info!(resolution = ?started.res, patching = started.patching, "VI-Ultrawide by outcome");
    Some(started)
}

pub(crate) fn settle_ultrawide(started: larp_ultrawide::Started) {
    if larp_ultrawide::settle() && started.patching && let Some(output) = started.res {
        let _ = TARGET.set(UltrawideTarget { output, ui: started.ui.unwrap_or(output) });
    } else if started.res.is_some() {
        eprintln!("VI-Ultrawide could not apply the requested resolution. Using a listed size.");
    }
}

fn report(event: ModEvent) {
    match event {
        ModEvent::Loaded(dll) => {
            let name = file_stem(&dll);
            tracing::info!(mod_name = %name, path = %dll.display(), "mod loaded");
            eprintln!("Mod {name} loaded ({}).", dll.display());
        }
        ModEvent::Failed(dll, code) => {
            let name = file_stem(&dll);
            tracing::warn!(mod_name = %name, path = %dll.display(), error = code, "mod failed to load");
            eprintln!("Mod {name} did not load (Windows error {code}): running without it.");
        }
        ModEvent::LeftToHost { asi, host } => {
            let name = file_stem(&asi);
            let host_file = host.file_name().unwrap_or_default().to_string_lossy();
            tracing::info!(mod_name = %name, path = %asi.display(), host = %host.display(), "mod left to its plugin host");
            eprintln!("Mod {name}: left to {host_file}, which loads the .asi files beside it.");
        }
    }
}

/// A nonempty exclusive override also excludes the installation's VISE adapter.
pub fn load_mods() {
    if enabled("LARP_NO_MODS") {
        tracing::info!("mods: off (LARP_NO_MODS=1)");
        return;
    }
    let custom = folder("LARP_MODS_DIR");
    let only = custom.is_some() && enabled("LARP_MODS_DIR_ONLY");
    let install = folder("VODKA_NATIVE_INSTALL_DIR").filter(|_| !only);
    let dirs = [custom, install.as_ref().map(|d| d.join("mods")), beside_program("mods").filter(|_| !only)];
    let mut seen = HashSet::new();
    let mut folders: Vec<Vec<PathBuf>> = dirs.into_iter().flatten()
        .filter(|dir| {
            let Ok(canon) = dir.canonicalize() else { return false };
            seen.insert(canon.to_string_lossy().to_lowercase())
        })
        .filter_map(|dir| std::fs::read_dir(&dir).ok())
        .map(|entries| {
            entries.flatten().map(|e| e.path())
                .filter(|p| p.is_file() && (has_ext(p, "dll") || has_ext(p, "asi")))
                .collect()
        })
        .collect();
    // The launcher verifies this specific adapter. It owns package discovery
    // beside its scripts folder, including disabled items and vise.ini.
    if let Some(root) = install && enabled("VODKA_NATIVE_VISE") && !enabled("VISE_XINPUT_NO_BOOTSTRAP") {
        folders.push(vec![root.join("xinput1_4.dll")]);
    }
    load_folders(folders, load_library, report);
}

#[cfg(test)]
mod tests {
    use super::{ModEvent, load_folders};
    use std::path::PathBuf;

    #[test]
    fn presets_take_precedence_over_the_ini_and_fit_the_native_pools() {
        use super::{ResolutionPath::*, resolution_path};
        use larp_game::settings::{SETTINGS, size_of, title_lists};
        let resolution = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        for toggled in [false, true] {
            for choice in resolution.choices {
                let (w, h) = size_of(choice.value);
                let expected = if title_lists(w, h) { Title } else { Preset((w, h)) };
                assert_eq!(resolution_path(Some((w, h)), toggled), expected);
                assert!(larp_ultrawide::host_covers_size((w, h)));
            }
        }
        assert_eq!(resolution_path(None, false), Title);
        assert_eq!(resolution_path(None, true), Ini);
    }

    #[cfg(all(windows, target_pointer_width = "64"))]
    #[test]
    fn win64_mod_loading() {
        use std::{env, fs, process::Command};
        const CHILD: &str = "mod-fixture.exe";
        let exe = env::current_exe().unwrap();
        if exe.ends_with(CHILD) {
            super::load_mods();
            // With one test thread, libtest leaves the test name on the current line.
            println!();
            // DllMain sets each module's name to its actual loaded path.
            for file in ["first.dll", "ViceHook.dll", "plugin.asi", "installed.dll", "local.dll", "xinput1_4.dll"] {
                if let Some(path) = env::var_os(file) {
                    let path = PathBuf::from(path);
                    let dir = path.parent().unwrap().file_name().unwrap();
                    println!("attached {file} in {}", dir.to_string_lossy());
                }
            }
            return;
        }

        // A private copy gives each child a real executable-side mods folder.
        // No environment mutation or loaded libraries survive the child.
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = env::temp_dir().join(format!("native-mods-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let _cleanup = Temp(dir.clone());
        for name in ["custom", "install/mods", "generation/mods"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        let child = dir.join("generation").join(CHILD);
        fs::copy(exe, &child).unwrap();
        let dll = dir.join("fixture.dll");
        let source = dir.join("fixture.rs");
        fs::write(&source, r#"
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetModuleFileNameW(module: usize, path: *mut u16, size: u32) -> u32;
                fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
            }
            #[unsafe(no_mangle)]
            unsafe extern "system" fn DllMain(module: usize, reason: u32, _: usize) -> i32 {
                if reason == 1 {
                    let mut path = [0u16; 1024];
                    let len = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), 1024) } as usize;
                    if len == 0 || len >= path.len() { return 0; }
                    let name = path[..len].iter().rposition(|&c| c == 92).map_or(0, |i| i + 1);
                    return unsafe { SetEnvironmentVariableW(path[name..].as_ptr(), path.as_ptr()) };
                }
                1
            }
        "#).unwrap();
        let built = Command::new("rustc").args(["--edition=2024", "--crate-type", "cdylib", "-Dwarnings"])
            .arg(source).arg("-o").arg(&dll).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        for file in ["custom/first.dll", "custom/ViceHook.dll", "custom/plugin.asi", "install/mods/FIRST.DLL",
            "install/mods/installed.dll", "install/xinput1_4.dll", "generation/mods/local.dll"] {
            fs::copy(&dll, dir.join(file)).unwrap();
        }
        let run = |only: bool, off: bool, custom: bool| {
            let result = Command::new(&child)
                .args(["--exact", "mods::tests::win64_mod_loading", "--nocapture"])
                .env("LARP_MODS_DIR", if custom { dir.join("custom") } else { PathBuf::new() })
                .env("LARP_MODS_DIR_ONLY", if only { "1" } else { "0" })
                .env("LARP_NO_MODS", if off { "1" } else { "0" })
                .env("VODKA_NATIVE_INSTALL_DIR", dir.join("install"))
                .env("VODKA_NATIVE_VISE", "1")
                .env_remove("VISE_XINPUT_NO_BOOTSTRAP")
                .output().unwrap();
            let log = String::from_utf8_lossy(&result.stderr);
            let out = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success() && out.contains("1 passed"), "{out} {log}");
            (out.lines().filter(|l| l.starts_with("attached ")).collect::<Vec<_>>().join("\n"), log.into_owned())
        };
        let (loaded, log) = run(false, false, true);
        assert!(log.contains("Mod first loaded (") && log.contains("Mod plugin: left to ViceHook.dll") && !log.contains(r"\\?\"), "{log}");
        let hosted = "attached first.dll in custom\nattached ViceHook.dll in custom";
        let defaults = "attached installed.dll in mods\nattached local.dll in mods\nattached xinput1_4.dll in install";
        assert_eq!(loaded, format!("{hosted}\n{defaults}"));
        assert_eq!(run(true, false, true).0, hosted);
        assert_eq!(run(false, true, true).0, "");
        assert_eq!(run(true, false, false).0, format!("attached first.dll in mods\n{defaults}"));
        fs::write(dir.join("custom/ViceHook.dll"), b"invalid DLL").unwrap();
        let (loaded, log) = run(true, false, true);
        assert!(log.contains("Mod ViceHook did not load (Windows error") && log.contains("Mod plugin loaded ("), "{log}");
        assert_eq!(loaded, "attached first.dll in custom\nattached plugin.asi in custom");
    }

    fn run(folders: Vec<Vec<&str>>, fail: &[&str]) -> Vec<ModEvent> {
        let folders = folders.into_iter().map(|f| f.into_iter().map(PathBuf::from).collect()).collect();
        let mut events = Vec::new();
        load_folders(
            folders,
            |p| if fail.iter().any(|f| p.ends_with(f)) { Err(126) } else { Ok(()) },
            |e| events.push(e),
        );
        events
    }

    #[test]
    fn loads_dlls_and_asis_and_skips_duplicate_names() {
        let events = run(vec![vec!["a/menu.dll", "a/trainer.asi"], vec!["b/MENU.dll", "b/other.dll"]], &[]);
        assert_eq!(
            events,
            vec![
                ModEvent::Loaded("a/menu.dll".into()),
                ModEvent::Loaded("a/trainer.asi".into()),
                ModEvent::Loaded("b/other.dll".into()),
            ]
        );
    }

    #[test]
    fn asis_beside_vicehook_are_left_to_it_unless_it_fails() {
        let events = run(vec![vec!["m/x.asi", "m/ViceHook.dll"]], &[]);
        assert_eq!(
            events,
            vec![
                ModEvent::Loaded("m/ViceHook.dll".into()),
                ModEvent::LeftToHost { asi: "m/x.asi".into(), host: "m/ViceHook.dll".into() },
            ]
        );
        let events = run(vec![vec!["m/x.asi", "m/ViceHook.dll"]], &["ViceHook.dll"]);
        assert_eq!(
            events,
            vec![ModEvent::Failed("m/ViceHook.dll".into(), 126), ModEvent::Loaded("m/x.asi".into())]
        );
    }
}
