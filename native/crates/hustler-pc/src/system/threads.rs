//! The game's threads and the process they run in (docs/PC_SYSTEM.md, "Threads").
//!
//! The engine numbers fourteen console processors. Windows places its threads within a preferred set of host cores where one stands out.
//! What its arithmetic counts on is kept: numbers next to nothing are nothing.
use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_sys::Win32::System::SystemInformation::{self as info, GROUP_AFFINITY};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

use super::imports::Ours;

pub(super) fn imports() -> Vec<Ours> {
    const THREADS: &str = "api-ms-win-core-processthreads-l1-1-0.dll";
    vec![
        (THREADS, "CreateThread", create as *const () as usize),
        (THREADS, "SetThreadPriority", priority as *const () as usize),
        ("api-ms-win-core-processthreads-l1-1-2.dll", "SetProcessPriorityBoost", boost as *const () as usize),
        ("api-ms-win-core-processtopology-l1-1-0.dll", "SetThreadGroupAffinity", place as *const () as usize),
    ]
}

/// What the process asks of Windows for as long as the game runs. On its first thread, before there is a window.
pub(super) fn process() {
    // SAFETY: plain settings of this process and this thread.
    unsafe {
        // It counts in the screen's own pixels.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // The engine paces itself with waits of a few milliseconds, which take up to sixteen unless one asks. And it is not slowed down when its
        // window is behind another. (Each by itself: older versions of Windows know only the first.)
        for what in [PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION] {
            let never = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: what, StateMask: 0 };
            let bytes = size_of_val(&never) as u32;
            SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const never).cast(), bytes);
        }
        timeBeginPeriod(1);
        // The screen stays on. (Somebody with a gamepad touches neither keys nor mouse.)
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
    }
    near_nothing_is_nothing();
    place_engine_thread();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Fast,
    Primary,
    Free,
}

fn parse_mode(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("primary") => Mode::Primary,
        // Normal's title mode has no common mask. Native ignores the console's individual requests.
        // Free unless asked for: on a Ryzen 9 7900X3D the preferred cores alone were slower (37.9 against 38.7 FPS in a 4K city flight).
        Some("free" | "off" | "all" | "title") | None => Mode::Free,
        Some("fast" | "auto") => Mode::Fast,
        Some(other) => {
            tracing::warn!("thread placement: unknown LARP_CORES={other}, using fast");
            Mode::Fast
        }
    }
}

#[derive(Default)]
struct Topology {
    cores: Vec<(u8, usize)>, // Efficiency class and all siblings of one physical core.
    l3: Vec<(u32, usize)>,   // Cache size in bytes and the processors sharing it.
}

/// A single processor group only. Each record has its own length, often shorter than the full Windows union.
fn decode_topology(mut records: &[u8]) -> Option<Topology> {
    let mut topology = Topology::default();
    while !records.is_empty() {
        let (header, _) = records.split_at_checked(8)?;
        let relation = i32::from_ne_bytes(header[..4].try_into().ok()?);
        let size = u32::from_ne_bytes(header[4..].try_into().ok()?) as usize;
        let (record, rest) = records.split_at_checked(size)?;
        let body = record.get(8..)?;
        if relation == info::RelationProcessorCore {
            let bytes = body.first_chunk::<{ size_of::<info::PROCESSOR_RELATIONSHIP>() }>()?;
            // SAFETY: the record holds the entire integer-only structure including the first group mask.
            let core = unsafe { bytes.as_ptr().cast::<info::PROCESSOR_RELATIONSHIP>().read_unaligned() };
            if core.GroupCount != 1 || core.GroupMask[0].Group != 0 {
                return None;
            }
            topology.cores.push((core.EfficiencyClass, core.GroupMask[0].Mask));
        } else if relation == info::RelationCache {
            let bytes = body.first_chunk::<{ size_of::<info::CACHE_RELATIONSHIP>() }>()?;
            // SAFETY: the checked cache record contains the first group mask in either form of the union.
            let cache = unsafe { bytes.as_ptr().cast::<info::CACHE_RELATIONSHIP>().read_unaligned() };
            // SAFETY: both union members start with the same GROUP_AFFINITY.
            let group = unsafe { cache.Anonymous.GroupMask };
            // Older Windows versions reserve the count field and return one mask.
            if cache.GroupCount > 1 || group.Group != 0 {
                return None;
            }
            if cache.Level == 3 {
                topology.l3.push((cache.CacheSize, group.Mask));
            }
        }
        records = rest;
    }
    Some(topology)
}

