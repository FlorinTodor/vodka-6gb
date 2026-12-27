// VODKA Continued, 2026-12-27. Port the live performance advisor from main (f71bf6b6).
// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Carry the saved shader progress choice from main (8c65543e).
// VODKA Continued, 2026-12-27. Port the desktop controller-only switch (main 91e3fde5).
use super::*;
use crate::native_shortcuts::{Channel, Defaults, KEYS, UNSET};
use crate::settings;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::Threading::{CreateEventW, SetEvent},
    },
    core::{GUID, HSTRING},
};

// A manual-reset event keeps Stop pending through an in-game restart.
// No process enumeration, PID reuse or forced termination of the save writer.
fn stop_event() -> Result<(String, OwnedHandle)> {
    let id = format!("{:032x}", GUID::new()?.to_u128());
    let name = HSTRING::from(format!(r"Local\VodkaNativeStop-{id}"));
    // SAFETY: the name lives through the call and we own the returned handle.
    let handle = unsafe { CreateEventW(None, true, false, &name)? };
    Ok((id, unsafe { OwnedHandle::from_raw_handle(handle.0) }))
}

pub(super) fn signal(event: &OwnedHandle) -> Result<()> {
    // SAFETY: the runner keeps this handle open for the whole call.
    unsafe { SetEvent(HANDLE(event.as_raw_handle()))? };
    Ok(())
}

// Freeze the active profile at launch. The desktop may save other edits
// while the helper is starting. Never forward custom environment or paths.
fn play_command(helper: &Path, config: &Config, id: &str, base: &Path) -> Result<Command> {
    let launch = &config.launch;
    let mut cmd = crate::platform::command(helper);
    cmd.arg("play")
        .arg(&config.paths.game_dir)
        .args(["--desktop-stop", id]);
    if launch.resolution != DEFAULT {
        cmd.arg("--resolution").arg(&launch.resolution);
    }
    for (arg, value) in [
        ("--card-budget", launch.card_budget),
        ("--stream-budget", launch.stream_budget),
        ("--dstorage-cache-gb", launch.dstorage_cache_gb),
    ] {
        if let Some(value) = value {
            cmd.arg(arg).arg(value.to_string());
        }
    }
    if launch.gpu_crash_diagnostics {
        cmd.args(["--dred", "full"]);
    }
    let paths = &config.paths;
    let bindings =
        crate::bindings::resolve_path(&paths.bindings, &paths.game_dir, &paths.data_dir, base);
    if let Some(style) = crate::bindings::controller_prompts(&bindings)? {
        cmd.arg(format!("--controller-only={style}"));
    }
    Ok(cmd)
}

fn emit_native(app: &AppHandle, status: &Status) {
    let mut payload = serde_json::json!(status);
    payload["native"] = true.into();
    let _ = app.emit("process-status", payload);
}

// The active profile is already saved under the settings gate. Read only
// its title settings, never inactive profiles, arbitrary variables or an
// alternative native data directory. No file is created for missing settings.
fn profile_defaults(data: &Path) -> Defaults {
    if !data.is_absolute() {
        return Defaults::default();
    }
    let Ok(values) = settings::load(data) else {
        return Defaults::default();
    };
    let choice = |key: &str, inherit: bool, unit: f64| {
        let def = settings::SETTINGS.iter().find(|def| def.key == key)?;
        let value = values
            .get(key)
            .map(String::as_str)
            .or_else(|| if inherit { def.layer_default() } else { None })?;
        Some((def.choices[def.choice_index(value)?].value * unit).round() as u8)
    };
    Defaults {
        hide_pipeline_banner: false,
        keys: KEYS.map(|key| choice(key, false, 1.0).unwrap_or(UNSET)),
        mode: choice("perf_overlay", false, 1.0).unwrap_or(UNSET),
        alerts: choice("perf_alerts", false, 1.0).unwrap_or(UNSET),
        position: choice("panel_position", true, 1.0).unwrap_or(UNSET),
        opacity: choice("overlay_opacity", true, 100.0).unwrap_or(UNSET),
        scale: choice("panel_scale", true, 100.0).unwrap_or(UNSET),
    }
}

// This is a launch setting, independent of a missing or unreadable title INI.
fn launch_defaults(saved: &Config) -> Defaults {
    Defaults {
        hide_pipeline_banner: saved.launch.hide_pipeline_banner,
        ..profile_defaults(&saved.paths.data_dir)
    }
}

fn menu_label(vk: u8) -> Option<String> {
    let def = settings::SETTINGS
        .iter()
        .find(|def| def.key == "menu_key")?;
    let choice = def.choices.iter().find(|c| c.value == f64::from(vk))?;
    Some(choice.text.to_ascii_uppercase())
}

