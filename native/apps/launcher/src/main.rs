// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Accept the DirectStorage texture cache limit for native play.
// VODKA Continued, 2026-12-27. Forward the original launcher's memory budgets to native play.
// VODKA Continued, 2026-12-26. Opt in to GPU crash diagnostics for one launch.
// VODKA Continued, 2026-12-26. Adapted ClemEsBot1's drive path fix for the runtime alone.
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/29fe57ff60d60de6b1627ae02db7b678573e9566
// VODKA Continued, 2026-12-26. Learned pipeline warmup inspired by Nyutt, Hustler PR 2 (GPL-3.0-or-later).
// https://git.gtahub.st/skodar/CoinTosser/pulls/2 at 5bf114b3874421cdaf37449dabb40c0758f8686b
// VODKA Continued, 2026-12-26. Remember the NVIDIA choice per prepared generation.
//! Opt-in Windows launcher. It never starts the default renderer or writes into the installation.
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PROGRAM: &str = "game_scarlett_master.exe";
const DEFAULT_DSTORAGE_GB: u64 = 15;
const USAGE: &str = "vodka-native plan|prepare|play <game folder> [--nvidia | --no-nvidia] [--resolution auto|1280x720|1664x936|1920x1080|2560x1440|3840x2160] [--fetch] [--allow-nvidia-profile] [--warmup-learned] [--dred faults|full] [--card-budget MB] [--stream-budget MB] [--dstorage-cache-gb GiB]\nUse --dstorage-cache-gb only with plan or play. Use 0 to bypass the texture disk cache.\nUse memory budgets only with plan or play. Each takes at least 512 MB.\nUse --dred only with plan or play. Full diagnostics can slow the game.\nOnly prepare --fetch may download Microsoft Direct3D and optional NVIDIA components.\nPrepare with --nvidia to remember NVIDIA support. Plan or play with --no-nvidia to skip it once.";
const TOOLS: [&str; 4] = [
    "hustler.exe",
    "hustler_game.dll",
    "shadermaker.exe",
    "packtool.exe",
];

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Plan,
    Prepare,
    Play,
}

struct Session {
    action: Action,
    bin: PathBuf,
    game: PathBuf,
    root: PathBuf,
    resolution: String,
    // Package selection is part of the preparation key. A one-run opt-out
    // must still validate every file in the prepared generation.
    nvidia: bool,
    skip_nvidia: bool,
    fetch: bool,
    profile: bool,
    warmup: bool,
    dred: Option<&'static str>,
    card_budget: Option<u64>,
    stream_budget: Option<u64>,
    dstorage_gb: u64,
}

// Match the desktop launcher's range and require a lossless conversion to bytes.
fn budget_mb(value: Option<&str>) -> Result<u64> {
    value
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&mb| (512..=(u64::MAX >> 20)).contains(&mb))
        .ok_or_else(|| {
            "Expected a memory budget in whole MB, at least 512 and small enough to fit in bytes."
                .into()
        })
}

fn child(exe: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(cwd);
    for (key, _) in env::vars_os() {
        if isolated(&key) {
            cmd.env_remove(key);
        }
    }
    cmd
}

fn isolated(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    ["LARP_", "HUSTLER_", "VODKA_NATIVE_"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .map_err(|err| format!("Cannot start {:?}: {err}", cmd.get_program()))?;
    if !status.success() {
        return Err(format!("{:?} exited with {status}", cmd.get_program()).into());
    }
    Ok(())
}

fn digest(paths: &[PathBuf], extra: &[u8]) -> Result<String> {
    let mut sum = blake3::Hasher::new();
    sum.update(extra);
    for path in paths {
        let mut file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
        let size = file.metadata()?.len();
        if size == 0 {
            return Err(format!("{} is empty", path.display()).into());
        }
        sum.update(&size.to_le_bytes());
        if io::copy(&mut file, &mut sum)? != size {
            return Err("File changed during validation".into());
        }
    }
    Ok(sum.finalize().to_hex().to_string())
}

fn lock(root: &Path) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("session.lock"))?;
    file.try_lock()
        .map_err(|e| format!("Another native session may be running ({e})"))?;
    Ok(file)
}

fn output_hash(dir: &Path) -> Result<String> {
    digest(
        &["larp.exe", "hustler_game.dll", "render.pack"].map(|f| dir.join(f)),
        b"vodka-native-v1",
    )
}

