// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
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
fn play_command(helper: &Path, config: &Config, id: &str) -> Command {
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
    cmd
}

fn emit_native(app: &AppHandle, status: &Status) {
    let mut payload = serde_json::json!(status);
    payload["native"] = true.into();
    let _ = app.emit("process-status", payload);
}

impl Runner {
    pub fn start_native(&self, app: AppHandle, base: &Path, config: Config) -> Result<()> {
        let operation = self.reserve(Kind::Play)?;
        let launcher = crate::shortcut::launcher_path(&app)?;
        let root = launcher.parent().context("Missing launcher folder")?;
        let mut installation = crate::instance::lock_runner(&app, root, &launcher)?;
        let helper = crate::native_helper(&launcher).context("Missing native package")?;
        let saved = Config::read_saved(base)?.context("Save the active profile first")?;
        ensure!(
            saved.active_profile == config.active_profile
                && saved.paths.game_dir == config.paths.game_dir
                && saved.launch == config.launch,
            "Save the active profile before native play"
        );
        config::validate_path("gameDir", &saved.paths.game_dir)?;
        let (id, stop) = stop_event()?;
        let mut cmd = play_command(&helper, &saved, &id);
        cmd.current_dir(helper.parent().unwrap())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        {
            let mut active = self.active.lock().unwrap();
            ensure!(!active.cancelled, Cancelled);
            active.native_stop = Some(stop);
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
    fn desktop_play_freezes_only_supported_options() {
        let mut config = Config::default();
        config.paths.game_dir = "D:/Test Folder".into();
        let args = |c: &Config| {
            play_command(Path::new("helper"), c, "id")
                .get_args()
                .map(|v| v.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            args(&config),
            ["play", "D:/Test Folder", "--desktop-stop", "id"]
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