fn host_topology() -> Option<Topology> {
    let mut len = 0;
    // SAFETY: a null buffer asks for the byte count only.
    unsafe { info::GetLogicalProcessorInformationEx(info::RelationAll, std::ptr::null_mut(), &mut len) };
    if len == 0 || len > 1024 * 1024 {
        return None;
    }
    let capacity = len as usize;
    let mut words = vec![0u64; capacity.div_ceil(8)];
    // SAFETY: the initialized words are aligned for the Windows records and cover the requested byte count.
    if unsafe { info::GetLogicalProcessorInformationEx(info::RelationAll, words.as_mut_ptr().cast(), &mut len) } == 0
        || len == 0 || len as usize > capacity
    {
        return None;
    }
    // SAFETY: only the returned bytes are read, while the buffer is still alive.
    decode_topology(unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), len as usize) })
}

fn preferred_engine_mask(topology: &Topology, mode: Mode, process_mask: usize) -> Option<usize> {
    if mode == Mode::Free {
        return None;
    }
    let fastest = topology.cores.iter().map(|&(class, _)| class).max()?;
    let (mut all, mut fast, mut primary) = (0, 0, 0);
    for &(class, siblings) in &topology.cores {
        if siblings == 0 || all & siblings != 0 {
            return None;
        }
        all |= siblings;
        if class == fastest {
            fast |= siblings;
            primary |= siblings & siblings.wrapping_neg();
        }
    }
    // Respect launcher pins and count physical cores even when Windows reports two processors per core.
    if process_mask != all || (fast != all && primary.count_ones() < 4) {
        return None;
    }

    let mut covered = 0;
    let mut domains = Vec::new();
    for &(bytes, mask) in &topology.l3 {
        if bytes == 0 || mask == 0 || covered & mask != 0 || topology.cores.iter().any(|&(_, core)| core & mask != 0 && core & mask != core) {
            return None;
        }
        covered |= mask;
        if mask & fast != 0 {
            domains.push((bytes, mask & fast));
        }
    }
    if covered != 0 && covered != all {
        return None;
    }
    // As in Normal's placement.rs, prefer the largest L3 on the fastest class. Break ties by processor number.
    let mut selected = fast;
    if let Some(largest) = domains.iter().map(|&(bytes, _)| bytes).max() {
        domains.retain(|&(bytes, _)| bytes == largest);
        domains.sort_unstable_by_key(|&(_, mask)| mask.trailing_zeros());
        if domains.len() == 1 {
            selected = domains[0].1;
        } else if let Some(&(_, mask)) = domains.iter().find(|&&(_, mask)| (primary & mask).count_ones() >= 6) {
            selected = mask;
        }
    }
    if selected == all {
        return None;
    }
    Some(if mode == Mode::Primary { selected & primary } else { selected })
}

fn engine_mask() -> Option<usize> {
    let mode = parse_mode(std::env::var("LARP_CORES").ok().as_deref());
    let (mut process, mut system) = (0, 0);
    // SAFETY: query our own process into writable masks. A mask cannot describe multiple groups.
    if mode == Mode::Free || unsafe { GetActiveProcessorGroupCount() } != 1
        || unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } == 0
        || process != system
    {
        return None;
    }
    preferred_engine_mask(&host_topology()?, mode, process)
}

/// Only the first thread and workers entering through the game's imports come here. Host workers keep the process mask.
fn place_engine_thread() {
    static MASK: OnceLock<Option<usize>> = OnceLock::new();
    if let Some(mask) = *MASK.get_or_init(engine_mask) {
        bind_current(mask);
    }
}

fn bind_current(mask: usize) -> usize {
    let mut current = GROUP_AFFINITY::default();
    // SAFETY: query and narrow only this thread. Leave an existing pin alone if it excludes any selected processor.
    unsafe {
        let thread = GetCurrentThread();
        if GetThreadGroupAffinity(thread, &mut current) == 0 || current.Group != 0 || current.Mask & mask != mask {
            return 0;
        }
        SetThreadAffinityMask(thread, mask)
    }
}

/// On this thread numbers too small to be written in the usual way count as zero, as in every thread of the game's on the console.
fn near_nothing_is_nothing() {
    const RESULTS: u32 = 0x8000;
    const OPERANDS: u32 = 0x0040;
    let mut control = 0u32;
    // SAFETY: the thread's own control word for such arithmetic.
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut control, options(nostack));
        control |= RESULTS | OPERANDS;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const control, options(nostack));
    }
}

struct Begins {
    routine: LPTHREAD_START_ROUTINE,
    own: *mut c_void,
}

unsafe extern "system" fn begins(at: *mut c_void) -> u32 {
    // SAFETY: made by `create` for this thread alone.
    let Begins { routine, own } = *unsafe { Box::from_raw(at.cast::<Begins>()) };
    near_nothing_is_nothing();
    place_engine_thread();
    // SAFETY: the engine's routine, with what it wants to have there.
    routine.map_or(0, |routine| unsafe { routine(own) })
}

