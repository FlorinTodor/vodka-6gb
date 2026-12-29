// VODKA Continued, 2026-12-29. Opt-in console masks from Normal's placement.rs (Antigravity base ce75e9b6).
//! Only a game's explicit group affinity request comes through here.
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::SystemInformation::{
    GROUP_AFFINITY, GetLogicalProcessorInformationEx, RelationProcessorCore,
};
use windows_sys::Win32::System::Threading::{
    GetActiveProcessorGroupCount, GetCurrentProcess, GetProcessAffinityMask,
    GetThreadGroupAffinity, SetThreadGroupAffinity,
};

#[path = "../../../../../../crates/larp-hle/src/modules/placement/topology.rs"]
mod topology;
use topology::{CONSOLE_PROCESSORS, Placed};

type Mapping = [u64; CONSOLE_PROCESSORS];

fn mapping(mut cores: Vec<(u8, u64)>, allowed: u64) -> Option<Mapping> {
    for (_, mask) in &mut cores {
        *mask &= allowed;
    }
    let selected = topology::host_cores(&cores).ok()?;
    let mut used = 0;
    for mask in selected {
        if mask & used != 0 {
            return None;
        }
        used |= mask;
    }
    Some(selected)
}

fn allowed() -> Option<u64> {
    let (mut process, mut system) = (0, 0);
    // SAFETY: both masks live for the call. A single group is required for an unambiguous map.
    unsafe {
        if GetActiveProcessorGroupCount() != 1
            || GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) == 0
        {
            return None;
        }
    }
    Some((process & system) as u64)
}

fn describe() -> Option<Vec<(u8, u64)>> {
    let entries = topology::described(RelationProcessorCore as u32, |relation, buffer, len| {
        // SAFETY: the shared reader first queries the size, then supplies an aligned buffer.
        unsafe { GetLogicalProcessorInformationEx(relation as i32, buffer.cast(), len) }
    })?;
    topology::classed_cores(entries).ok()
}

// Core descriptions are shared. The process's permitted processors can change between requests.
fn current_mapping(
    cores: &OnceLock<Vec<(u8, u64)>>,
    describe: impl FnOnce() -> Option<Vec<(u8, u64)>>,
    allowed: impl FnOnce() -> Option<u64>,
) -> Option<Mapping> {
    let mask = allowed()?;
    if cores.get().is_none() {
        let _ = cores.set(describe()?);
    }
    mapping(cores.get()?.clone(), mask)
}

pub(super) fn request(
    title: bool,
    wish: Option<GROUP_AFFINITY>,
    cores: impl FnOnce() -> Option<Mapping>,
    set: impl FnOnce(Option<GROUP_AFFINITY>) -> i32,
    previous: impl FnOnce() -> i32,
) -> i32 {
    if !title {
        return previous();
    }
    let Some(mut wish) = wish else {
        return set(None);
    };
    match topology::placed(wish.Mask as u64, cores) {
        Placed::Host(mask) if wish.Group == 0 => {
            wish.Mask = mask as usize;
            set(Some(wish))
        }
        Placed::AsItIs => set(Some(wish)),
        Placed::Dropped | Placed::Host(_) => previous(),
    }
}

pub(super) unsafe fn place(
    thread: HANDLE,
    wish: *const GROUP_AFFINITY,
    before: *mut GROUP_AFFINITY,
) -> i32 {
    static TITLE: OnceLock<bool> = OnceLock::new();
    static CORES: OnceLock<Vec<(u8, u64)>> = OnceLock::new();
    let title = *TITLE
        .get_or_init(|| std::env::var("LARP_CORES").is_ok_and(|value| value.trim() == "title"));
    // SAFETY: a non-null request is readable by the game. Copy it before writing the previous mask.
    let wish = (title && !wish.is_null()).then(|| unsafe { wish.read_unaligned() });
    request(
        title,
        wish,
        || current_mapping(&CORES, describe, allowed),
        |mask| {
            let at = mask.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
            // SAFETY: the request lives through the call and before is the game's optional output.
            unsafe { SetThreadGroupAffinity(thread, at, before) }
        },
        || {
            if before.is_null() {
                return 1;
            }
            // SAFETY: the game supplied space for its thread's previous affinity.
            unsafe { GetThreadGroupAffinity(thread, before) }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(mask: usize, group: u16) -> GROUP_AFFINITY {
        GROUP_AFFINITY {
            Mask: mask,
            Group: group,
            Reserved: [0; 3],
        }
    }

    #[test]
    fn mapping_needs_fourteen_distinct_fast_cores_within_the_process_mask() {
        let mut cores: Vec<_> = (0..14).map(|i| (2, 3u64 << (2 * i))).collect();
        cores.push((1, 1 << 29));
        assert_eq!(mapping(cores.clone(), !3), None);
        assert_eq!(mapping(cores.clone(), 0), None);
        let map = mapping(cores.clone(), !1).unwrap();
        assert_eq!(map[0], 2);
        assert_eq!(map[13], 3 << 26);
        cores[1] = cores[0];
        assert_eq!(mapping(cores, u64::MAX), None);
    }

    #[test]
    fn narrowing_and_expanding_permissions_refreshes_the_mapping() {
        let describe = || Some((0..14).map(|i| (1, 1u64 << i)).collect());
        for first in [0x3fff, 0x1fff] {
            let cores = OnceLock::new();
            let initial = current_mapping(&cores, describe, || Some(first));
            assert_eq!(initial.is_some(), first == 0x3fff);
            for allowed in [Some(0x1fff), None, Some(0x3fff)] {
                for bit in [1, 1 << 13] {
                    let result = request(
                        true,
                        Some(wish(bit, 0)),
                        || current_mapping(&cores, || panic!(), || allowed),
                        |mask| {
                            assert_eq!(mask.unwrap().Mask, bit);
                            1
                        },
                        || 0,
                    );
                    assert_eq!(result, i32::from(allowed == Some(0x3fff)));
                }
            }
        }
    }

    #[test]
    fn only_translated_console_requests_change_the_mask() {
        let map = std::array::from_fn(|i| 1u64 << (2 * i));
        let set = |mask: Option<GROUP_AFFINITY>| {
            let mask = mask.unwrap();
            assert_eq!((mask.Mask, mask.Group), (17, 0));
            0
        };
        assert_eq!(
            request(true, Some(wish(5, 0)), || Some(map), set, || panic!()),
            0
        );
        for group in [0, 1] {
            let cores = || (group != 0).then_some(map);
            assert_eq!(
                request(true, Some(wish(1, group)), cores, |_| panic!(), || 7),
                7
            );
        }
        for mask in [0, 1 << 14, usize::MAX] {
            let set = |arg: Option<GROUP_AFFINITY>| {
                assert_eq!(arg.unwrap().Mask, mask);
                4
            };
            assert_eq!(
                request(true, Some(wish(mask, 0)), || panic!(), set, || panic!()),
                4
            );
        }
        assert_eq!(
            request(
                true,
                None,
                || panic!(),
                |mask| i32::from(mask.is_some()),
                || panic!()
            ),
            0
        );
    }
}
