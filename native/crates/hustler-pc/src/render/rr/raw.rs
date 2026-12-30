// VODKA Continued, 2026-12-28. Beer by Foxhound via larp-more-better v0.8.1.
// Adapted from crates/larp-gpu/src/rrraw for Native. See native/NOTICE.md.
// Prepass lifetime by recompdev, https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/69a68df2fc9bf3bc81f4ddb73f27052fee35beef
// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-renderer raw reflection capture. A GPU resource pointer alone does
//! not identify a view, and a recorded dispatch alone does not prove a write.
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
};
use windows::Win32::Graphics::Dxgi::Common::*;

use super::{Guides, Pipeline, Request};
use crate::render::dlss::raw::{Frame, Ticket};
use crate::render::layouts;
use crate::render::textures::{Tex, Textures};
use crate::render::views::Views;

mod camera;
mod gpu;
mod indirect;
pub(in crate::render) use camera::Camera;
pub(in crate::render) use gpu::{DESCRIPTORS, Source};
pub(in crate::render) use indirect::Predicate;

type List = ID3D12GraphicsCommandList7;
type Resource = ID3D12Resource;
type Size = [u32; 2];
type Result<T> = std::result::Result<T, &'static str>;

pub(in crate::render) struct Context<'a> {
    pub device: &'a ID3D12Device,
    pub views: &'a Views,
    pub frame: Frame,
}

#[cfg(test)]
pub(in crate::render) fn empty_guides(device: &ID3D12Device, size: Size) -> Arc<Guides> {
    super::Outputs::default().get(device, size).expect("base guides")
}

// The pool belongs to one set of passes and therefore to one device.
// Limit retained allocation bytes as well as object count. Never limit live work.
const IDLE_PER_KEY: usize = 2;
const IDLE_TOTAL: usize = 16;
const IDLE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Key {
    Texture(Size, DXGI_FORMAT, bool),
    Buffer(u64, D3D12_HEAP_TYPE),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AllocationError {
    OutOfMemory,
    DeviceLost,
    Other,
}

impl From<windows::core::HRESULT> for AllocationError {
    fn from(code: windows::core::HRESULT) -> Self {
        match code {
            E_OUTOFMEMORY => Self::OutOfMemory,
            DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_HUNG | DXGI_ERROR_DEVICE_RESET => {
                Self::DeviceLost
            }
            _ => Self::Other,
        }
    }
}

struct Item<T> {
    key: Key,
    bytes: u64,
    value: T,
}

struct Idle<T> {
    size: Option<Size>,
    epoch: u64,
    items: Vec<Item<T>>,
}

struct RawPool<T>(Mutex<Idle<T>>);

impl<T> RawPool<T> {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Idle {
            size: None,
            epoch: 0,
            items: Vec::new(),
        })))
    }

    fn resize(&self, current: impl FnOnce() -> Option<Size>) {
        let mut idle = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Sample the active extent under the lock, so a delayed frame
        // callback cannot restore an old extent after a resize or disable.
        let size = current();
        if idle.size != size {
            idle.size = size;
            idle.epoch += 1;
            let stale = std::mem::take(&mut idle.items);
            drop(idle);
            drop(stale);
        }
    }

    fn checkout(
        self: &Arc<Self>,
        key: Key,
        producer: &Arc<Ticket>,
        mut create: impl FnMut() -> std::result::Result<(T, u64), AllocationError>,
    ) -> std::result::Result<Scratch<T>, AllocationError> {
        let (epoch, item) = {
            let mut idle = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let active = match key {
                Key::Texture(size, ..) => idle.size == Some(size),
                Key::Buffer(..) => idle.size.is_some(),
            };
            let hit = idle.items.iter().rposition(|i| i.key == key);
            (active.then_some(idle.epoch), hit.map(|i| idle.items.remove(i)))
        };
        // Never call the driver under the lock. A concurrent resize invalidates
        // the return even when the next view has the original dimensions.
        let item = match item {
            Some(item) => item,
            None => {
                let (value, bytes) = match create() {
                    Err(AllocationError::OutOfMemory) => {
                        let retired = {
                            let mut idle = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                            if epoch != Some(idle.epoch) {
                                return Err(AllocationError::OutOfMemory);
                            }
                            std::mem::take(&mut idle.items)
                        };
                        if retired.is_empty() {
                            return Err(AllocationError::OutOfMemory);
                        }
                        // Release idle resources before the one retry. Keep the
                        // original epoch even if a resize races the retry.
                        drop(retired);
                        create()?
                    }
                    result => result?,
                };
                Item { key, bytes, value }
            }
        };
        Ok(Scratch {
            item: Some(item),
            pool: self.clone(),
            epoch,
            producer: producer.clone(),
            readers: Mutex::new(Vec::new()),
        })
    }
}