unsafe extern "system" fn create(
    security: *const SECURITY_ATTRIBUTES,
    stack: usize,
    routine: LPTHREAD_START_ROUTINE,
    own: *mut c_void,
    flags: u32,
    number: *mut u32,
) -> HANDLE {
    let at = Box::into_raw(Box::new(Begins { routine, own }));
    // SAFETY: as the engine asked, with ours in front.
    unsafe {
        let thread = CreateThread(security, stack, Some(begins), at.cast(), flags, number);
        if thread.is_null() {
            drop(Box::from_raw(at));
        }
        thread
    }
}

/// How high a thread may stand where there are few processors: the engine's many threads far above the rest would leave the driver's none.
fn at_most(wish: i32, processors: usize) -> i32 {
    const FEW: usize = 12;
    if processors <= FEW && (THREAD_PRIORITY_ABOVE_NORMAL + 1..THREAD_PRIORITY_TIME_CRITICAL).contains(&wish) {
        THREAD_PRIORITY_ABOVE_NORMAL
    } else {
        wish
    }
}

extern "system" fn priority(thread: HANDLE, wish: i32) -> i32 {
    static PROCESSORS: OnceLock<usize> = OnceLock::new();
    let processors = *PROCESSORS.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    // SAFETY: the engine's thread.
    unsafe { SetThreadPriority(thread, at_most(wish, processors)) }
}

/// (Windows lifts a thread that was just woken a little. The console's games do without.)
extern "system" fn boost(_process: HANDLE, _off: i32) -> i32 {
    1
}

