//! The native renderer (`native/` in the repository): another program that draws
//! from the game's own data instead of what the console version records. It
//! understands the same settings, saves and `LARP_*` variables, so its command
//! is the normal one with another program. `vodka-native.exe --hosted` prepares
//! what is missing by itself and ends everything it started with itself.
use super::*;

pub(crate) const FOLDER: &str = "native";
pub(crate) const EXE: &str = "vodka-native.exe";

/// Whether this run is one of the native renderer's. NVIDIA's profile belongs to
/// the normal runtime.
pub(super) fn chosen(config: &Config, kind: Kind) -> bool {
    config.launch.renderer == "native" && matches!(kind, Kind::Play | Kind::Shaders)
}

pub(super) fn command(normal: &Command, config: &Config, root: &Path, kind: Kind) -> Result<Command> {
    let nvidia = crate::hardware::detect().vendor_id == Some(0x10de);
    let mut child = command_for(&root.join(FOLDER).join(EXE), normal, config, root, kind, nvidia);
    if kind == Kind::Play {
        // The normal runner receives the VRAM cap in argv, outside the copied environment.
        if let Some(mb) = config.launch.card_budget {
            child.arg("--card-budget").arg(mb.to_string());
        }
        // Match the bindings selected by the desktop command, including its fallback directory.
        if let Some(file) = normal.get_envs()
            .find(|(key, _)| key.eq_ignore_ascii_case("LARP_MNK_BINDINGS"))
            .and_then(|(_, value)| value)
            && let Some(style) = crate::bindings::controller_prompts(Path::new(file))?
        {
            child.arg(format!("--controller-only={style}"));
        }
        if config.launch.gpu_crash_diagnostics {
            child.args(["--dred", "full"]);
        }
    }
    Ok(child)
}

/// Why this PC cannot run it, as far as the launcher knows (`nativeBlocked` in `controls.ts` says the same).
/// The renderer itself checks the card before it prepares anything.
pub(super) fn refused(arch: &str, os: &str) -> Option<&'static str> {
    if arch == "rdna2" {
        return Some("Native does not work on Radeon RX 6000 cards yet. The game crashes right after it starts.");
    }
    let build: u32 = os.split("10.0.").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    (build < 26100).then_some("Native needs Windows 11 24H2 or newer.")
}

/// Fetches the native renderer if an update by an older launcher left it out.
pub(super) fn ensure_there(root: &Path, fetch: impl FnOnce() -> Result<()>) -> Result<()> {
    if root.join(FOLDER).join(EXE).is_file() {
        return Ok(());
    }
    fetch().context(
        "The native renderer is missing next to vodka-continued.exe. Extract the complete vodka-continued-win64.zip again or choose Normal under Settings → Graphics → Renderer.",
    )
}