// Frozen inputs can survive eviction and be read by several different lists.
// The last reference is necessary but insufficient: a failed or discarded
// list also drops its references. Only Flight::complete resolves these tickets.
pub(in crate::render) struct Scratch<T = Resource> {
    item: Option<Item<T>>,
    pool: Arc<RawPool<T>>,
    epoch: Option<u64>,
    producer: Arc<Ticket>,
    readers: Mutex<Vec<Arc<Ticket>>>,
}

impl<T> Scratch<T> {
    fn read_by(&self, list: &Arc<Ticket>) {
        if !Arc::ptr_eq(&self.producer, list) {
            let mut readers = self.readers.lock().unwrap_or_else(PoisonError::into_inner);
            if !readers.iter().any(|old| Arc::ptr_eq(old, list)) {
                readers.push(list.clone());
            }
        }
    }
}

impl<T> std::ops::Deref for Scratch<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.item.as_ref().expect("held until drop").value
    }
}

impl<T> Drop for Scratch<T> {
    fn drop(&mut self) {
        let Some(epoch) = self.epoch else { return };
        let readers = self.readers.get_mut().unwrap_or_else(PoisonError::into_inner);
        // An empty predicate is still a completed list. Its byte count was
        // read after the fence. A pending ticket has no such proof.
        if self.producer.ran().is_none() || readers.iter().any(|t| t.ran().is_none()) {
            return;
        }
        let Some(item) = self.item.take() else { return };
        let mut retired = Vec::new();
        let mut idle = self.pool.0.lock().unwrap_or_else(PoisonError::into_inner);
        if idle.epoch != epoch
            || item.bytes > IDLE_BYTES
            || idle.items.iter().filter(|i| i.key == item.key).count() >= IDLE_PER_KEY
        {
            return;
        }
        // Entries are ordered by return time. Make room for the current
        // working set without releasing driver references under the lock.
        let mut bytes = idle.items.iter().map(|i| i.bytes).sum::<u64>();
        while idle.items.len() >= IDLE_TOTAL || item.bytes > IDLE_BYTES - bytes {
            let oldest = idle.items.remove(0);
            bytes -= oldest.bytes;
            retired.push(oldest);
        }
        idle.items.push(item);
        drop(idle);
        drop(retired);
    }
}

#[cfg(test)]
mod pool_tests {
    use super::*;
    use crate::render::dlss::raw::Flight;

    const SIZE: Size = [640, 360];
    const TEXTURE: Key = Key::Texture(SIZE, DXGI_FORMAT_R16_FLOAT, false);
    const BUFFER: Key = Key::Buffer(8, D3D12_HEAP_TYPE_DEFAULT);

    fn pool() -> Arc<RawPool<usize>> {
        let pool = RawPool::new();
        pool.resize(|| Some(SIZE));
        pool
    }

    fn count(pool: &RawPool<usize>) -> usize {
        pool.0.lock().unwrap().items.len()
    }

    #[test]
    fn exact_keys_and_last_reference_control_reuse() {
        let pool = pool();
        let work = Flight::default();
        let get = |key, id| pool.checkout(key, &work.ticket, || Ok((id, 1))).unwrap();
        let first = Arc::new(get(TEXTURE, 1));
        let held = first.clone();
        work.complete();
        drop(first);
        assert_eq!(count(&pool), 0);
        drop(held);
        pool.resize(|| Some(SIZE));
        for key in [
            Key::Texture([641, 360], DXGI_FORMAT_R16_FLOAT, false),
            Key::Texture([640, 361], DXGI_FORMAT_R16_FLOAT, false),
            Key::Texture(SIZE, DXGI_FORMAT_R8_UNORM, false),
            Key::Texture(SIZE, DXGI_FORMAT_R16_FLOAT, true),
        ] {
            assert_eq!(*get(key, 2), 2);
        }
        assert_eq!(*get(TEXTURE, 3), 1);
        drop(get(BUFFER, 4));
        assert_eq!(*get(Key::Buffer(4, D3D12_HEAP_TYPE_DEFAULT), 5), 5);
        assert_eq!(*get(Key::Buffer(8, D3D12_HEAP_TYPE_READBACK), 6), 6);
        assert_eq!(*get(BUFFER, 7), 4);
    }

