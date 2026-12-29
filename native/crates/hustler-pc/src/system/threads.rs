// VODKA Continued, 2026-12-29. Respect Normal's thread overrides (skuza-oss, b7669275 and a89d025b).
//! The game's threads and the process they run in (docs/PC_SYSTEM.md, "Threads").
//!
//! The engine lays its threads out for the console: each on one of fourteen processors, some of them far above the rest. Windows knows better
//! where they run on a PC, so its wishes for places are not passed on. What its arithmetic counts on is kept: numbers next to nothing are nothing.
use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_sys::Win32::System::SystemInformation::GROUP_AFFINITY;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

use super::imports::Ours;

mod audio;

#[path = "../../../../../crates/larp-hle/src/modules/placement/boost.rs"]
mod boost;

pub(super) fn imports() -> Vec<Ours> {
    const THREADS: &str = "api-ms-win-core-processthreads-l1-1-0.dll";
    vec![
        (THREADS, "CreateThread", create as *const () as usize),
        (THREADS, "SetThreadPriority", priority as *const () as usize),
        ("api-ms-win-core-processthreads-l1-1-2.dll", "SetProcessPriorityBoost", process_boost as *const () as usize),
        ("api-ms-win-core-processtopology-l1-1-0.dll", "SetThreadGroupAffinity", place as *const () as usize),
    ]
}

pub(super) fn entry(name: &str) -> Option<(&'static str, usize)> {
    let address = match name {
        "CreateThread" => create as *const (),
        "SetThreadPriority" => priority as *const (),
        "SetProcessPriorityBoost" => process_boost as *const (),
        _ => return None,
    };
    Some(("api-ms-win-core-processthreads-", address as usize))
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
    if boost::title_only() {
        // SAFETY: the main game thread registers itself before game code starts.
        boost::track_title_thread(unsafe { GetCurrentThread() });
    }
    near_nothing_is_nothing();
}

