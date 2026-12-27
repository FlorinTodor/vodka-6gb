// SPDX-License-Identifier: GPL-3.0-or-later
// VODKA Continued, 2026-12-27. Shared by the Windows launcher and native runtime.
//! One launch, including replacement processes. The desktop seeds three defaults
//! before spawning the helper. Only the game writes the fourth byte, the live
//! menu key. No filenames, settings text, user IDs or game logs cross this channel.
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE,
    UnmapViewOfFile,
};
use windows::core::HSTRING;

pub(crate) const KEYS: [&str; 3] = ["menu_key", "panel_key", "first_person_key"];
pub(crate) const UNSET: u8 = 0xff; // Zero is a real choice (Off).
const SIZE: usize = 4;

pub(crate) struct Channel(OwnedHandle);

impl Channel {
    /// The launcher creates the mapping first. The game only opens an existing one.
    pub(crate) fn connect(id: &str, defaults: Option<[u8; 3]>) -> io::Result<Self> {
        if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = HSTRING::from(format!(r"Local\VodkaNativeKeys-v1-{id}"));
        // SAFETY: the name lives through both calls. The successful handle is owned once.
        let channel = unsafe {
            if defaults.is_some() {
                let raw = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    SIZE as u32,
                    &name,
                )?;
                let exists = GetLastError() == ERROR_ALREADY_EXISTS;
                let owned = OwnedHandle::from_raw_handle(raw.0);
                if exists {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                Self(owned)
            } else {
                let raw = OpenFileMappingW(FILE_MAP_WRITE.0, false, &name)?;
                Self(OwnedHandle::from_raw_handle(raw.0))
            }
        };
        if let Some(defaults) = defaults {
            channel.with_bytes(|bytes| {
                for (slot, value) in bytes.iter().zip(defaults) {
                    slot.store(value, Ordering::Release);
                }
            })?;
        }
        Ok(channel)
    }

    // Map only on launch, a shortcut edit or a visible desktop status refresh.
    fn with_bytes<T>(&self, f: impl FnOnce(&[AtomicU8; SIZE]) -> T) -> io::Result<T> {
        // SAFETY: the mapping stays owned throughout the call. The four-byte view is
        // aligned for byte atomics. No references escape the closure or survive unmap.
        unsafe {
            let view = MapViewOfFile(HANDLE(self.0.as_raw_handle()), FILE_MAP_WRITE, 0, 0, SIZE);
            if view.Value.is_null() {
                return Err(io::Error::last_os_error());
            }
            let result = f(&*view.Value.cast::<[AtomicU8; SIZE]>());
            UnmapViewOfFile(view)?;
            Ok(result)
        }
    }

    pub(crate) fn read(&self) -> io::Result<[u8; SIZE]> {
        self.with_bytes(|bytes| std::array::from_fn(|i| bytes[i].load(Ordering::Acquire)))
    }

    pub(crate) fn report(&self, menu: u8) -> io::Result<()> {
        self.with_bytes(|bytes| bytes[3].store(menu, Ordering::Release))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::GUID;

    #[test]
    fn shortcut_defaults_survive_a_restart_and_the_hint_is_per_launch() {
        assert!(Channel::connect("bad", None).is_err());
        let id = format!("{:032x}", GUID::new().unwrap().to_u128());
        assert!(Channel::connect(&id, None).is_err());
        let keys = [0x72, UNSET, 0];
        let desktop = Channel::connect(&id, Some(keys)).unwrap();
        assert!(Channel::connect(&id, Some([0; 3])).is_err());
        assert_eq!(desktop.read().unwrap(), [0x72, UNSET, 0, 0]);
        for vk in [0x72, 0x79, 0x71] {
            let game = Channel::connect(&id, None).unwrap();
            assert_eq!(game.read().unwrap()[..3], keys);
            game.report(vk).unwrap();
            assert_eq!(desktop.read().unwrap()[3], vk);
        }
        drop(desktop);
        assert!(Channel::connect(&id, None).is_err());
    }
}