    #[test]
    fn every_producer_and_reader_must_have_crossed_its_fence() {
        for (produced, consumed) in [(false, false), (false, true), (true, false), (true, true)] {
            let pool = pool();
            let producer = Flight::default();
            let reader = Flight::default();
            let other = Flight::default();
            let item = pool.checkout(TEXTURE, &producer.ticket, || Ok((1, 1))).unwrap();
            item.read_by(&producer.ticket);
            item.read_by(&reader.ticket);
            item.read_by(&other.ticket);
            reader.complete();
            producer.ticket.submitted(0);
            other.ticket.submitted(2);
            if produced {
                producer.complete();
            }
            if consumed {
                other.complete();
            }
            drop(item);
            assert_eq!(count(&pool), usize::from(produced && consumed));
        }
        let pool = pool();
        let discarded = Arc::default();
        drop(pool.checkout(BUFFER, &discarded, || Ok((1, 1))).unwrap());
        assert_eq!(count(&pool), 0);
        let predicate = Arc::new(Ticket::default());
        let value = pool.checkout(BUFFER, &predicate, || Ok((2, 1))).unwrap();
        predicate.finish_predicate(false);
        drop(value);
        assert_eq!(count(&pool), 1);
    }

    #[test]
    fn resize_and_disable_reject_late_returns_even_after_reactivation() {
        for next in [Some([320, 180]), None] {
            let pool = pool();
            let work = Flight::default();
            let get = |key| pool.checkout(key, &work.ticket, || Ok((1, 1))).unwrap();
            let delayed = [get(BUFFER), get(TEXTURE)];
            let ready = [get(BUFFER), get(TEXTURE)];
            work.complete();
            drop(ready);
            assert_eq!(count(&pool), 2);
            pool.resize(|| next);
            assert_eq!(count(&pool), 0);
            drop(get(TEXTURE));
            if next.is_none() {
                drop(get(BUFFER));
            }
            assert_eq!(count(&pool), 0);
            pool.resize(|| Some(SIZE));
            drop(delayed);
            assert_eq!(count(&pool), 0);
        }
    }

    #[test]
    fn a_reused_item_needs_a_new_fence_and_an_in_progress_allocation_keeps_its_epoch() {
        let pool = pool();
        let first = Flight::default();
        let item = pool.checkout(BUFFER, &first.ticket, || Ok((1, 1))).unwrap();
        first.complete();
        drop(item);

        let second = Flight::default();
        let reused = pool.checkout(BUFFER, &second.ticket, || panic!("expected reuse")).unwrap();
        drop(reused);
        assert_eq!(count(&pool), 0);

        let late = pool.checkout(BUFFER, &second.ticket, || {
            pool.resize(|| None);
            pool.resize(|| Some(SIZE));
            Ok((2, 1))
        }).unwrap();
        second.complete();
        drop(late);
        assert_eq!(count(&pool), 0);
    }

    const MIB: u64 = 1024 * 1024;

    fn idle_ids(pool: &RawPool<usize>) -> Vec<usize> {
        pool.0.lock().unwrap().items.iter().map(|i| i.value).collect()
    }

    #[test]
    fn a_new_key_displaces_cold_resources_and_then_reuses_its_allocation() {
        let pool = pool();
        let work = Flight::default();
        let old = || pool.checkout(TEXTURE, &work.ticket, || Ok((1, 32 * MIB))).unwrap();
        let pair = [old(), old()];
        work.complete();
        drop(pair);
        assert_eq!(count(&pool), 2);

        let next = Key::Texture(SIZE, DXGI_FORMAT_R8_UNORM, true);
        let mut created = 0;
        for _ in 0..120 {
            let frame = Flight::default();
            let item = pool.checkout(next, &frame.ticket, || {
                created += 1;
                Ok((2, 8 * MIB))
            }).unwrap();
            frame.complete();
            drop(item);
        }
        assert_eq!(created, 1);
        assert_eq!(idle_ids(&pool), [1, 2]);
        let idle = pool.0.lock().unwrap();
        assert_eq!(idle.items.iter().map(|i| i.bytes).sum::<u64>(), 40 * MIB);
    }

    #[test]
    fn checkout_preserves_return_order_and_the_oldest_entry_leaves_first() {
        let pool = pool();
        let work = Flight::default();
        let get = |id| {
            let key = Key::Buffer(id as u64, D3D12_HEAP_TYPE_READBACK);
            pool.checkout(key, &work.ticket, || Ok((id, 1))).unwrap()
        };
        work.complete();
        for id in 1..=IDLE_TOTAL {
            drop(get(id));
        }
        drop(get(1));
        drop(get(IDLE_TOTAL + 1));
        let expected: Vec<_> = (3..=IDLE_TOTAL).chain([1, IDLE_TOTAL + 1]).collect();
        assert_eq!(idle_ids(&pool), expected);
    }

