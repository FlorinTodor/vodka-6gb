// VODKA Continued, 2026-12-29. Share Normal's Game UI through Native task blocks.
//! Async operations used by shared runtime services. Only the Native task queue owns the caller's block.
#![allow(non_snake_case)]

use super::{CALLS, E_INVALIDARG, HRESULT, Outcome, S_OK, State, c_void, lock, register, size};
use windows::Win32::Foundation::E_FAIL;

pub use super::Block as AsyncBlock;
pub const E_ABORT: i32 = super::E_ABORT.0;
pub const E_ILLEGAL_METHOD_CALL: i32 = super::E_ILLEGAL_METHOD_CALL.0;

pub fn XAsyncGetStatus(block: *mut AsyncBlock, wait: bool) -> i32 {
    super::status(block, wait).0
}

pub(super) struct Bytes {
    identity: usize,
    data: Vec<u8>,
}

fn result_bytes(identity: usize, data: Vec<u8>) -> Outcome {
    let len = data.len();
    if len == 0 {
        Outcome::nothing()
    } else {
        Outcome::sized(Bytes { identity, data }, len)
    }
}

pub fn finished(block: *mut AsyncBlock, identity: *const c_void, hr: i32) -> i32 {
    finished_with(block, identity, if hr < 0 { Err(hr) } else { Ok(Vec::new()) })
}

pub fn finished_with(block: *mut AsyncBlock, identity: *const c_void, result: Result<Vec<u8>, i32>) -> i32 {
    let call = match register(block, true) {
        Ok(call) => call,
        Err(error) => return error.0,
    };
    if call.take() {
        call.finish(result.map(|data| result_bytes(identity as usize, data)).map_err(HRESULT));
    }
    S_OK.0
}

pub fn bytes(port: u16) -> Vec<u8> {
    port.to_ne_bytes().to_vec()
}

pub fn result<T>(block: *mut AsyncBlock, identity: *const c_void, out: *mut T) -> i32 {
    XAsyncGetResult(block, identity, size_of::<T>(), out.cast(), std::ptr::null_mut())
}

pub fn pending_with(
    block: *mut AsyncBlock,
    identity: *const c_void,
    work: impl FnOnce() -> Result<Vec<u8>, i32> + Send + 'static,
) -> i32 {
    spawn_with(block, identity, work, |job| std::thread::Builder::new().name("Game UI".into()).spawn(job).map(drop))
}

