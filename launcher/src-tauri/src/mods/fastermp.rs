//! FasterMP, a multiplayer mod by other authors, an optional download.
//!
//! It is not part of this package. The launcher fetches its two files from
//! FasterMP's own site, and only when the player turns the setting on. Its
//! releases come every few days and servers want a matching one, so no fixed
//! checksum is kept here: the release key FasterMP publishes with its source
//! must have signed the manifest that names both files. From then on the mod
//! updates itself, with the same key.
use std::io::Read;
use std::time::Duration;

use serde::Deserialize;

use super::*;

const FROM: &str = "https://fastermp.app/downloads";
/// `RELEASE_KEY` in FasterMP's `crates/larp-net/src/update.rs` (Ed25519).
const RELEASE_KEY: [u8; 32] = [
    0x4f, 0xf8, 0x60, 0xb1, 0xfa, 0xc6, 0x1c, 0xad, 0x8b, 0xdd, 0xc5, 0xd7, 0x49, 0x29, 0xec, 0x74, //
    0x0d, 0xf2, 0xa8, 0x15, 0x06, 0xe2, 0x0d, 0x71, 0xad, 0x83, 0x09, 0xef, 0xe2, 0x6e, 0x03, 0x77,
];
/// The first release offered here. An older one, though signed, is refused.
const OLDEST: u32 = 214;
const CLIENT: &str = "sixm.dll";
/// Goes first: without it the client does nothing.
const HOST: &str = "sixm_host.dll";
const FILES: [&str; 2] = [HOST, CLIENT];
/// Turns off FasterMP's usage counts.
const NO_ANALYTICS: &str = "FASTERMP_NO_ANALYTICS";

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FasterMp {
    /// Both files are there, on or off.
    pub installed: bool,
    pub enabled: bool,
}

#[derive(Deserialize)]
struct Manifest {
    build: u32,
    sha256: String,
    host_sha256: String,
}

fn file<'a>(mods: &'a [ModEntry], name: &str) -> Option<&'a ModEntry> {
    mods.iter().find(|m| m.name.eq_ignore_ascii_case(name) && !m.shadowed)
}

pub(super) fn status(mods: &[ModEntry]) -> Option<FasterMp> {
    if !cfg!(windows) {
        return None;
    }
    let found = FILES.map(|name| file(mods, name));
    Some(FasterMp {
        installed: found.iter().all(Option::is_some),
        enabled: found.iter().all(|m| m.is_some_and(|m| m.enabled)),
    })
}

/// Keeps FasterMP's usage counts off in a game started from here.
pub(crate) fn private(config: &Config, game: &mut std::process::Command) {
    if status(&scan_mods(config)).is_some_and(|mod_| mod_.enabled) {
        game.env(NO_ANALYTICS, "1");
    }
}

pub fn set(config: &Config, enabled: bool) -> Result<()> {
    ensure!(cfg!(windows), "FasterMP is available on Windows only");
    change(config, enabled, &RELEASE_KEY, fetch)
}

fn scan_mods(config: &Config) -> Vec<ModEntry> {
    let mut warnings = Vec::new();
    native_mods(&native_folders(config, extra_dir(config), &mut warnings), &mut warnings)
}

fn change(config: &Config, enabled: bool, key: &[u8; 32], fetch: impl Fn(&str, u64) -> Result<Vec<u8>>) -> Result<()> {
    let mods = scan_mods(config);
    let missing: Vec<&str> = FILES.into_iter().filter(|name| file(&mods, name).is_none()).collect();
    if enabled && !missing.is_empty() {
        // Beside the other file, if a player's own copy is half there.
        let dir = match FILES.iter().find_map(|name| file(&mods, name)) {
            Some(other) => other.folder.clone(),
            None => runner(config)?.join("mods"),
        };
        // Both files, also when one is missing: they belong to one release.
        // Have everything before the first change.
        let files = release(key, fetch)?;
        create_dir(&dir)?;
        for (name, bytes) in files {
            let parked = file(&mods, name).filter(|m| !m.enabled).map(|m| m.path.clone());
            quit_game::write(&parked.unwrap_or_else(|| dir.join(name)), &bytes)?;
        }
    }
    for name in FILES {
        if let Some(entry) = file(&scan_mods(config), name).filter(|m| m.enabled != enabled) {
            set_enabled(config, &entry.path, enabled)?;
        }
    }
    Ok(())
}