    #[test]
    fn an_over_budget_working_set_stays_bounded_without_touching_live_items() {
        let pool = pool();
        let work = Flight::default();
        let get = |id, bytes| {
            let key = Key::Buffer(id, D3D12_HEAP_TYPE_READBACK);
            pool.checkout(key, &work.ticket, || Ok((id as usize, bytes))).unwrap()
        };
        let held = get(4, MIB);
        work.complete();
        // A full cycle is 65 MiB. Two of the three fit at any time.
        for _ in 0..5 {
            drop(get(1, 32 * MIB));
            drop(get(2, 32 * MIB));
            assert_eq!(idle_ids(&pool), [1, 2]);
            drop(get(3, MIB));
            assert_eq!(idle_ids(&pool), [2, 3]);
        }
        assert_eq!(*held, 4);
        drop(held);
        assert_eq!(idle_ids(&pool), [2, 3, 4]);
        drop(get(5, IDLE_BYTES));
        assert_eq!(idle_ids(&pool), [5]);
    }

    #[test]
    fn ineligible_returns_cannot_displace_an_idle_entry() {
        let pool = pool();
        let work = Flight::default();
        let get = |key, id, bytes| pool.checkout(key, &work.ticket, || Ok((id, bytes))).unwrap();
        let late = get(TEXTURE, 1, IDLE_BYTES);
        pool.resize(|| None);
        pool.resize(|| Some(SIZE));
        let oversized = get(TEXTURE, 2, IDLE_BYTES + 1);
        let pending = get(TEXTURE, 3, IDLE_BYTES);
        let reader = Flight::default();
        pending.read_by(&reader.ticket);
        let excess = get(BUFFER, 4, 32 * MIB);
        let pair = [get(BUFFER, 5, 32 * MIB), get(BUFFER, 6, 32 * MIB)];
        work.complete();
        drop(pair);
        drop(late);
        drop(oversized);
        drop(pending);
        drop(excess);
        assert_eq!(idle_ids(&pool), [5, 6]);
    }

    #[test]
    fn oom_releases_idle_resources_outside_the_lock_before_one_retry() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

        struct Probe {
            pool: std::sync::Weak<RawPool<Probe>>,
            drops: Arc<AtomicUsize>,
        }
        impl Drop for Probe {
            fn drop(&mut self) {
                if let Some(pool) = self.pool.upgrade() {
                    assert!(pool.0.try_lock().is_ok());
                }
                self.drops.fetch_add(1, Relaxed);
            }
        }

        let pool = RawPool::new();
        pool.resize(|| Some(SIZE));
        let drops = Arc::new(AtomicUsize::new(0));
        let probe = || Probe { pool: Arc::downgrade(&pool), drops: drops.clone() };
        let work = Flight::default();
        let old = || pool.checkout(TEXTURE, &work.ticket, || Ok((probe(), 32 * MIB))).unwrap();
        let live = old();
        let pair = [old(), old()];
        let replaced = old();
        work.complete();
        drop(replaced);
        drop(pair);
        assert_eq!(drops.load(Relaxed), 1);