// Each preparation writes a new generation. This file is the only publication point.
fn publish(root: &Path, id: &str, key: &str, output: &str, nvidia: bool) -> Result<()> {
    let path = root.join("current.new");
    let choice = if nvidia { "nvidia\n" } else { "" };
    fs::write(&path, format!("{id}\n{key}\n{output}\n{choice}"))?;
    File::options().write(true).open(&path)?.sync_all()?;
    fs::rename(path, root.join("current"))?;
    Ok(())
}

struct Generation {
    dir: PathBuf,
    key: String,
    output: String,
    nvidia: bool,
}

impl Generation {
    // Read the choice and the hashes from the same atomic publication.
    // Earlier three-line records still require an explicit --nvidia.
    fn read(root: &Path) -> Result<Option<Self>> {
        let note = match fs::read_to_string(root.join("current")) {
            Ok(note) => note,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let invalid = "Invalid native generation. Run prepare again.";
        let mut lines = note.lines();
        let id = lines.next().ok_or(invalid)?;
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid.into());
        }
        let key = lines.next().ok_or(invalid)?.to_owned();
        let output = lines.next().ok_or(invalid)?.to_owned();
        let nvidia = match (lines.next(), lines.next()) {
            (None, None) => false,
            (Some("nvidia"), None) => true,
            _ => return Err(invalid.into()),
        };
        Ok(Some(Self {
            dir: root.join(id),
            key,
            output,
            nvidia,
        }))
    }

    fn selected(self, key: &str) -> Result<PathBuf> {
        if self.key != key {
            return Err("Native inputs or settings changed. Run prepare again. For NVIDIA support, use prepare --nvidia.".into());
        }
        if self.output != output_hash(&self.dir)? {
            return Err("Native files are incomplete or damaged. Run prepare again.".into());
        }
        Ok(self.dir)
    }
}

