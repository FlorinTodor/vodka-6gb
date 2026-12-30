// VODKA Continued, 2026-12-27. Report partial or missing DRED history without guessing a pass.
//! On device loss, read any DRED output the runtime retained. `LARP_D3D12_DRED=faults` requests page faults before device creation,
//! `hw` also requests breadcrumbs, and `1` adds our own command markers.
//!
//! The runtime then keeps the kinds of the commands of each list and how many of them the card has finished, but not whose they are. So each
//! piece of our work has a marker in front of it, and what the markers stand for is kept here: the n-th marker in what the runtime kept of a
//! list is the n-th name of ours.
//! Hardware mode keeps DRED's history without adding per-command markers.
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR, DXGI_ERROR_INVALID_CALL,
};
use windows::core::{HRESULT, Interface};
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};

use super::recorder::Open;

/// So many names are told of a list that stopped, from the last one before the commands the card was at.
const NAMES: usize = 40;

// Bound both the walk and the more expensive history scans on the way out.
const MAX_LISTS: usize = 256;
const MAX_DETAILS: usize = 4;

/// The names of the markers of each list, by the list's address, from when it was recorded last.
static LISTS: Mutex<BTreeMap<usize, Vec<String>>> = Mutex::new(BTreeMap::new());

fn lists() -> MutexGuard<'static, BTreeMap<usize, Vec<String>>> {
    LISTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the runtime keeps the commands. (`super::card` switches it on, before there is a device.)
pub(super) fn breadcrumbs() -> bool {
    kept().breadcrumbs()
}

/// Full diagnostics additionally name commands and retain each list's marker table.
pub(crate) fn on() -> bool {
    kept().markers()
}

/// Whether it keeps what it can say of an address the card could not read.
pub(crate) fn watched() -> bool {
    kept() != Record::Off
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Record {
    Off,
    Faults,
    Hardware,
    Full,
}

impl Record {
    fn breadcrumbs(self) -> bool {
        matches!(self, Self::Hardware | Self::Full)
    }

    fn markers(self) -> bool {
        self == Self::Full
    }
}

fn record(value: Option<&str>) -> Record {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "0" | "off") => Record::Off,
        Some("faults") => Record::Faults,
        Some("hw") => Record::Hardware,
        Some(_) => Record::Full,
    }
}

fn kept() -> Record {
    static KEPT: OnceLock<Record> = OnceLock::new();
    *KEPT.get_or_init(|| record(std::env::var("LARP_D3D12_DRED").ok().as_deref()))
}

/// What follows in the list is this.
pub(super) fn mark(open: &mut Open, name: String) {
    // (A text nobody reads, as the runtime wants one: two letters of 16 bits, the second its end.)
    const TEXT: [u16; 2] = [b'.' as u16, 0];
    // SAFETY: a list that is being recorded; the text is copied.
    unsafe { open.list.SetMarker(0, Some(TEXT.as_ptr().cast()), 4) };
    open.crumbs.push(name);
}

/// The list is about to run.
pub(super) fn sent(open: &mut Open) {
    if on() {
        lists().insert(open.list.as_raw() as usize, std::mem::take(&mut open.crumbs));
    }
}

/// Who can say what lies at one of the card's addresses.
type Where = Box<dyn Fn(u64) -> Option<String> + Send + Sync>;
static WHERE: OnceLock<Where> = OnceLock::new();

/// `says` is asked what lies at the address a card could not read.
pub(crate) fn ask(says: Where) {
    let _ = WHERE.set(says);
}

/// All that is known of a device that is gone, for the end of a message.
pub(crate) fn told(device: &ID3D12Device) -> String {
    // SAFETY: plain queries after a failed present. No event log reads or waits for the renderer.
    let Err(why) = (unsafe { device.GetDeviceRemovedReason() }) else { return String::new() };
    let mut text = reason(why.code());
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure has the required size and is used only on success.
    unsafe { context(&mut text, GetTickCount64(), (GlobalMemoryStatusEx(&mut memory) != 0).then_some(&memory)) };

    // The runtime can collect DRED on its own even when we did not request it at startup.
    match device.cast::<ID3D12DeviceRemovedExtendedData>() {
        Err(e) => {
            let _ = write!(text, "; DRED unavailable (0x{:08X})", e.code().0);
        }
        Ok(dred) => {
            // SAFETY: the device owns both output chains for the duration of the report.
            unsafe { append_dred(&mut text, dred.GetPageFaultAllocationOutput(), dred.GetAutoBreadcrumbsOutput(), &LISTS) };
        }
    }
    text
}