        let mut calls = 0;
        let result = pool.checkout(BUFFER, &work.ticket, || {
            calls += 1;
            if calls == 1 {
                return Err(E_OUTOFMEMORY.into());
            }
            assert!(pool.0.try_lock().unwrap().items.is_empty());
            assert_eq!(drops.load(Relaxed), 3);
            Ok((probe(), IDLE_BYTES))
        }).unwrap();
        assert_eq!(calls, 2);
        drop(result);
        assert_eq!(pool.0.lock().unwrap().items.len(), 1);
        drop(live);
        assert_eq!(drops.load(Relaxed), 4);
    }

    #[test]
    fn a_resize_during_oom_retry_invalidates_the_original_checkout() {
        let pool = pool();
        let work = Flight::default();
        work.complete();
        drop(pool.checkout(BUFFER, &work.ticket, || Ok((1, 1))).unwrap());
        let mut calls = 0;
        let late = pool.checkout(TEXTURE, &work.ticket, || {
            calls += 1;
            if calls == 1 {
                return Err(E_OUTOFMEMORY.into());
            }
            pool.resize(|| Some([321, 180]));
            pool.resize(|| Some(SIZE));
            Ok((2, 1))
        }).unwrap();
        assert_eq!(calls, 2);
        drop(late);
        assert_eq!(count(&pool), 0);
    }

    #[test]
    fn a_resize_during_the_first_oom_does_not_drain_or_retry_the_new_epoch() {
        let pool = pool();
        let work = Flight::default();
        work.complete();
        let mut calls = 0;
        let result = pool.checkout(TEXTURE, &work.ticket, || {
            calls += 1;
            pool.resize(|| None);
            pool.resize(|| Some(SIZE));
            let fresh = pool.checkout(BUFFER, &work.ticket, || Ok((44, 8 * MIB))).unwrap();
            drop(fresh);
            Err(E_OUTOFMEMORY.into())
        });
        assert_eq!(result.err(), Some(AllocationError::OutOfMemory));
        assert_eq!(calls, 1);
        assert_eq!(idle_ids(&pool), [44]);

        // An inactive checkout (epoch = None) must also leave an active pool intact on OOM.
        let inactive_pool = RawPool::new();
        let mut inactive_calls = 0;
        let inactive_result = inactive_pool.checkout(TEXTURE, &work.ticket, || {
            inactive_calls += 1;
            inactive_pool.resize(|| Some(SIZE));
            let fresh = inactive_pool.checkout(BUFFER, &work.ticket, || Ok((77, 8 * MIB))).unwrap();
            drop(fresh);
            Err(E_OUTOFMEMORY.into())
        });
        assert_eq!(inactive_result.err(), Some(AllocationError::OutOfMemory));
        assert_eq!(inactive_calls, 1);
        assert_eq!(idle_ids(&inactive_pool), [77]);
    }

    #[test]
    fn device_loss_and_other_errors_neither_drain_nor_retry() {
        let pool = pool();
        let work = Flight::default();
        work.complete();
        drop(pool.checkout(BUFFER, &work.ticket, || Ok((1, 1))).unwrap());
        for (code, expected) in [
            (DXGI_ERROR_DEVICE_REMOVED, AllocationError::DeviceLost),
            (DXGI_ERROR_DEVICE_HUNG, AllocationError::DeviceLost),
            (DXGI_ERROR_DEVICE_RESET, AllocationError::DeviceLost),
            (windows::Win32::Foundation::E_FAIL, AllocationError::Other),
        ] {
            let mut calls = 0;
            let result = pool.checkout(TEXTURE, &work.ticket, || {
                calls += 1;
                Err(code.into())
            });
            assert_eq!(result.err(), Some(expected));
            assert_eq!(calls, 1);
            assert_eq!(idle_ids(&pool), [1]);
        }
    }

    #[test]
    fn oom_requires_idle_entries_and_never_retries_twice() {
        let pool = pool();
        let work = Flight::default();
        work.complete();
        for expected in [1, 2] {
            if expected == 2 {
                drop(pool.checkout(BUFFER, &work.ticket, || Ok((1, 1))).unwrap());
            }
            let mut calls = 0;
            let result = pool.checkout(TEXTURE, &work.ticket, || {
                calls += 1;
                Err(E_OUTOFMEMORY.into())
            });
            assert_eq!(result.err(), Some(AllocationError::OutOfMemory));
            assert_eq!(calls, expected);
            assert_eq!(count(&pool), 0);
        }
    }

    #[test]
    fn idle_limits_never_block_allocation_or_retain_overflow() {
        let pool = pool();
        let work = Flight::default();
        let get = |key, bytes| pool.checkout(key, &work.ticket, || Ok((1, bytes))).unwrap();
        let many: Vec<_> = (0..IDLE_PER_KEY + 1).map(|_| get(BUFFER, 1)).collect();
        work.complete();
        drop(many);
        assert_eq!(count(&pool), IDLE_PER_KEY);
        for n in 1..=IDLE_TOTAL + 1 {
            drop(get(Key::Buffer(n as u64, D3D12_HEAP_TYPE_READBACK), 1));
        }
        assert_eq!(count(&pool), IDLE_TOTAL);
        pool.resize(|| Some([321, 180]));
        drop(get(BUFFER, IDLE_BYTES + 1));
        assert_eq!(count(&pool), 0);
        drop(get(BUFFER, IDLE_BYTES));
        drop(get(Key::Buffer(4, D3D12_HEAP_TYPE_READBACK), 1));
        assert_eq!(count(&pool), 1);
        assert!(pool.checkout(TEXTURE, &work.ticket, || Err(AllocationError::Other)).is_err());
    }
}

pub(in crate::render) struct Passes {
    device: ID3D12Device,
    pool: Arc<RawPool<Resource>>,
    clock: Resource,
    next: std::sync::atomic::AtomicU32,
    indirect: Pipeline,
    mask: Pipeline,
    energy: Pipeline,
    layers: Pipeline,
    distance: Pipeline,
    water: Pipeline,
    glass: Pipeline,
}

impl Passes {
    pub fn resize(&self, current: impl FnOnce() -> Option<Size>) {
        self.pool.resize(current);
    }

    fn scratch(&self, key: Key, producer: &Arc<Ticket>) -> Result<Scratch> {
        self.pool.checkout(key, producer, || allocate(&self.device, key))
            .map_err(|_| match key {
                Key::Texture(..) => "raw reflection texture allocation failed",
                Key::Buffer(..) => "raw reflection buffer allocation failed",
            })
    }