// The game's virtual drive expects ordinary Win32 paths. Keep the canonical
// path for preparation and only shorten a drive path that still resolves
// to exactly the same folder. UNC and volume prefixes have different rules.
fn runtime_game_dir(game: &Path, resolve: impl FnOnce(&Path) -> io::Result<PathBuf>) -> &Path {
    let Some(plain) = game.to_str().and_then(|s| s.strip_prefix(r"\\?\")) else {
        return game;
    };
    if matches!(plain.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
        && plain.encode_utf16().count() < 260
        && resolve(Path::new(plain)).is_ok_and(|p| p.as_os_str() == game.as_os_str())
    {
        return Path::new(plain);
    }
    game
}

impl Session {
    fn parse(args: &[String], bin: PathBuf, root: PathBuf) -> Result<Self> {
        let [action, game, options @ ..] = args else {
            return Err(USAGE.into());
        };
        let action = match action.as_str() {
            "plan" => Action::Plan,
            "prepare" => Action::Prepare,
            "play" => Action::Play,
            _ => return Err(USAGE.into()),
        };
        let mut resolution = None;
        let mut profile = false;
        let mut skip_nvidia = false;
        let mut warmup = false;
        let mut dred = None;
        let mut card_budget = None;
        let mut stream_budget = None;
        let mut dstorage_gb = None;
        let (mut nvidia, mut fetch) = (false, false);
        let mut args = options.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            match arg {
                "--fetch" if !fetch && action == Action::Prepare => fetch = true,
                "--warmup-learned" if !warmup && action != Action::Prepare => warmup = true,
                "--dstorage-cache-gb" if dstorage_gb.is_none() && action != Action::Prepare => {
                    let gb = args.next().and_then(|value| value.parse::<u64>().ok());
                    dstorage_gb = Some(gb.filter(|&gb| gb <= u64::MAX >> 30).ok_or(
                        "Expected a whole DirectStorage cache size in GiB from 0 to 17179869183.",
                    )?);
                }
                "--card-budget" if card_budget.is_none() && action != Action::Prepare => {
                    card_budget = Some(budget_mb(args.next())?);
                }
                "--stream-budget" if stream_budget.is_none() && action != Action::Prepare => {
                    stream_budget = Some(budget_mb(args.next())?);
                }
                "--dred" if dred.is_none() && action != Action::Prepare => {
                    dred = Some(match args.next() {
                        Some("faults") => "faults",
                        Some("full") => "1",
                        _ => return Err(USAGE.into()),
                    });
                }
                "--nvidia" if !nvidia && !skip_nvidia => nvidia = true,
                "--no-nvidia" if !nvidia && !skip_nvidia && action != Action::Prepare => {
                    skip_nvidia = true
                }
                "--allow-nvidia-profile" if !profile && action != Action::Prepare => profile = true,
                "--resolution" if resolution.is_none() => match args.next() {
                    Some(
                        value @ ("auto" | "1280x720" | "1664x936" | "1920x1080" | "2560x1440"
                        | "3840x2160"),
                    ) => resolution = Some(value),
                    _ => return Err(USAGE.into()),
                },
                _ => return Err(USAGE.into()),
            }
        }
        if (profile && !nvidia) || game.is_empty() || !root.is_absolute() || !bin.is_absolute() {
            return Err(USAGE.into());
        }
        let game = fs::canonicalize(game)?;
        Ok(Self {
            action,
            bin,
            root,
            game,
            resolution: resolution.unwrap_or("auto").into(),
            nvidia,
            skip_nvidia,
            profile,
            warmup,
            dred,
            card_budget,
            stream_budget,
            dstorage_gb: dstorage_gb.unwrap_or(DEFAULT_DSTORAGE_GB),
            fetch,
        })
    }

    fn packages(&self) -> &'static [&'static str] {
        if self.nvidia {
            &["direct3d", "nvidia"]
        } else {
            &["direct3d"]
        }
    }

    fn tool(&self, name: &str) -> Command {
        child(&self.bin.join(name), &self.root)
    }

    fn runtime(&self, dir: &Path, check: bool) -> Command {
        let mut cmd = child(&dir.join("larp.exe"), &self.root);
        let game = runtime_game_dir(&self.game, |p| fs::canonicalize(p));
        cmd.env("LARP_GAME_DIR", game)
            .env("LARP_DATA_DIR", self.root.join("data"))
            .env("LARP_CACHE_DIR", self.root.join("cache"))
            .env("LARP_NO_MODS", "1")
            .env(
                "LARP_DSTORAGE_CACHE_GB",
                if check {
                    DEFAULT_DSTORAGE_GB
                } else {
                    self.dstorage_gb
                }
                .to_string(),
            )
            .env("LARP_RESOLUTION", &self.resolution)
            .arg("-skipToIIS");
        if self.nvidia && !self.skip_nvidia {
            cmd.env("LARP_PC_DLSS", "1").env("LARP_PC_STREAMLINE", "1");
        }
        if self.warmup && !check {
            cmd.env("VODKA_NATIVE_WARMUP_LEARNED", "1");
        }
        if !check {
            for (key, budget) in [
                ("LARP_CARD_BUDGET_MB", self.card_budget),
                ("LARP_STREAM_BUDGET_MB", self.stream_budget),
            ] {
                if let Some(mb) = budget {
                    cmd.env(key, mb.to_string());
                }
            }
        }
        if let Some(mode) = self.dred.filter(|_| !check) {
            cmd.env("LARP_D3D12_DRED", mode);
        }
        if check {
            cmd.env("VODKA_NATIVE_VALIDATE", "1");
        } else if self.profile {
            cmd.env("VODKA_NATIVE_ALLOW_PROFILE", "1");
        }
        cmd
    }

    fn key(&self) -> Result<(String, String)> {
        let settings = self
            .tool("shadermaker.exe")
            .arg("settings")
            .arg(&self.game)
            .arg("render.pack")
            .output()?;
        if !settings.status.success() || settings.stdout.is_empty() {
            return Err(format!(
                "Cannot query graphics settings. {}",
                String::from_utf8_lossy(&settings.stderr)
            )
            .into());
        }
        let mut inputs = vec![self.game.join(PROGRAM), self.game.join("shaders.rpf")];
        inputs.extend(TOOLS.map(|name| self.bin.join(name)));
        // The adapter LUID identifies one device on this boot. Pass it to
        // every worker and game process, but key persistent files by settings.
        let text = std::str::from_utf8(&settings.stdout)?.trim();
        let (adapter, options) = text.split_once(' ').ok_or("Missing graphics adapter")?;
        if adapter.len() != 16
            || !adapter.bytes().all(|b| b.is_ascii_hexdigit())
            || options.is_empty()
        {
            return Err("Invalid graphics adapter or shader settings".into());
        }
        let mut extra = options.as_bytes().to_vec();
        extra.push(self.nvidia.into());
        Ok((digest(&inputs, &extra)?, adapter.to_owned()))
    }

    fn prepare(&self, key: &str, adapter: &str) -> Result<()> {
        let id = format!(
            "{:032x}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let dir = self.root.join(&id);
        fs::create_dir(&dir)?;
        let sdk = self.root.join("sdk");
        run(self
            .tool("hustler.exe")
            .arg("pc-program")
            .arg(self.game.join(PROGRAM))
            .arg(dir.join("larp.exe"))
            .arg("d137"))?;
        fs::copy(
            self.bin.join("hustler_game.dll"),
            dir.join("hustler_game.dll"),
        )?;
        for package in self.packages() {
            if self.fetch {
                run(self
                    .tool("shadermaker.exe")
                    .arg("fetch")
                    .arg(&sdk)
                    .arg(package))?;
            }
            run(self
                .tool("shadermaker.exe")
                .arg("stage")
                .arg(&sdk)
                .arg(&dir)
                .arg(package))
            .map_err(|e| format!("{e}. Install the pinned SDK files or use prepare --fetch."))?;
        }
        let pack = dir.join("render.pack");
        run(self
            .tool("shadermaker.exe")
            .env("VODKA_NATIVE_ADAPTER", adapter)
            .arg("make")
            .arg(&self.game)
            .arg(&pack)
            .arg("--cache")
            .arg(self.root.join("cache")))?;
        // created.bin includes speculative pipelines with no usable plain shader.
        // The native validator checks actual drawn.bin dependencies.
        run(self.tool("packtool.exe").arg("check").arg(&pack))?;
        run(self
            .runtime(&dir, true)
            .env("VODKA_NATIVE_ADAPTER", adapter))?;
        let (new_key, new_adapter) = self.key()?;
        if key != new_key || adapter != new_adapter {
            return Err("Inputs changed during preparation. Retry prepare.".into());
        }
        publish(&self.root, &id, key, &output_hash(&dir)?, self.nvidia)
    }

    fn execute(mut self) -> Result<()> {
        for path in [self.game.join(PROGRAM), self.game.join("shaders.rpf")]
            .into_iter()
            .chain(TOOLS.map(|f| self.bin.join(f)))
        {
            if !path.is_file() {
                return Err(format!("Missing {}", path.display()).into());
            }
        }
        let _held = if self.action == Action::Plan {
            None
        } else {
            fs::create_dir_all(&self.root)?;
            Some(lock(&self.root)?)
        };
        if self.action == Action::Prepare {
            let (key, adapter) = self.key()?;
            return self.prepare(&key, &adapter);
        }
        let current = Generation::read(&self.root)?;
        self.nvidia |= current.as_ref().is_some_and(|g| g.nvidia);
        if self.action == Action::Plan {
            if self.dstorage_gb == 0 {
                println!("DirectStorage texture disk cache: off");
            } else {
                println!(
                    "DirectStorage texture disk cache limit: {} GiB",
                    self.dstorage_gb
                );
            }
            if let Some(mb) = self.card_budget {
                println!("VRAM budget cap requested: {mb} MB");
            }
            if let Some(mb) = self.stream_budget {
                println!("Streaming target requested: {mb} MB");
            }
            if let Some(mode) = self.dred {
                let details = if mode == "1" { "full" } else { mode };
                println!("GPU crash diagnostics requested: {details}");
            }
            println!(
                "Game folder: {}\nIsolated files: {}\nPackages: {:?}\nNVIDIA features requested: {}\nPlay: {:?}",
                self.game.display(),
                self.root.display(),
                self.packages(),
                self.nvidia && !self.skip_nvidia,
                self.runtime(&self.root.join("<generation>"), false)
            );
            return Ok(());
        }
        let generation = current.ok_or("Run native prepare first")?;
        let (key, adapter) = self.key()?;
        let dir = generation.selected(&key)?;
        for package in self.packages() {
            run(self
                .tool("shadermaker.exe")
                .arg("has")
                .arg(&dir)
                .arg(package))
            .map_err(|_| format!("Missing or changed {package} runtime. Run prepare again."))?;
        }
        let log = File::create(self.root.join(format!("play-{}.log", std::process::id())))?;
        run(self
            .runtime(&dir, false)
            .env("VODKA_NATIVE_ADAPTER", adapter)
            .stdout(log.try_clone()?)
            .stderr(log))
    }
}

fn start() -> Result<()> {
    let bin = env::current_exe()?
        .parent()
        .ok_or("Missing executable directory")?
        .to_path_buf();
    let root = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?)
        .join("VodkaContinued")
        .join("Native");
    let session = Session::parse(&env::args().skip(1).collect::<Vec<_>>(), bin, root)?;
    session.execute()
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "{e}\nNative launch stopped. Start VODKA normally to use the default renderer."
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