fn reason(code: HRESULT) -> String {
    let kind = match code {
        DXGI_ERROR_DEVICE_REMOVED => "DXGI_ERROR_DEVICE_REMOVED",
        DXGI_ERROR_DEVICE_HUNG => "DXGI_ERROR_DEVICE_HUNG",
        DXGI_ERROR_DEVICE_RESET => "DXGI_ERROR_DEVICE_RESET",
        DXGI_ERROR_DRIVER_INTERNAL_ERROR => "DXGI_ERROR_DRIVER_INTERNAL_ERROR",
        DXGI_ERROR_INVALID_CALL => "DXGI_ERROR_INVALID_CALL",
        _ => "unknown",
    };
    format!("; the card's device is gone: GetDeviceRemovedReason={kind} (0x{:08X})", code.0)
}

fn context(text: &mut String, uptime_ms: u64, memory: Option<&MEMORYSTATUSEX>) {
    let _ = write!(text, "; system uptime {} s", uptime_ms / 1000);
    if let Some(m) = memory {
        let _ = write!(text, ", available RAM {} MiB, available commit {} MiB", m.ullAvailPhys >> 20, m.ullAvailPageFile >> 20);
    } else {
        text.push_str(", memory unavailable");
    }
}

/// # Safety
/// Non-null allocation nodes must be live DRED output from this device.
unsafe fn fault(found: &D3D12_DRED_PAGE_FAULT_OUTPUT) -> String {
    if found.PageFaultVA == 0 {
        return "; DRED page fault VA unavailable".into();
    }
    let mut text = format!("; DRED page fault VA {:#x}", found.PageFaultVA);
    if let Some(what) = WHERE.get().and_then(|says| says(found.PageFaultVA)) {
        let _ = write!(text, ": {what}");
    }
    // Driver and third-party object names can contain paths or account names. Keep only numeric allocation kinds.
    for (what, mut node) in [("existing", found.pHeadExistingAllocationNode), ("recently freed", found.pHeadRecentFreedAllocationNode)] {
        let _ = write!(text, "; {what} allocation kinds:");
        if node.is_null() {
            text += " none";
        }
        for _ in 0..12 {
            // SAFETY: the chain belongs to the live DRED output above.
            let Some(n) = (unsafe { node.as_ref() }) else { break };
            let _ = write!(text, " {}", n.AllocationType.0);
            node = n.pNext;
        }
        if !node.is_null() {
            text += " ...";
        }
    }
    text
}

/// # Safety
/// Both output chains and their data must be live for the duration of the report.
unsafe fn append_dred(
    text: &mut String,
    page: windows::core::Result<D3D12_DRED_PAGE_FAULT_OUTPUT>,
    crumbs: windows::core::Result<D3D12_DRED_AUTO_BREADCRUMBS_OUTPUT>,
    markers: &Mutex<BTreeMap<usize, Vec<String>>>,
) {
    match page {
        // SAFETY: the caller keeps the allocation nodes alive.
        Ok(found) => text.push_str(&unsafe { fault(&found) }),
        Err(e) => {
            let _ = write!(text, "; DRED page fault unavailable (0x{:08X})", e.code().0);
        }
    }
    match crumbs {
        Ok(output) => {
            // Never wait for a submission holding the marker table. The DRED counters stand on their own.
            let lists = markers.try_lock().ok();
            // SAFETY: the caller keeps the nodes, counters and command histories alive.
            let summary = unsafe { progress(output.pHeadAutoBreadcrumbNode, lists.as_deref().unwrap_or(&BTreeMap::new())) };
            text.push_str(&summary);
        }
        Err(e) => {
            let _ = write!(text, "; DRED breadcrumbs unavailable (0x{:08X})", e.code().0);
        }
    }
}