    pub fn new(device: &ID3D12Device) -> std::result::Result<Self, String> {
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
        // SAFETY: the options structure and its exact size match the feature query.
        unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS3,
                std::ptr::from_mut(&mut options).cast(),
                std::mem::size_of_val(&options) as u32,
            )
        }.map_err(crate::d3d::err("raw reflection graphics clock"))?;
        if !options.WriteBufferImmediateSupportFlags.contains(D3D12_COMMAND_LIST_SUPPORT_FLAG_DIRECT) {
            return Err("raw reflections require graphics queue immediate writes".to_owned());
        }
        macro_rules! pass {
            ($name:literal) => {
                Pipeline::from_code(
                    device,
                    include_bytes!(concat!(env!("OUT_DIR"), "/rr_raw_", $name, ".dxil")),
                )?
            };
        }
        Ok(Self {
            device: device.clone(),
            pool: RawPool::new(),
            clock: crate::render::sheet::buffer(device, 4, D3D12_HEAP_TYPE_DEFAULT)?,
            next: std::sync::atomic::AtomicU32::new(1),
            indirect: pass!("indirect"),
            mask: pass!("mask"),
            energy: pass!("energy"),
            layers: pass!("layers"),
            distance: pass!("distance"),
            water: pass!("water"),
            glass: pass!("glass"),
        })
    }
}

fn run(
    p: &Pipeline,
    views: &Views,
    list: &List,
    first: u32,
    words: &[u32],
    [w, h]: Size,
    tile: u32,
) {
    // SAFETY: the root signature is embedded in each shared shader. Its table
    // follows the constants and occupies this list's contiguous ring slots.
    unsafe {
        list.SetComputeRootSignature(&p.root);
        list.SetPipelineState(&p.state);
        list.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
        list.SetComputeRootDescriptorTable(1, views.card(first));
        list.Dispatch(w.div_ceil(tile), h.div_ceil(tile), 1);
    }
}

/// The title object and actual typed view at a dispatch.
#[derive(Clone)]
pub(in crate::render) struct Surface {
    pub tex: Arc<Tex>,
    pub object: usize,
    pub view: [u32; 10],
}

impl Surface {
    pub fn checked(
        object: usize,
        tex: Arc<Tex>,
        desc: Option<[u32; 10]>,
        write: bool,
    ) -> Option<Self> {
        let (view, part) = tex.view(desc.as_ref(), write)?;
        if !super::flat(&tex)
            || tex.title.mips != 1
            || tex.in_place.is_some()
            || view[1] != 4
            || part.first_mip != 0
            || part.first_slice != 0
            || part.plane != 0
            || part.mips != 1
            || part.slices != 1
            || tex.twins.iter().any(Option::is_some)
            || (write && tex.flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 as u32 == 0)
        {
            return None;
        }
        Some(Self { tex, object, view })
    }

    pub fn matches(&self, size: Size, formats: &[u32]) -> bool {
        self.tex.title.width == u64::from(size[0])
            && self.tex.title.height == size[1]
            && formats.contains(&self.view[0])
    }

    pub fn current(&self, textures: &Textures) -> bool {
        textures
            .get(self.object)
            .is_some_and(|t| Arc::ptr_eq(&self.tex, &t))
    }

    pub fn same(&self, other: &Self) -> bool {
        self.object == other.object && Arc::ptr_eq(&self.tex, &other.tex)
    }

    pub fn snapshot(&self, passes: &Passes, list: &List, producer: &Arc<Ticket>) -> Result<Frozen> {
        // Only whole, single-plane, non-aliased resources are accepted here.
        // Channel reinterpretations and array slices need explicit copy views.
        if self.tex.planes != 1 {
            return Err("raw reflection input has multiple planes");
        }
        let size = [self.tex.title.width as u32, self.tex.title.height];
        let format = DXGI_FORMAT(self.tex.format as i32);
        let target = passes.scratch(Key::Texture(size, format, false), producer)?;
        // Both a new texture and a completed snapshot start in COMMON.
        // Explicitly bracket the copy even when predication skips the write.
        transition(list, &target, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
        // SAFETY: the tracker brought the source to COMMON. The destination
        // has the same shape and format and is now in COPY_DEST.
        unsafe { list.CopyResource(&*target, &self.tex.resource) };
        transition(
            list,
            &target,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COMMON,
        );
        Ok(Frozen {
            resource: Arc::new(target),
            format: self.view[0],
        })
    }
}

pub(in crate::render) fn transition(
    list: &List,
    resource: &Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) {
    use std::mem::ManuallyDrop;
    let mut change = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: ManuallyDrop::new(Some(resource.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    };
    // SAFETY: the transition is the active union member and owns exactly one
    // cloned reference. The producer and the consuming list both keep it.
    unsafe {
        list.ResourceBarrier(std::slice::from_ref(&change));
        let mut transition = ManuallyDrop::take(&mut change.Anonymous.Transition);
        ManuallyDrop::drop(&mut transition.pResource);
    }
}

fn texture_desc([w, h]: Size, format: DXGI_FORMAT, writable: bool) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(w),
        Height: h,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Flags: if writable {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        } else {
            D3D12_RESOURCE_FLAG_NONE
        },
        ..Default::default()
    }
}