/// Both files of the latest release, checked against what the key signed.
fn release(key: &[u8; 32], fetch: impl Fn(&str, u64) -> Result<Vec<u8>>) -> Result<[(&'static str, Vec<u8>); 2]> {
    const TEXT: u64 = 4096;
    const LIMIT: u64 = 64 * 1024 * 1024;
    let manifest = signed(key, &fetch("update.json", TEXT)?, &fetch("update.sig", TEXT)?)?;
    let load = |name: &'static str, sha256: &str| -> Result<(&'static str, Vec<u8>)> {
        let bytes = fetch(name, LIMIT)?;
        ensure!(
            bytes.starts_with(b"MZ") && format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(sha256),
            "The FasterMP download is not the expected file. Nothing was changed."
        );
        Ok((name, bytes))
    };
    Ok([load(HOST, &manifest.host_sha256)?, load(CLIENT, &manifest.sha256)?])
}

fn signed(key: &[u8; 32], manifest: &[u8], signature: &[u8]) -> Result<Manifest> {
    use ring::signature::{ED25519, UnparsedPublicKey};
    const UNSIGNED: &str = "The FasterMP download is not signed by its authors. Nothing was changed.";
    let text = std::str::from_utf8(signature).unwrap_or_default().trim();
    ensure!(text.len() == 128 && text.bytes().all(|b| b.is_ascii_hexdigit()), UNSIGNED);
    let signature: Vec<u8> = (0..64).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16)).collect::<Result<_, _>>()?;
    ensure!(UnparsedPublicKey::new(&ED25519, key).verify(manifest, &signature).is_ok(), UNSIGNED);
    let manifest: Manifest = serde_json::from_slice(manifest).context("Reading FasterMP's release")?;
    ensure!(manifest.build >= OLDEST, UNSIGNED);
    Ok(manifest)
}