/// The thread stays where Windows puts it.
extern "system" fn place(thread: HANDLE, _wish: *const GROUP_AFFINITY, before: *mut GROUP_AFFINITY) -> i32 {
    // SAFETY: the engine's thread, and its room for the answer.
    if before.is_null() { 1 } else { unsafe { GetThreadGroupAffinity(thread, before) } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_ccds(cores_per_ccd: usize) -> (Topology, usize, usize) {
        let first = (1usize << (cores_per_ccd * 2)) - 1;
        let second = first << 16;
        let cores = [0, 16].into_iter().flat_map(|base| (0..cores_per_ccd).map(move |i| (0, 3 << (base + 2 * i)))).collect();
        // Windows can list the higher numbered domain first.
        (Topology { cores, l3: vec![(32, second), (32, first)] }, first, second)
    }

    #[test]
    fn larp_cores_modes() {
        for value in [Some("auto"), Some("fast"), Some("unknown")] {
            assert_eq!(parse_mode(value), Mode::Fast);
        }
        assert_eq!(parse_mode(Some(" primary ")), Mode::Primary);
        for value in [None, Some("free"), Some("off"), Some("all"), Some("title")] {
            assert_eq!(parse_mode(value), Mode::Free);
        }
    }

    #[test]
    fn larger_l3_wins_even_on_the_second_ccd() {
        let (mut topology, first, second) = two_ccds(8);
        topology.l3[0].0 = 96;
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, first | second), Some(second));
        assert_eq!(preferred_engine_mask(&topology, Mode::Primary, first | second), Some(0x5555_0000));
        assert_eq!(preferred_engine_mask(&topology, Mode::Free, first | second), None);
    }

    #[test]
    fn equal_l3_domains_need_six_physical_cores_each_to_prefer_the_first() {
        for count in [5, 6, 8] {
            let (topology, first, second) = two_ccds(count);
            assert_eq!(preferred_engine_mask(&topology, Mode::Fast, first | second), (count >= 6).then_some(first));
        }
    }

    #[test]
    fn hybrid_needs_four_fast_physical_cores_and_ignores_slow_cache_size() {
        let mut topology = Topology {
            cores: vec![(0, 1), (0, 2), (2, 12), (2, 48), (2, 192)],
            l3: vec![(96, 3), (32, 0xfc)],
        };
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, 0xff), None);
        topology.cores.push((2, 0x300));
        topology.l3[1].1 |= 0x300;
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, 0x3ff), Some(0x3fc));
        topology.l3 = vec![(32, 0x3ff)];
        assert_eq!(preferred_engine_mask(&topology, Mode::Primary, 0x3ff), Some(0x154));
        topology.l3.clear();
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, 0x3ff), Some(0x3fc));
    }

    #[test]
    fn leave_uniform_unknown_and_restricted_processors_alone() {
        let (mut topology, first, second) = two_ccds(6);
        let all = first | second;
        for mode in [Mode::Fast, Mode::Primary] {
            for allowed in [0, first, second, first & !1, all & !1, all & !(1 << 16)] {
                assert_eq!(preferred_engine_mask(&topology, mode, allowed), None);
            }
        }
        topology.l3.pop();
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, all), None);
        topology.l3 = vec![(32, all)];
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, all), None);
        assert_eq!(preferred_engine_mask(&topology, Mode::Primary, all), None);
        topology.l3.clear();
        assert_eq!(preferred_engine_mask(&topology, Mode::Fast, all), None);
        assert_eq!(preferred_engine_mask(&Topology::default(), Mode::Fast, all), None);
    }

    #[test]
    fn reject_truncated_records_and_multiple_groups() {
        let mut record = [0u8; 8 + size_of::<info::PROCESSOR_RELATIONSHIP>()];
        let size = record.len() as u32;
        record[..4].copy_from_slice(&info::RelationProcessorCore.to_ne_bytes());
        for invalid in [0, 7, 8, size - 1, size + 1, u32::MAX] {
            record[4..8].copy_from_slice(&invalid.to_ne_bytes());
            assert!(decode_topology(&record).is_none());
        }
        record[4..8].copy_from_slice(&size.to_ne_bytes());
        assert!(decode_topology(&record[..7]).is_none());
        let count = 8 + std::mem::offset_of!(info::PROCESSOR_RELATIONSHIP, GroupCount);
        record[count] = 2;
        assert!(decode_topology(&record).is_none());
        record[count] = 1;
        let mask = 8 + std::mem::offset_of!(info::PROCESSOR_RELATIONSHIP, GroupMask);
        record[mask] = 3;
        assert_eq!(decode_topology(&record).unwrap().cores, [(0, 3)]);
        record[mask + std::mem::offset_of!(GROUP_AFFINITY, Group)] = 1;
        assert!(decode_topology(&record).is_none());
    }

    #[test]
    fn live_thread_mask_is_restored_and_host_workers_keep_the_process_mask() {
        fn current() -> usize {
            let mut group = GROUP_AFFINITY::default();
            // SAFETY: the current thread and writable storage for its group.
            assert_ne!(unsafe { GetThreadGroupAffinity(GetCurrentThread(), &mut group) }, 0);
            group.Mask
        }
        // SAFETY: queries only, with writable storage for both masks.
        let (mut process, mut system) = (0, 0);
        unsafe {
            if GetActiveProcessorGroupCount() != 1 {
                return;
            }
            assert_ne!(GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system), 0);
        }
        assert!(!host_topology().unwrap().cores.is_empty());
        let before = current();
        let one = before & before.wrapping_neg();
        let old = bind_current(one);
        assert_ne!(old, 0);
        let during = std::panic::catch_unwind(|| (current(), std::thread::spawn(current).join().unwrap()));
        // SAFETY: restore this thread's original mask before checking any observations.
        assert_eq!(unsafe { SetThreadAffinityMask(GetCurrentThread(), old) }, one);
        assert_eq!(current(), before);
        assert_eq!(during.unwrap(), (one, process));
    }

    fn control() -> u32 {
        let mut control = 0u32;
        // SAFETY: as above.
        unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut control, options(nostack)) };
        control & 0x8040
    }

    #[test]
    fn a_thread_of_the_games_begins_with_its_arithmetic() {
        unsafe extern "system" fn routine(own: *mut c_void) -> u32 {
            // SAFETY: the test's own number.
            unsafe { own.cast::<u32>().write(control()) };
            41
        }
        let mut seen = 0u32;
        // SAFETY: a thread that is waited for.
        unsafe {
            let thread = create(std::ptr::null(), 0, Some(routine), (&raw mut seen).cast(), 0, std::ptr::null_mut());
            assert!(!thread.is_null());
            WaitForSingleObject(thread, INFINITE);
            let mut code = 0;
            assert!(GetExitCodeThread(thread, &mut code) != 0 && code == 41);
        }
        assert_eq!((seen, control()), (0x8040, 0));
    }

    #[test]
    fn few_processors_hold_priorities_down() {
        let all = [-15, -1, 0, 1, 2, 15];
        assert_eq!(all.map(|wish| at_most(wish, 8)), [-15, -1, 0, 1, 1, 15]);
        assert_eq!(all.map(|wish| at_most(wish, 16)), all);
    }

    #[test]
    fn places_are_asked_for_and_not_taken() {
        // SAFETY: this thread, and room for the answer.
        unsafe {
            let (mut now, mut before): (GROUP_AFFINITY, GROUP_AFFINITY) = (std::mem::zeroed(), std::mem::zeroed());
            let wish = GROUP_AFFINITY { Mask: 1, Group: 0, Reserved: [0; 3] };
            assert_eq!(place(GetCurrentThread(), &wish, &mut before), 1);
            assert!(GetThreadGroupAffinity(GetCurrentThread(), &mut now) != 0);
            assert!(before.Mask == now.Mask && now.Mask.count_ones() > 1);
        }
    }
}