fn allocate(
    device: &ID3D12Device,
    key: Key,
) -> std::result::Result<(Resource, u64), AllocationError> {
    // Keep the HRESULT for both resource kinds. The contact sheet helper
    // turns buffer failures into display strings.
    let (desc, kind, state) = match key {
        Key::Texture(size, format, writable) => (
            texture_desc(size, format, writable),
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COMMON,
        ),
        Key::Buffer(bytes, kind) => {
            let (flags, state) = if kind == D3D12_HEAP_TYPE_READBACK {
                (D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)
            } else {
                (D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)
            };
            (crate::render::space::buffer_desc(bytes, flags), kind, state)
        }
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let mut resource: Option<Resource> = None;
    // SAFETY: a private resource described by these stack values.
    unsafe {
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut resource)
    }
    .map_err(|error| AllocationError::from(error.code()))?;
    let resource = resource.ok_or(AllocationError::Other)?;
    // SAFETY: query the allocation of this exact, newly created resource.
    let info = unsafe { device.GetResourceAllocationInfo(0, &[resource.GetDesc()]) };
    Ok((resource, info.SizeInBytes))
}

#[derive(Clone)]
pub(in crate::render) struct Frozen {
    pub resource: Arc<Scratch>,
    format: u32,
}

fn srv(format: u32) -> [u32; 10] {
    [
        format,
        4,
        D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
    ]
}

impl Frozen {
    fn bind(&self, views: &Views, slot: u32, consumer: &Arc<Ticket>) {
        self.resource.read_by(consumer);
        views.texture(slot, &self.resource, Some(&srv(self.format)), false);
    }
}

#[derive(Clone)]
pub(in crate::render) struct Produced<T> {
    pub ticket: Arc<Ticket>,
    pub data: T,
}

impl<T> Produced<T> {
    pub fn ordered(&self, consumer: &Ticket, compute: bool) -> bool {
        self.ticket.precedes(consumer, compute)
    }
}

#[derive(Clone)]
pub(in crate::render) struct Trace {
    pub depth: Surface,
    pub camera: Camera,
    pub distance: Frozen,
    pub owners: Frozen,
    pub stamp: Arc<Scratch>,
}

#[derive(Clone)]
pub(in crate::render) struct Water {
    pub surface: Frozen,
    pub depth: Frozen,
    pub hit: Frozen,
    pub bias: f32,
}

#[derive(Clone)]
pub(in crate::render) struct Glass {
    pub layer: Frozen,
    pub hit: Frozen,
    pub owners: Frozen,
}

#[derive(Clone)]
pub(in crate::render) struct Rays {
    pub source: Surface,
    pub culled: Option<Frozen>,
}

// Predication skips GPU commands only. Preserve the preceding value until
// the fence also tells the CPU whether the conditional write or take ran.
pub(in crate::render) struct Recorded<T> {
    current: Option<T>,
    pending: Vec<(Arc<Ticket>, Option<T>)>,
}

impl<T> Default for Recorded<T> {
    fn default() -> Self {
        Self { current: None, pending: Vec::new() }
    }
}

impl<T> Recorded<T> {
    pub fn set(&mut self, condition: Option<&Arc<Ticket>>, value: Option<T>) {
        if let Some(ticket) = condition {
            self.pending.push((ticket.clone(), value));
        } else {
            self.pending.clear();
            self.current = value;
        }
    }

    fn get(&self) -> Result<Option<&T>> {
        for (ticket, value) in self.pending.iter().rev() {
            match ticket.ran() {
                Some(true) => return Ok(value.as_ref()),
                Some(false) => continue,
                None => return Err("An indirect reflection producer is still pending."),
            }
        }
        Ok(self.current.as_ref())
    }

    fn take(&mut self, condition: Option<&Arc<Ticket>>) -> Result<Option<T>> where T: Clone {
        let value = self.get()?.cloned();
        if value.is_some() {
            self.set(condition, None);
        }
        Ok(value)
    }
}