/// On this thread numbers too small to be written in the usual way count as zero, as in every thread of the game's on the console.
pub(super) fn near_nothing_is_nothing() {
    const RESULTS: u32 = 0x8000;
    const OPERANDS: u32 = 0x0040;
    static KEEP: OnceLock<bool> = OnceLock::new();
    if *KEEP.get_or_init(|| {
        std::env::var("LARP_DENORMALS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("keep"))
    }) {
        return;
    }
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
    audio::begin();
    near_nothing_is_nothing();
    // SAFETY: the engine's routine, with what it wants to have there.
    let result = routine.map_or(0, |routine| unsafe { routine(own) });
    audio::finish();
    boost::finished();
    result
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
    let track = boost::title_only();
    let start_flags = if track { flags | CREATE_SUSPENDED } else { flags };
    // SAFETY: register a newly created thread before the game can run or close its handle.
    unsafe {
        let thread = CreateThread(security, stack, Some(begins), at.cast(), start_flags, number);
        if thread.is_null() {
            drop(Box::from_raw(at));
        } else if track {
            boost::track_title_thread(thread);
            if flags & CREATE_SUSPENDED == 0 {
                ResumeThread(thread);
            }
        }
        thread
    }
}

/// Keep the small-pool default unless the player asks for a particular cap or turns it off.
fn priority_limit(setting: Option<&str>, processors: usize) -> Option<i32> {
    if let Some(value) = setting.map(str::trim) {
        if value.eq_ignore_ascii_case("off") || value.eq_ignore_ascii_case("none") {
            return None;
        }
        if let Ok(limit) = value.parse::<i32>() {
            return Some(limit.clamp(THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_TIME_CRITICAL));
        }
    }
    (processors <= 12).then_some(THREAD_PRIORITY_ABOVE_NORMAL)
}

fn at_most(wish: i32, limit: Option<i32>) -> i32 {
    if wish >= THREAD_PRIORITY_TIME_CRITICAL {
        wish
    } else {
        limit.map_or(wish, |cap| wish.min(cap))
    }
}

extern "system" fn priority(thread: HANDLE, wish: i32) -> i32 {
    static LIMIT: OnceLock<Option<i32>> = OnceLock::new();
    let limit = *LIMIT.get_or_init(|| {
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
        priority_limit(
            std::env::var("LARP_TITLE_PRIORITY_MAX").ok().as_deref(),
            processors,
        )
    });
    audio::set_priority(thread, at_most(wish, limit))
}

extern "system" fn process_boost(process: HANDLE, off: i32) -> i32 {
    boost::request(off, || {
        // SAFETY: forward the original handle and flag when the game controls process policy.
        unsafe { SetProcessPriorityBoost(process, off) }
    })
}

/// The thread stays where Windows puts it.
extern "system" fn place(thread: HANDLE, _wish: *const GROUP_AFFINITY, before: *mut GROUP_AFFINITY) -> i32 {
    // SAFETY: the engine's thread, and its room for the answer.
    if before.is_null() { 1 } else { unsafe { GetThreadGroupAffinity(thread, before) } }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let received = GetExitCodeThread(thread, &mut code);
            windows_sys::Win32::Foundation::CloseHandle(thread);
            assert!(received != 0 && code == 41);
        }
        let keep =
            std::env::var("LARP_DENORMALS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("keep"));
        assert_eq!((seen, control()), (if keep { 0 } else { 0x8040 }, 0));
    }

    #[test]
    fn few_processors_hold_priorities_down() {
        let all = [-15, -1, 0, 1, 2, 15];
        for setting in [None, Some(""), Some("bad"), Some("2147483648")] {
            assert_eq!(
                all.map(|wish| at_most(wish, priority_limit(setting, 12))),
                [-15, -1, 0, 1, 1, 15]
            );
            assert_eq!(
                all.map(|wish| at_most(wish, priority_limit(setting, 13))),
                all
            );
        }
    }

    #[test]
    fn explicit_limits_spare_time_critical_threads_and_never_raise_a_priority() {
        for value in [" OFF ", "none", "NoNe"] {
            assert_eq!(priority_limit(Some(value), 8), None);
        }
        assert_eq!(priority_limit(Some("19"), 8), Some(15));
        assert_eq!(priority_limit(Some(" +2 "), 8), Some(2));
        assert_eq!(priority_limit(Some("-3"), 20), Some(-2));
        let cap = priority_limit(Some(" -1 "), 20);
        let all = [-15, -2, -1, 0, 1, 2, 14, 15, 16];
        assert_eq!(
            all.map(|wish| at_most(wish, cap)),
            [-15, -2, -1, -1, -1, -1, -1, 15, 16]
        );
    }

    #[test]
    fn title_tracking_precedes_the_game_routine_and_preserves_suspension() {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};

        const CHILD: &str = "VODKA_TEST_WAKE_THREADS";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "system::threads::tests::title_tracking_precedes_the_game_routine_and_preserves_suspension"])
                .env(CHILD, "1")
                .env("LARP_PRIORITY_BOOST", "title")
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && log.contains("1 passed"), "{log}");
            return;
        }

        unsafe extern "system" fn routine(_: *mut c_void) -> u32 {
            boost::snapshot().1 as u32
        }
        // SAFETY: the child owns both worker handles. No request changes the host's boost policy.
        unsafe {
            boost::track_title_thread(GetCurrentThread());
            for flags in [CREATE_SUSPENDED, 0] {
                let worker = create(null(), 0, Some(routine), null_mut(), flags, null_mut());
                assert!(!worker.is_null());
                if flags == CREATE_SUSPENDED {
                    assert_eq!(boost::snapshot(), (None, 2));
                    assert_eq!(WaitForSingleObject(worker, 0), WAIT_TIMEOUT);
                    assert_eq!(ResumeThread(worker), 1);
                }
                assert_eq!(WaitForSingleObject(worker, 5000), WAIT_OBJECT_0);
                let mut seen = 0;
                assert_ne!(GetExitCodeThread(worker, &mut seen), 0);
                CloseHandle(worker);
                assert_eq!(seen, 2);
                assert_eq!(boost::snapshot(), (None, 1));
            }
        }
        boost::finished();
        assert_eq!(boost::snapshot(), (None, 0));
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