/// # Safety
/// The chain, non-null counters and histories must be live DRED output from the same device.
unsafe fn progress(mut node: *const D3D12_AUTO_BREADCRUMB_NODE, lists: &BTreeMap<usize, Vec<String>>) -> String {
    if node.is_null() {
        return "; DRED returned no command lists".into();
    }

    let mut details = String::new();
    let (mut complete, mut zero, mut unknown, mut partial) = (0, 0, 0, 0);
    let (mut waiting, mut over, mut midway) = (0, 0, 0);
    for _ in 0..MAX_LISTS {
        // SAFETY: nodes and their non-null counters belong to the chain above.
        let Some(n) = (unsafe { node.as_ref() }) else { break };
        node = n.pNext;
        let count = n.BreadcrumbCount as usize;
        // SAFETY: a single counter in the node, if present.
        let Some(&done) = (unsafe { n.pLastBreadcrumbValue.as_ref() }) else {
            unknown += 1;
            continue;
        };
        let done = done as usize;
        let names = n.pCommandList.as_ref().and_then(|l| lists.get(&(l.as_raw() as usize)));
        if done > count {
            unknown += 1;
        } else if done == count {
            complete += 1;
            over += usize::from(names.is_some());
        } else if done == 0 {
            zero += 1;
            waiting += usize::from(names.is_some());
        } else {
            partial += 1;
            midway += usize::from(names.is_some());
            if partial > MAX_DETAILS {
                continue;
            }
            let _ = write!(details, "; DRED list: {done} of {count} commands completed");
            // DRED retains only the last 65,536 operations. A wrapped history cannot be matched to our markers from the start.
            if count > 65_536 {
                details += ", history wrapped";
            } else if n.pCommandHistory.is_null() {
                details += ", no command history";
            } else {
                // SAFETY: the history has not wrapped, and done is strictly within its count.
                let history = unsafe { std::slice::from_raw_parts(n.pCommandHistory, count) };
                let _ = write!(details, ", {}", at(history, names.map_or(&[], Vec::as_slice), done));
            }
        }
    }
    let mut text = format!("; DRED lists: {partial} partial, {complete} complete, {zero} without progress, {unknown} with unknown progress");
    if !node.is_null() {
        text += " (truncated)";
    }
    if partial > MAX_DETAILS {
        let _ = write!(text, ", showing first {MAX_DETAILS} partial lists");
    }
    // Hardware breadcrumbs have no marker table to identify our own lists.
    if midway + waiting + over != 0 {
        let _ = write!(text, "; of the PC renderer's lists {midway} stopped midway, {waiting} had not begun, {over} were over");
    }
    text + &details
}