#[test]
fn an_empty_indirect_dispatch_preserves_the_last_valid_producer() {
    for ran in [false, true] {
        let mut record = Recorded::default();
        let gate = Arc::new(Ticket::default());
        record.set(None, Some(17));
        assert_eq!(record.take(Some(&gate)), Ok(Some(17)));
        assert!(record.get().is_err());
        gate.finish_predicate(ran);
        assert_eq!(record.take(None), Ok((!ran).then_some(17)));
        assert_eq!(record.take(None), Ok(None));
        record.set(None, Some(19));
        record.set(Some(&gate), Some(23));
        assert_eq!(record.take(None), Ok(Some(if ran { 23 } else { 19 })));
    }
}

#[derive(Default)]
pub(in crate::render) struct Observed {
    pub rays: Recorded<Produced<Rays>>,
    pub material: Recorded<Arc<Ticket>>,
    pub energy: Recorded<Arc<Ticket>>,
    pub water: Recorded<Produced<Water>>,
    pub owners: Recorded<Produced<Frozen>>,
    pub glass: Recorded<Produced<Glass>>,
    pub traces: Vec<Produced<Trace>>,
}

#[derive(Default)]
pub(in crate::render) struct State {
    frames: Mutex<Vec<(Frame, Size, Observed)>>,
}

impl State {
    pub fn advance(&self, present: u64) {
        // Also handle stand-down without a reset and passes installed after
        // the size callback. Do this before the disarmed fast path.
        if let Some(passes) = crate::render::dlss::raw::passes() {
            passes.resize(|| crate::render::dlss::raw::size().filter(|_| crate::settings::raw_running()));
        }
        if !crate::settings::raw_armed() {
            return;
        }
        let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        if !crate::settings::raw_running() {
            frames.clear();
        } else {
            let now = Frame::now(present);
            frames.retain(|(frame, ..)| now.accepts(*frame));
        }
    }

    pub fn note(&self, key: Frame, size: Size, note: impl FnOnce(&mut Observed)) {
        let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        if key != Frame::now(key.present) {
            return;
        }
        if let Some((_, _, frame)) = frames.iter_mut().find(|(f, s, _)| *f == key && *s == size) {
            note(frame);
        } else if frames.len() < 8 {
            let mut frame = Observed::default();
            note(&mut frame);
            frames.push((key, size, frame));
        }
    }

    fn with_rays<T>(&self, key: Frame, size: Size, use_rays: impl FnOnce(&mut Recorded<Produced<Rays>>) -> Result<T>) -> Result<Option<T>> {
        let mut frames = self.frames.lock().unwrap_or_else(PoisonError::into_inner);
        for age in 0..=1 {
            let Some(sequence) = key.present.checked_sub(age) else { break };
            if let Some((_, _, view)) = frames.iter_mut().find(|(f, s, _)| {
                f.present == sequence && key.accepts(*f) && *s == size
            }) && view.rays.get()?.is_some() {
                return use_rays(&mut view.rays).map(Some);
            }
        }
        Ok(None)
    }

    pub fn take_rays(&self, key: Frame, size: Size, condition: Option<&Arc<Ticket>>) -> Result<Option<Produced<Rays>>> {
        self.with_rays(key, size, |rays| rays.take(condition)).map(Option::flatten)
    }

    pub fn cull(
        &self, key: Frame, size: Size, list: &Arc<Ticket>, compute: bool,
        source: Option<Surface>, freeze: impl FnOnce(Surface) -> Option<Frozen>,
    ) -> Result<()> {
        self.with_rays(key, size, |rays| {
            let original = rays.get()?.ok_or("The prepass is missing.")?;
            let source = source.ok_or("The culled ray output is missing.")?;
            if !original.ordered(list, compute) || !source.same(&original.data.source) {
                return Err("The culled rays did not match the opaque prepass.");
            }
            // This copy runs after ExecuteIndirect for both possible counts.
            // Its own list orders the resolve without waiting for a CPU fence.
            let frozen = freeze(source.clone()).ok_or("The culled rays could not be retained.")?;
            rays.set(None, Some(Produced {
                ticket: list.clone(),
                data: Rays { source, culled: Some(frozen) },
            }));
            Ok(())
        })?;
        Ok(())
    }
}

pub(in crate::render) struct Guide {
    pub hit: Scratch,
    pub matrices: [[[f32; 4]; 4]; 2],
    pub reactive: Scratch,
    pub frame: Frame,
    // History clones the underlying readback for Picture::complete. That
    // is its only Map and precedes completion of the owning list ticket.
    pub mismatch: Scratch,
    pub evaluated: std::sync::atomic::AtomicBool,
    _lease: gpu::Lease,
}

impl Drop for Guide {
    fn drop(&mut self) {
        // A refused external evaluation does not guarantee the input layouts.
        if !self.evaluated.load(std::sync::atomic::Ordering::Acquire) {
            self.hit.epoch = None;
            self.reactive.epoch = None;
        }
    }
}