impl Runner {
    pub fn native_menu_key(&self) -> Option<String> {
        let active = self.active.lock().unwrap();
        let bytes = active.native_shortcuts.as_ref()?.read().ok()?;
        menu_label(bytes[3])
    }

    pub fn start_native(&self, app: AppHandle, base: &Path, config: Config) -> Result<()> {
        // The separate play button must respect the same startup limits as Renderer.
        let hardware = crate::hardware::detect();
        if let Some(why) = super::hosted::refused(&hardware.arch, &hardware.os) {
            anyhow::bail!(why);
        }
        let operation = self.reserve(Kind::Play)?;
        let launcher = crate::shortcut::launcher_path(&app)?;
        let root = launcher.parent().context("Missing launcher folder")?;
        let mut installation = crate::instance::lock_runner(&app, root, &launcher)?;
        let helper = crate::native_helper(&launcher).context("Missing native package")?;
        let saved = Config::read_saved(base)?.context("Save the active profile first")?;
        ensure!(
            saved.active_profile == config.active_profile
                && saved.paths.game_dir == config.paths.game_dir
                && saved.paths.data_dir == config.paths.data_dir
                && saved.paths.bindings == config.paths.bindings
                && saved.launch == config.launch,
            "Save the active profile before native play"
        );
        config::validate_path("gameDir", &saved.paths.game_dir)?;
        let (id, stop) = stop_event()?;
        let shortcuts = Channel::connect(&id, Some(launch_defaults(&saved))).ok();
        let mut cmd = play_command(&helper, &saved, &id, base)?;
        cmd.current_dir(helper.parent().unwrap())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        {
            let mut active = self.active.lock().unwrap();
            ensure!(!active.cancelled, Cancelled);
            active.native_stop = Some(stop);
            active.native_shortcuts = shortcuts;
        }
        let child = installation.spawn(cmd)?;
        let mut status = Status::starting(Kind::Play);
        emit_native(&app, &status);
        tauri::async_runtime::spawn_blocking(move || {
            let result = child.wait_with_output();
            if result.is_ok() {
                installation.reaped();
            }
            drop(installation);
            status.failed = !matches!(&result, Ok(output) if output.status.success());
            let message = match result {
                Ok(output) if output.stderr.starts_with(b"Unsupported native resolution.") => {
                    "resolution"
                }
                _ => "",
            };
            operation.finish(status, message.into(), |event| emit_native(&app, event));
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_shortcuts_follow_the_saved_profile_without_writing_it() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = settings::path(dir);
        let usual = Defaults {
            position: 0,
            opacity: 80,
            scale: 100,
            ..Defaults::default()
        };
        assert_eq!(profile_defaults(Path::new("relative")), Defaults::default());
        assert_eq!(profile_defaults(dir), usual);
        assert!(!path.parent().unwrap().exists());
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        let ini =
            "menu_key = F2\npanel_key = PgUp\nfirst_person_key = Disabled\nperf_overlay = Simple\n";
        std::fs::write(&path, ini).unwrap();
        assert_eq!(
            profile_defaults(dir),
            Defaults {
                keys: [0x71, 0x21, 0],
                mode: 1,
                ..usual
            }
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ini);
        std::fs::write(
            &path,
            "menu_key = F5\npanel_key = f10\nfirst_person_key = default\n",
        )
        .unwrap();
        assert_eq!(profile_defaults(dir), usual);
        for (mode, expected) in [
            ("off", 0),
            ("full", 2),
            ("default", UNSET),
            ("broken", UNSET),
        ] {
            std::fs::write(&path, format!("perf_overlay = {mode}\n")).unwrap();
            assert_eq!(
                profile_defaults(dir),
                Defaults {
                    mode: expected,
                    ..usual
                }
            );
        }
        for (value, expected) in [
            ("off", 0),
            ("auto", 1),
            ("always", 2),
            ("default", UNSET),
            ("oops", UNSET),
        ] {
            let text = format!("perf_alerts = {value}\n");
            std::fs::write(&path, &text).unwrap();
            assert_eq!(
                profile_defaults(dir),
                Defaults {
                    alerts: expected,
                    ..usual
                }
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
        let appearance = "panel_position=bottom-center\npanel_scale=125%\noverlay_opacity=55%\n";
        std::fs::write(&path, appearance).unwrap();
        assert_eq!(
            profile_defaults(dir),
            Defaults {
                position: 5,
                opacity: 55,
                scale: 125,
                ..Defaults::default()
            }
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), appearance);
        std::fs::write(
            &path,
            "panel_position=middle\npanel_scale=90%\noverlay_opacity=2%\n",
        )
        .unwrap();
        assert_eq!(profile_defaults(dir), usual);
        for key in [0, 0x74, 0x78, UNSET] {
            assert_eq!(menu_label(key), None);
        }
        for (key, label) in [
            (0x70, "F1"),
            (0x71, "F2"),
            (0x72, "F3"),
            (0x73, "F4"),
            (0x79, "F10"),
        ] {
            assert_eq!(menu_label(key).as_deref(), Some(label));
        }
    }

    #[test]
    fn shader_progress_uses_the_active_launch_even_without_title_settings() {
        let mut saved = Config::default();
        saved.paths.data_dir = "relative".into();
        assert!(!launch_defaults(&saved).hide_pipeline_banner);
        saved.launch.hide_pipeline_banner = true;
        let frozen = launch_defaults(&saved);
        saved.launch.hide_pipeline_banner = false;
        assert!(frozen.hide_pipeline_banner);
        assert!(!launch_defaults(&saved).hide_pipeline_banner);
        assert_eq!(frozen.alerts, UNSET);
    }

    #[test]
    fn native_play_only_forwards_the_saved_controller_choice() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let mut c = Config::default();
        c.paths.game_dir = base.join("game");
        c.paths.data_dir = base.join("data");
        c.paths.bindings = base.join("custom.ini");
        for path in [&c.paths.game_dir, &c.paths.data_dir] {
            std::fs::create_dir(path).unwrap();
        }
        let game = c.paths.game_dir.join("bindings.ini");
        let data = c.paths.data_dir.join("bindings.ini");
        let options = || {
            play_command(Path::new("helper"), &c, "id", base)
                .unwrap()
                .get_args()
                .skip(4)
                .map(|s| s.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert!(options().is_empty());
        assert!(!game.exists() && !data.exists() && !c.paths.bindings.exists());
        std::fs::write(&data, "Enabled=0\nPrompts=PS").unwrap();
        assert_eq!(options(), ["--controller-only=playstation"]);
        std::fs::write(&game, "Enabled=off\nPrompts=keyboard").unwrap();
        assert_eq!(options(), ["--controller-only=auto"]);
        let custom = "\u{FEFF}Enabled=1\nENABLED=No # disabled\nbroken\nPrompts=ps\nPrompts=XBOX";
        std::fs::write(&c.paths.bindings, custom).unwrap();
        assert_eq!(options(), ["--controller-only=xbox"]);
        assert_eq!(std::fs::read_to_string(&c.paths.bindings).unwrap(), custom);
        std::fs::write(&c.paths.bindings, "Enabled=0\nEnabled=yes").unwrap();
        assert!(options().is_empty());
        std::fs::write(&c.paths.bindings, "Enabled=false").unwrap();
        assert_eq!(options(), ["--controller-only=auto"]);
        c.paths.bindings = base.join("wrong.txt");
        std::fs::write(&c.paths.bindings, "Enabled=0").unwrap();
        assert!(play_command(Path::new("helper"), &c, "id", base).is_err());
    }

    #[test]
    fn desktop_play_freezes_only_supported_options() {
        let mut config = Config::default();
        let dir = tempfile::tempdir().unwrap();
        config.paths.game_dir = dir.path().join("Test Folder");
        config.paths.data_dir = dir.path().join("data");
        let args = |c: &Config| {
            play_command(Path::new("helper"), c, "id", Path::new(""))
                .unwrap()
                .get_args()
                .map(|v| v.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            args(&config),
            [
                "play",
                config.paths.game_dir.to_str().unwrap(),
                "--desktop-stop",
                "id"
            ]
        );
        config.launch.resolution = "1920x1080".into();
        config.launch.card_budget = Some(6144);
        config.launch.stream_budget = Some(2048);
        config.launch.dstorage_cache_gb = Some(0);
        config.launch.gpu_crash_diagnostics = true;
        assert_eq!(
            &args(&config)[4..],
            [
                "--resolution",
                "1920x1080",
                "--card-budget",
                "6144",
                "--stream-budget",
                "2048",
                "--dstorage-cache-gb",
                "0",
                "--dred",
                "full"
            ]
        );
    }

    #[test]
    fn stop_remains_set_for_replacement_and_isolated_from_next_run() {
        use windows::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
        };
        let (id, first) = stop_event().unwrap();
        let (_, second) = stop_event().unwrap();
        let name = HSTRING::from(format!(r"Local\VodkaNativeStop-{id}"));
        signal(&first).unwrap();
        // SAFETY: both handles are live and each owned handle closes once.
        unsafe {
            let reopened = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &name).unwrap();
            let replacement = OwnedHandle::from_raw_handle(reopened.0);
            for _ in 0..2 {
                assert_eq!(
                    WaitForSingleObject(HANDLE(replacement.as_raw_handle()), 0),
                    WAIT_OBJECT_0
                );
            }
            assert_eq!(
                WaitForSingleObject(HANDLE(second.as_raw_handle()), 0),
                WAIT_TIMEOUT
            );
        }
    }
}