fn spawn_with(
    block: *mut AsyncBlock,
    identity: *const c_void,
    work: impl FnOnce() -> Result<Vec<u8>, i32> + Send + 'static,
    spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> i32 {
    let call = match register(block, true) {
        Ok(call) => call,
        Err(hr) => return hr.0,
    };
    let worker = call.clone();
    let identity = identity as usize;
    let launched = spawn(Box::new(move || {
        // As in Normal's xasync::spawn_pending_with, cancellation can release
        // the block while the dialog is open. Claim the original call only
        // after the worker is done and never look it up by block address.
        if !matches!(*lock(&worker.state), State::Waiting) {
            return;
        }
        let result = work();
        if worker.take() {
            worker.finish(result.map(|data| result_bytes(identity, data)).map_err(HRESULT));
        }
    }));
    if launched.is_err() && call.take() {
        call.finish(Err(E_FAIL));
    }
    S_OK.0
}

pub fn XAsyncGetResultSize(block: *mut AsyncBlock, out: *mut usize) -> i32 {
    size(block, out).0
}

pub fn XAsyncGetResult(block: *mut AsyncBlock, identity: *const c_void, room: usize, buffer: *mut c_void, used: *mut usize) -> i32 {
    const TOO_SMALL: i32 = 0x8007_007A_u32 as i32;
    // Check the generation, type and room together. A caller may retry with
    // the right method or a larger buffer, consuming the result just once.
    let mut calls = lock(&CALLS);
    let mut len = 0;
    let hr = size(block, &mut len);
    if hr.is_err() {
        return hr.0;
    }
    if len != 0 {
        let Some(call) = calls.get(&(block as usize)) else { return E_ILLEGAL_METHOD_CALL };
        let state = lock(&call.state);
        let State::Over(Some(kept)) = &*state else { return E_ILLEGAL_METHOD_CALL };
        let Some(bytes) = kept.downcast_ref::<Bytes>() else { return E_INVALIDARG.0 };
        if bytes.identity != identity as usize || bytes.data.len() != len {
            return E_INVALIDARG.0;
        }
        if room < len || buffer.is_null() {
            return TOO_SMALL;
        }
        // SAFETY: the caller has room for len bytes, separate from the owned result.
        unsafe { buffer.cast::<u8>().copy_from_nonoverlapping(bytes.data.as_ptr(), len) };
        drop(state);
        calls.remove(&(block as usize));
    }
    if !used.is_null() {
        // SAFETY: the caller supplied a writable count.
        unsafe { used.write(len) };
    }
    hr.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{answered, cancel, close_queue, create_queue, next_of_queue, outcome, status, tests::block};
    use std::ptr::{null, null_mut};

    #[test]
    fn cancellation_wins_once_even_if_a_late_dialog_returns_after_reuse() {
        static DONE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        use std::sync::atomic::Ordering::SeqCst;
        extern "system" fn done(_: *mut AsyncBlock) {
            DONE.fetch_add(1, SeqCst);
        }
        let mut queue = null();
        assert_eq!(create_queue(0, 0, &mut queue), S_OK);
        let at = block(queue, null_mut(), Some(done));
        let (send, recv) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let mut worker = None;
        assert_eq!(spawn_with(at, null(), move || {
            send.send(()).unwrap();
            wait.recv().unwrap();
            Ok(vec![42, 0])
        }, |job| {
            worker = Some(std::thread::spawn(job));
            Ok(())
        }), 0);
        recv.recv().unwrap();
        assert_eq!(status(at, false), super::super::E_PENDING);
        assert_eq!(finished(at, null(), 0), E_INVALIDARG.0);
        assert_eq!(spawn_with(at, null(), || unreachable!(), |_| unreachable!()), E_INVALIDARG.0);
        cancel(at);
        cancel(at);
        assert_eq!(status(at, true).0, E_ABORT);
        assert_eq!(DONE.load(SeqCst), 0);
        assert!(next_of_queue(queue, 1, 0));
        assert_eq!(DONE.load(SeqCst), 1);
        assert_eq!(answered(at, Ok(Outcome::of(78u32))), S_OK);
        release.send(()).unwrap();
        worker.unwrap().join().unwrap();
        assert_eq!(outcome::<u32>(at), Ok(78));
        assert!(next_of_queue(queue, 1, 0));
        assert!(!next_of_queue(queue, 1, 0));
        assert_eq!(DONE.load(SeqCst), 2);
        close_queue(queue);
        // SAFETY: our block after both callbacks and the worker have returned.
        unsafe { drop(Box::from_raw(at)) };
    }

    #[test]
    fn a_fresh_block_can_replace_an_abandoned_native_result() {
        let at = block(null(), null_mut(), None);
        assert_eq!(answered(at, Ok(Outcome::of(42u32))), S_OK);
        // SAFETY: no work or callback remains. Reinitialize a block at the same address.
        unsafe {
            (*at).answer.store(0, std::sync::atomic::Ordering::Release);
            (*at).size.store(0, std::sync::atomic::Ordering::Release);
        }
        assert_eq!(finished(at, null(), 0), 0);
        assert_eq!(status(at, false), S_OK);
        // SAFETY: our block, no worker or callback.
        unsafe { drop(Box::from_raw(at)) };
    }

    #[test]
    fn failed_worker_launch_completes_unless_cancel_already_released_the_block() {
        let at = block(null(), null_mut(), None);
        for first in [false, true] {
            assert_eq!(spawn_with(at, null(), || unreachable!(), |_| {
                if first {
                    cancel(at);
                    assert_eq!(answered(at, Ok(Outcome::of(9u8))), S_OK);
                }
                Err(std::io::ErrorKind::Other.into())
            }), 0);
            if first {
                assert_eq!(outcome::<u8>(at), Ok(9));
            } else {
                assert_eq!(status(at, false), E_FAIL);
            }
        }
        // SAFETY: our block, with no worker or callback.
        unsafe { drop(Box::from_raw(at)) };
    }
}