/// The work around the next recorded operation. Progress alone cannot identify the cause of a fault.
fn at(history: &[D3D12_AUTO_BREADCRUMB_OP], names: &[String], done: usize) -> String {
    let barrier = |op: &D3D12_AUTO_BREADCRUMB_OP| *op == D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER || *op == D3D12_AUTO_BREADCRUMB_OP_BARRIER;
    let marker = |op: &&D3D12_AUTO_BREADCRUMB_OP| **op == D3D12_AUTO_BREADCRUMB_OP_SETMARKER;
    // A list can have been recorded again since this history was captured. Reject inconsistent marker tables.
    let marked = history[..=done].iter().filter(marker).count();
    if marked == 0 || marked + history[done + 1..].iter().filter(marker).count() != names.len() {
        return format!("next recorded op {} (no matching marker)", history[done].0);
    }
    let from = history[..done].iter().rposition(barrier).map_or(0, |b| b + 1);
    let to = history[done..].iter().position(barrier).map_or(history.len(), |b| (done + b).max(done + 1));
    // The marker in front of the first of them stands for it, wherever it is.
    let first = history[..from].iter().filter(marker).count().saturating_sub(1);
    let here = marked - 1;
    let last = history[..to].iter().filter(marker).count();
    let mut text = format!("commands {from}..{to} between barriers, next recorded op {} of \"{}\"; there:", history[done].0, names[here]);
    for (i, name) in names.iter().enumerate().take(last).skip(first.max(here.saturating_sub(NAMES / 2))).take(NAMES) {
        let _ = write!(text, " [{i}{} {name}]", if i == here { " HERE" } else { "" });
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_reason_keeps_the_exact_hresult_even_when_unrecognized() {
        for (raw, kind) in [
            (0x887A_0005u32, "DXGI_ERROR_DEVICE_REMOVED"),
            (0x887A_0006, "DXGI_ERROR_DEVICE_HUNG"),
            (0x887A_0007, "DXGI_ERROR_DEVICE_RESET"),
            (0x887A_0020, "DXGI_ERROR_DRIVER_INTERNAL_ERROR"),
            (0x887A_0001, "DXGI_ERROR_INVALID_CALL"),
            (0x8000_4005, "unknown"),
        ] {
            assert!(reason(HRESULT(raw as i32)).ends_with(&format!("GetDeviceRemovedReason={kind} (0x{raw:08X})")));
        }
    }

    #[test]
    fn system_context_distinguishes_zero_memory_from_a_failed_query() {
        let mut text = String::new();
        let memory = MEMORYSTATUSEX { ullAvailPhys: (4096 << 20) + 1, ullAvailPageFile: 0, ..Default::default() };
        context(&mut text, 5_000_000_999, Some(&memory));
        assert_eq!(text, "; system uptime 5000000 s, available RAM 4096 MiB, available commit 0 MiB");
        text.clear();
        context(&mut text, 999, None);
        assert_eq!(text, "; system uptime 0 s, memory unavailable");
    }

    #[test]
    fn a_failed_dred_query_preserves_the_other_output_and_omits_external_names() {
        let private = windows::core::w!("private_account/private_file");
        let allocation = D3D12_DRED_ALLOCATION_NODE {
            ObjectNameW: private,
            ObjectNameA: c"private_account".as_ptr().cast(),
            AllocationType: D3D12_DRED_ALLOCATION_TYPE(42),
            ..Default::default()
        };
        let page = D3D12_DRED_PAGE_FAULT_OUTPUT {
            PageFaultVA: 0x1234_5678_90ab,
            pHeadExistingAllocationNode: &allocation,
            ..Default::default()
        };
        let node = D3D12_AUTO_BREADCRUMB_NODE {
            pCommandListDebugNameW: private,
            pCommandQueueDebugNameW: private,
            BreadcrumbCount: 2,
            pLastBreadcrumbValue: &1,
            ..Default::default()
        };
        let crumbs = D3D12_DRED_AUTO_BREADCRUMBS_OUTPUT { pHeadAutoBreadcrumbNode: &node };
        let failed = || windows::core::Error::new(HRESULT(0x8000_4005u32 as i32), "private_account");
        let markers = Mutex::new(BTreeMap::new());
        let _busy = markers.lock().unwrap();
        let mut text = String::new();
        // SAFETY: all nodes, names and counters are live across both reports.
        unsafe {
            append_dred(&mut text, Ok(page), Err(failed()), &markers);
            assert!(text.contains("DRED page fault VA 0x1234567890ab") && text.contains("existing allocation kinds: 42"), "{text}");
            assert!(text.contains("recently freed allocation kinds: none") && text.contains("breadcrumbs unavailable (0x80004005)"), "{text}");
            assert!(!text.contains("private"), "{text}");
            text.clear();
            append_dred(&mut text, Err(failed()), Ok(crumbs), &markers);
            assert!(text.contains("page fault unavailable (0x80004005)") && text.contains("1 partial") && text.contains("1 of 2"), "{text}");
            assert!(!text.contains("private"), "{text}");
        }
    }

    #[test]
    fn missing_addresses_and_cyclic_dred_chains_are_bounded() {
        let mut allocation = D3D12_DRED_ALLOCATION_NODE { AllocationType: D3D12_DRED_ALLOCATION_TYPE(42), ..Default::default() };
        allocation.pNext = &allocation;
        let mut page = D3D12_DRED_PAGE_FAULT_OUTPUT { pHeadRecentFreedAllocationNode: &allocation, ..Default::default() };
        let mut node = D3D12_AUTO_BREADCRUMB_NODE { BreadcrumbCount: 2, pLastBreadcrumbValue: &1, ..Default::default() };
        node.pNext = &node;
        // SAFETY: both chains refer back to their own live node. Neither has a history.
        unsafe {
            assert_eq!(fault(&page), "; DRED page fault VA unavailable");
            page.PageFaultVA = 1;
            let report = fault(&page);
            assert_eq!(report.matches(" 42").count(), 12);
            assert!(report.ends_with(" ..."));
            let report = progress(&node, &BTreeMap::new());
            assert!(report.contains(&format!("{MAX_LISTS} partial")) && report.contains("(truncated)"), "{report}");
            assert_eq!(report.matches("1 of 2").count(), MAX_DETAILS);
        }
    }

    #[test]
    fn hardware_diagnostics_are_distinct_from_named_markers() {
        for (value, faults, history, markers) in [
            (None, false, false, false),
            (Some(" 0 "), false, false, false),
            (Some(""), false, false, false),
            (Some("OFF"), false, false, false),
            (Some("faults"), true, false, false),
            (Some(" HW "), true, true, false),
            (Some("1"), true, true, true),
            (Some("full"), true, true, true),
        ] {
            let mode = record(value);
            assert_eq!((mode != Record::Off, mode.breadcrumbs(), mode.markers()), (faults, history, markers), "{value:?}");
        }
    }

    #[test]
    fn the_name_of_the_command_the_card_was_at_is_found() {
        const M: D3D12_AUTO_BREADCRUMB_OP = D3D12_AUTO_BREADCRUMB_OP_SETMARKER;
        const D: D3D12_AUTO_BREADCRUMB_OP = D3D12_AUTO_BREADCRUMB_OP_DISPATCH;
        const B: D3D12_AUTO_BREADCRUMB_OP = D3D12_AUTO_BREADCRUMB_OP_BARRIER;
        let names: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let history = [M, D, B, M, D, M, D, D, B, M, D];
        // At the second dispatch of "c", which "b" may still run beside; the markers' own places count as what they stand for.
        for done in [6, 7] {
            let says = at(&history, &names, done);
            assert!(says.contains("commands 3..8") && says.contains("of \"c\"") && says.contains("[1 b] [2 HERE c]") && !says.contains(" d]"), "{says}");
        }
        assert!(at(&history, &names, 10).contains("[3 HERE d]"));
        // A barrier between a marker and its command: the name is still told.
        assert!(at(&[M, B, D, D], &names[..1], 2).contains("[0 HERE a]"));
    }

    #[test]
    fn a_later_marker_cannot_name_an_earlier_operation() {
        let dispatch = D3D12_AUTO_BREADCRUMB_OP_DISPATCH;
        let ops = [dispatch, D3D12_AUTO_BREADCRUMB_OP_BARRIER, D3D12_AUTO_BREADCRUMB_OP_SETMARKER, dispatch];
        let names = ["later".to_string()];
        assert!(!at(&ops, &names, 1).contains("later"));
        assert!(at(&ops, &names, 3).contains("[0 HERE later]"));
        assert!(!at(&ops, &["old".into(), "extra".into()], 3).contains("old"));
        assert!(at(&ops, &[], 3).contains("no matching marker"));
    }

    #[test]
    fn full_diagnostics_keep_progress_even_without_names_or_history() {
        let ops = [D3D12_AUTO_BREADCRUMB_OP_DISPATCH; 2];
        let lists = BTreeMap::new();
        let mut node = D3D12_AUTO_BREADCRUMB_NODE {
            BreadcrumbCount: 2,
            pCommandHistory: ops.as_ptr(),
            pLastBreadcrumbValue: &1,
            ..Default::default()
        };
        // SAFETY: all nodes, counters and the two-command history are live for each call.
        unsafe {
            assert!(progress(std::ptr::null(), &lists).contains("no command lists"));
            let first = progress(&node, &lists);
            assert!(first.contains("1 of 2") && first.contains("no matching marker"), "{first}");
            node.pCommandHistory = std::ptr::null();
            assert!(progress(&node, &lists).contains("no command history"));
            let zero = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: &0, pNext: &node, ..node.clone() };
            let complete = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: &2, pNext: &zero, ..node.clone() };
            let missing = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: std::ptr::null(), pNext: &complete, ..node.clone() };
            let overrun = D3D12_AUTO_BREADCRUMB_NODE { pLastBreadcrumbValue: &3, pNext: &missing, ..node.clone() };
            let report = progress(&overrun, &lists);
            assert!(!report.contains("PC renderer's lists"), "{report}");
            assert!(report.contains("1 partial, 1 complete, 1 without progress, 2 with unknown progress"), "{report}");
            node.BreadcrumbCount = 65_537;
            assert!(progress(&node, &lists).contains("history wrapped"));
        }
    }
}