fn command_for(exe: &Path, normal: &Command, config: &Config, root: &Path, kind: Kind, nvidia: bool) -> Command {
    let mut child = crate::platform::command(exe);
    child
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in normal.get_envs() {
        match value {
            Some(value) => child.env(key, value),
            None => child.env_remove(key),
        };
    }
    let launch = &config.launch;
    // The normal runtime takes these two as arguments.
    child.env("LARP_CONSOLE", &launch.console);
    if let Some(mb) = launch.stream_budget {
        child.env("LARP_STREAM_BUDGET_MB", mb.to_string());
    }
    child.env("VODKA_NATIVE_ROOT", config.paths.cache_dir.join(FOLDER));
    child
        .arg(if kind == Kind::Play { "play" } else { "prepare" })
        .arg(&config.paths.game_dir)
        .arg("--hosted");
    if nvidia {
        child.arg("--nvidia");
    }
    child
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(folder: &Path) -> Config {
        let game = folder.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(config::GAME_EXE), b"exe").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: folder.join("app").join("vodka-continued.exe"),
                data_dir: folder.join("data"),
                cache_dir: folder.join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };
        config.launch.renderer = "native".into();
        config.launch.console = "series-x".into();
        config.launch.stream_budget = Some(4096);
        config
    }

    #[test]
    fn the_native_renderer_gets_the_players_settings_and_its_own_folder() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(temp.path());
        let root = temp.path().join("app");
        let normal = prepare_command(&config, &root, Kind::Play).unwrap();
        let exe = root.join(FOLDER).join(EXE);
        for (kind, nvidia, args) in [(Kind::Play, true, "play"), (Kind::Shaders, false, "prepare")] {
            let child = command_for(&exe, &normal, &config, &root, kind, nvidia);
            assert_eq!(child.get_program(), exe);
            let mut want = vec![args.into(), config.paths.game_dir.clone().into_os_string(), "--hosted".into()];
            want.extend(nvidia.then(|| std::ffi::OsString::from("--nvidia")));
            assert_eq!(child.get_args().collect::<Vec<_>>(), want);
            let envs: std::collections::HashMap<_, _> = child.get_envs().collect();
            let has = |name: &str| envs[std::ffi::OsStr::new(name)].unwrap().to_owned();
            assert_eq!(has("LARP_CONSOLE"), "series-x");
            assert_eq!(has("LARP_STREAM_BUDGET_MB"), "4096");
            assert_eq!(Path::new(&has("LARP_DATA_DIR")), config.paths.data_dir);
            assert_eq!(Path::new(&has("VODKA_NATIVE_ROOT")), config.paths.cache_dir.join("native"));
        }
    }

    #[test]
    fn hosted_input_and_diagnostics_follow_play_only() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = config(temp.path());
        config.launch.gpu_crash_diagnostics = true;
        config.launch.card_budget = Some(6144);
        let file = temp.path().join("bindings.ini");
        fs::write(&file, "Enabled=0\nPrompts=ps").unwrap();
        let mut normal = Command::new("normal");
        normal.env("Larp_Mnk_Bindings", &file);
        for kind in [Kind::Play, Kind::Shaders] {
            let child = command(&normal, &config, temp.path(), kind).unwrap();
            assert_eq!(child.get_args().any(|a| a == "--controller-only=playstation"), kind == Kind::Play);
            assert_eq!(child.get_args().any(|a| a == "--dred"), kind == Kind::Play);
            let mut args = child.get_args();
            let budget = args.find(|a| *a == "--card-budget").and_then(|_| args.next());
            assert_eq!(budget, (kind == Kind::Play).then_some(std::ffi::OsStr::new("6144")));
            assert!(child.get_envs().any(|(k,v)| k == "LARP_STREAM_BUDGET_MB" && v == Some(std::ffi::OsStr::new("4096"))));
        }
    }

    #[test]
    fn cards_and_windows_versions_it_does_not_run_on_are_refused() {
        let new = "Windows 11 · 10.0.26300";
        for arch in ["turing", "ampere", "ada", "blackwell", "rdna3", "rdna4", "unknown"] {
            assert_eq!(refused(arch, new), None, "{arch}");
        }
        assert!(refused("rdna2", new).unwrap().contains("RX 6000"));
        for old in ["Windows 11 · 10.0.22631", "Windows 10 · 10.0.19045"] {
            assert!(refused("ada", old).unwrap().contains("24H2"), "{old}");
        }
        assert_eq!(refused("ada", "Windows 11 · 10.0.26100"), None);
        assert_eq!(refused("ada", "Windows 11"), None);
    }

    #[test]
    fn only_play_and_preparation_are_the_native_renderers() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = config(temp.path());
        assert!(chosen(&config, Kind::Play) && chosen(&config, Kind::Shaders) && !chosen(&config, Kind::Profile));
        let normal = Command::new("normal");
        let root = temp.path().join("app");
        let missing = ensure_there(&root, || anyhow::bail!("offline")).unwrap_err();
        assert!(format!("{missing:#}").contains("choose Normal") && format!("{missing:#}").ends_with("offline"));
        fs::create_dir_all(root.join(FOLDER)).unwrap();
        fs::write(root.join(FOLDER).join(EXE), b"exe").unwrap();
        ensure_there(&root, || unreachable!()).unwrap();
        command(&normal, &config, &root, Kind::Play).unwrap();
        config.launch.renderer = "normal".into();
        assert!(!chosen(&config, Kind::Play));
        config.launch.renderer = "vulkan".into();
        assert!(config.validate().is_err());
    }
}