fn fetch(name: &str, limit: u64) -> Result<Vec<u8>> {
    let load = || -> Result<Vec<u8>> {
        let client = reqwest::blocking::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(600))
            .user_agent(format!("VODKA-Launcher/{}", crate::updater::CURRENT_VERSION))
            .build()?;
        let response = client.get(format!("{FROM}/{name}")).send()?.error_for_status()?;
        ensure!(response.status().is_success(), "Unexpected redirect");
        let mut bytes = Vec::new();
        response.take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= limit, "Unexpected size of {name}");
        Ok(bytes)
    };
    load().context("Downloading FasterMP")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    struct Setup {
        _temp: tempfile::TempDir,
        mods: PathBuf,
        config: Config,
    }

    fn setup() -> Setup {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("runner");
        fs::create_dir(&root).unwrap();
        let mut config = Config::default();
        config.paths.larp_exe = root.join("vodka-continued.exe");
        fs::write(&config.paths.larp_exe, []).unwrap();
        Setup { _temp: temp, mods: root.join("mods"), config }
    }

    fn pair() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
    }

    fn key() -> [u8; 32] {
        pair().public_key().as_ref().try_into().unwrap()
    }

    /// A site with one release, signed with the key of the tests.
    fn site(build: u32) -> impl Fn(&str, u64) -> Result<Vec<u8>> {
        let sha = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        let manifest = format!(
            r#"{{"build":{build},"host_sha256":"{}","servers":{{}},"sha256":"{}"}}"#,
            sha(b"MZ host"),
            sha(b"MZ client")
        );
        let signature: String = pair().sign(manifest.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        move |name, _| {
            Ok(match name {
                "update.json" => manifest.clone().into_bytes(),
                "update.sig" => format!("{signature}\n").into_bytes(),
                HOST => b"MZ host".to_vec(),
                CLIENT => b"MZ client".to_vec(),
                _ => bail!("no {name}"),
            })
        }
    }

    fn never(name: &str, _: u64) -> Result<Vec<u8>> {
        panic!("downloaded {name} again")
    }

    fn state(config: &Config) -> FasterMp {
        status(&scan_mods(config)).unwrap()
    }

    #[test]
    #[cfg(windows)]
    fn it_installs_two_files_and_goes_off_and_on_without_another_download() {
        let s = setup();
        let counts_off = || {
            let mut game = std::process::Command::new("game");
            private(&s.config, &mut game);
            game.get_envs().any(|(name, value)| name == NO_ANALYTICS && value.is_some())
        };
        assert_eq!(state(&s.config), FasterMp { installed: false, enabled: false });
        assert!(!counts_off());
        change(&s.config, true, &key(), site(OLDEST)).unwrap();
        assert!(counts_off());
        assert_eq!(state(&s.config), FasterMp { installed: true, enabled: true });
        assert_eq!(fs::read(s.mods.join(CLIENT)).unwrap(), b"MZ client");
        assert_eq!(fs::read_dir(&s.mods).unwrap().count(), 2);
        // What the mod's own updater put there stays.
        fs::write(s.mods.join(CLIENT), b"MZ newer").unwrap();
        change(&s.config, false, &key(), never).unwrap();
        assert_eq!(state(&s.config), FasterMp { installed: true, enabled: false });
        assert!(!s.mods.join(CLIENT).exists() && !s.mods.join(HOST).exists(), "the game no longer loads it");
        change(&s.config, true, &key(), never).unwrap();
        assert!(state(&s.config).enabled);
        assert_eq!(fs::read(s.mods.join(CLIENT)).unwrap(), b"MZ newer");
    }

    #[test]
    #[cfg(windows)]
    fn a_missing_file_is_added_beside_the_players_own_copy() {
        let mut s = setup();
        let extra = s._temp.path().join("my mods");
        fs::create_dir(&extra).unwrap();
        s.config.paths.mods_dir = extra.clone();
        fs::write(extra.join("sixm.dll.disabled"), b"MZ old").unwrap();
        change(&s.config, true, &key(), site(OLDEST)).unwrap();
        assert!(state(&s.config).enabled);
        assert_eq!(fs::read(extra.join(CLIENT)).unwrap(), b"MZ client");
        assert!(extra.join(HOST).exists() && !s.mods.exists());
        assert_eq!(fs::read_dir(&extra).unwrap().count(), 2);
    }

    #[test]
    fn nothing_changes_unless_the_key_signed_both_files() {
        let s = setup();
        let good = site(OLDEST);
        let with = |name: &'static str, bytes: &'static [u8]| {
            let good = &good;
            move |asked: &str, limit| if asked == name { Ok(bytes.to_vec()) } else { good(asked, limit) }
        };
        let refused = |result: Result<()>| {
            let why = result.unwrap_err().to_string();
            assert!(why.ends_with("Nothing was changed."), "{why}");
            assert!(!s.mods.exists());
        };
        refused(change(&s.config, true, &key(), with(CLIENT, b"MZ another")));
        refused(change(&s.config, true, &key(), with(HOST, b"MZ another")));
        refused(change(&s.config, true, &key(), with("update.sig", b"00")));
        refused(change(&s.config, true, &key(), with("update.json", br#"{"build":999,"sha256":"","host_sha256":""}"#)));
        refused(change(&s.config, true, &key(), site(OLDEST - 1)));
        refused(change(&s.config, true, &RELEASE_KEY, &good));
        assert!(change(&s.config, true, &key(), |_, _| bail!("offline")).is_err());
        assert!(!s.mods.exists());
    }

    /// The manifest of build 214 and its signature, as published on 2026-12-28.
    #[test]
    fn the_published_release_is_signed_with_the_key() {
        let manifest = br#"{"build":214,"host_sha256":"e0425a709b9c8a524e3d43d4de42dd99fd14444c03f85a271afe26273ae18d41","servers":{"sixm-server-linux-x86_64":"61cec2b79ad2b095dcaa51db6ae2f71470ee77b3f86d5ee658694fc67682575f","sixm-server.exe":"0122708681c000e7c86885106be0a93895eee0c93dbbf87b67da19724128e4a7"},"sha256":"c10d36f76b7bd0e8ff12d1824d28e95e455a114b80836b188f3ba3ffaba64061"}"#;
        let signature = b"46c481a8deb20e477dde866a4eaef1a98a59c8b7ec36220e13e83378dbd2656e9cd81b15bbaa44081808bb2051e84780b5e949be426ee14bd31db00d17410000";
        assert_eq!(signed(&RELEASE_KEY, manifest, signature).unwrap().build, 214);
    }

    #[test]
    #[ignore = "downloads from fastermp.app"]
    fn the_published_release_downloads() {
        release(&RELEASE_KEY, fetch).unwrap();
    }
}
