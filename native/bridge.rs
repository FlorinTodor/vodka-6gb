// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit opt-in for both VODKA entry points. Never forward arbitrary
//! launch flags or infer a native launch from an installed component.
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::Command;

fn command(exe: &Path, args: &[OsString]) -> io::Result<Command> {
    let root = exe.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut cmd = Command::new(root.join("native").join("vodka-native.exe"));
    cmd.args(args);
    Ok(cmd)
}

pub(crate) fn dispatch() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some("--native".as_ref()) {
        return;
    }
    let result =
        std::env::current_exe().and_then(|exe| command(&exe, &args.collect::<Vec<_>>())?.status());
    match result {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            let message = format!(
                "Cannot start native\\vodka-native.exe ({error}). Install the optional native package or launch normally to use the default renderer."
            );
            eprintln!("{message}");
            #[cfg(windows)]
            show_error(&message);
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn show_error(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            owner: *mut std::ffi::c_void,
            text: *const u16,
            title: *const u16,
            flags: u32,
        ) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: Both buffers are NUL terminated and live until the modal window closes.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("VODKA").as_ptr(),
            0x10,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_launch_is_relative_to_installation_and_preserves_arguments() {
        let args = [
            "play",
            r"C:\Games & saves\Current",
            "--resolution",
            "1920x1080",
        ]
        .map(OsString::from);
        let cmd = command(Path::new("install/launcher.exe"), &args).unwrap();
        assert_eq!(
            Path::new(cmd.get_program()),
            Path::new("install/native/vodka-native.exe")
        );
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), args);
    }
}
