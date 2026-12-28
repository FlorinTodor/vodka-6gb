// VODKA Continued, 2026-12-28. Use Normal's seven F10 tabs, layout and controls in Native.
// VODKA Continued, 2026-12-28. Report Sinkleberg's FSR and XeSS generators (#440) alongside DLSS-G in F10.
// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! Intel proxy swap chain and XeLL. Adapted from larp-gpu and MrEikka/jaxe (GPL-3.0).
//! The screen owns the proxy and both SDK contexts. Only the presenter calls the SDK.
use super::{framegen::Inputs, upscale};
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Release},
};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATES, ID3D12CommandQueue,
    ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4};
use windows::core::{GUID, Interface};

type Handle = *mut c_void;
type LogFn = unsafe extern "C" fn(*const c_char, u32, *mut c_void);

const SUCCESS: i32 = 0;
// xefg_swapchain.h, xefg_swapchain_d3d12.h, xell.h (XeSS SDK 3.0).
const INIT_INVERTED_DEPTH: u32 = 1 << 0;
const INIT_HIGH_RES_MV: u32 = 1 << 2;
const INIT_JITTERED_MV: u32 = 1 << 4;
const RES_HUDLESS_COLOR: u32 = 0;
const RES_DEPTH: u32 = 1;
const RES_MOTION_VECTOR: u32 = 2;
const RV_ONLY_NOW: u32 = 1;
const UI_MODE_BACKBUFFER_HUDLESS: u32 = 4;
const LOG_WARNING: u32 = 2;
const XELL_SIMULATION_START: u32 = 0;
const XELL_SIMULATION_END: u32 = 1;
const XELL_RENDERSUBMIT_START: u32 = 2;
const XELL_RENDERSUBMIT_END: u32 = 3;
const XELL_PRESENT_START: u32 = 4;
const XELL_PRESENT_END: u32 = 5;

#[repr(C)]
struct InitParams {
    application_swap_chain: *mut c_void,
    init_flags: u32,
    max_interpolated_frames: u32,
    creation_node_mask: u32,
    visible_node_mask: u32,
    temp_buffer_heap: *mut c_void,
    buffer_heap_offset: u64,
    temp_texture_heap: *mut c_void,
    texture_heap_offset: u64,
    pipeline_library: *mut c_void,
    ui_mode: u32,
}

#[repr(C)]
struct ResourceData {
    kind: u32,
    validity: u32,
    base: [u32; 2],
    size: [u32; 2],
    resource: *mut c_void,
    incoming_state: i32,
}

#[repr(C)]
struct FrameConstants {
    view: [f32; 16],
    projection: [f32; 16],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    reset_history: u32,
    frame_render_time: f32,
}

#[repr(C)]
#[derive(Default)]
struct PresentStatus {
    frames_presented: u32,
    frame_gen_result: i32,
    is_frame_gen_enabled: u32,
}

#[repr(C)]
#[derive(Default)]
struct Properties {
    required_descriptor_count: u32,
    temp_buffer_heap_size: u64,
    temp_texture_heap_size: u64,
    constant_buffer_size: u64,
    max_supported_interpolations: u32,
}

#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

#[repr(C)]
struct SleepParams {
    minimum_interval_us: u32,
    bits: u32,
}

const _: () = {
    assert!(size_of::<InitParams>() == 72);
    assert!(size_of::<ResourceData>() == 40);
    assert!(size_of::<FrameConstants>() == 152);
    assert!(size_of::<Properties>() == 40);
    assert!(std::mem::offset_of!(InitParams, ui_mode) == 64);
    assert!(std::mem::offset_of!(ResourceData, incoming_state) == 32);
    assert!(std::mem::offset_of!(FrameConstants, reset_history) == 144);
    assert!(std::mem::offset_of!(Properties, max_supported_interpolations) == 32);
};

type Destroy = unsafe extern "C" fn(Handle) -> i32;

// SDK 3.0.2 releases proxy COM references, then FG, then XeLL. Guards are
// created in the reverse order and moved into Running on success.
struct Owned(Handle, Destroy);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: a successful create handed this guard sole ownership.
        let code = unsafe { (self.1)(self.0) };
        if code != SUCCESS {
            tracing::warn!(code, "XeSS or XeLL teardown failed");
        }
        #[cfg(test)]
        assert_eq!(code, SUCCESS, "Intel context teardown");
    }
}

struct Api {
    destroy: Destroy,
    xell_destroy: Destroy,
    create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    set_logging: unsafe extern "C" fn(Handle, u32, LogFn, *mut c_void) -> i32,
    set_latency: unsafe extern "C" fn(Handle, Handle) -> i32,
    init_from_desc:
        unsafe extern "C" fn(Handle, HWND, *const DXGI_SWAP_CHAIN_DESC1, *const c_void, *mut c_void, *mut c_void, *const InitParams) -> i32,
    swap_chain_ptr: unsafe extern "C" fn(Handle, *const GUID, *mut *mut c_void) -> i32,
    properties: unsafe extern "C" fn(Handle, *mut Properties) -> i32,
    set_interpolated: unsafe extern "C" fn(Handle, u32) -> i32,
    set_enabled: unsafe extern "C" fn(Handle, u32) -> i32,
    tag_resource: unsafe extern "C" fn(Handle, *mut c_void, u32, *const ResourceData) -> i32,
    tag_constants: unsafe extern "C" fn(Handle, u32, *const FrameConstants) -> i32,
    set_present_id: unsafe extern "C" fn(Handle, u32) -> i32,
    last_status: unsafe extern "C" fn(Handle, *mut PresentStatus) -> i32,
    xell_create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    xell_sleep_mode: unsafe extern "C" fn(Handle, *const SleepParams) -> i32,
    xell_sleep: unsafe extern "C" fn(Handle, u32) -> i32,
    xell_marker: unsafe extern "C" fn(Handle, u32, u32) -> i32,
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();
static VERSION: OnceLock<String> = OnceLock::new();
static PRESENTS: AtomicBool = AtomicBool::new(false);
static DECLINED: AtomicBool = AtomicBool::new(false);

pub(super) fn declined() {
    DECLINED.store(true, Release);
}

pub(super) fn failed() -> bool {
    DECLINED.load(Acquire)
}

const FILES: [&str; 2] = ["libxess_fg.dll", "libxell.dll"];

pub(super) fn there() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    *INSTALLED.get_or_init(|| upscale::folder("xess", &FILES).is_some())
}

pub(super) fn presents() -> bool {
    PRESENTS.load(Acquire)
}

fn load() -> Result<Api, String> {
    let dir = upscale::folder("xess", &FILES).ok_or("missing XeSS FG or XeLL")?;
    let xell = upscale::load(&dir, FILES[1])?;
    let fg = upscale::load(&dir, FILES[0])?;
    let find = upscale::export;
    macro_rules! f {
        ($m:expr, $n:literal) => {
            // SAFETY: the SDK's export of the field's signature.
            unsafe { std::mem::transmute::<usize, _>(find($m, $n)?) }
        };
    }
    let mut v = Version::default();
    let get_version: unsafe extern "C" fn(*mut Version) -> i32 = f!(fg, c"xefgSwapChainGetVersion");
    // SAFETY: room for the answer.
    if unsafe { get_version(&mut v) } == SUCCESS {
        let _ = VERSION.set(format!("{}.{}.{}", v.major, v.minor, v.patch));
    }
    Ok(Api {
        destroy: f!(fg, c"xefgSwapChainDestroy"),
        xell_destroy: f!(xell, c"xellDestroyContext"),
        create: f!(fg, c"xefgSwapChainD3D12CreateContext"),
        set_logging: f!(fg, c"xefgSwapChainSetLoggingCallback"),
        set_latency: f!(fg, c"xefgSwapChainSetLatencyReduction"),
        init_from_desc: f!(fg, c"xefgSwapChainD3D12InitFromSwapChainDesc"),
        swap_chain_ptr: f!(fg, c"xefgSwapChainD3D12GetSwapChainPtr"),
        properties: f!(fg, c"xefgSwapChainGetProperties"),
        set_interpolated: f!(fg, c"xefgSwapChainSetNumInterpolatedFrames"),
        set_enabled: f!(fg, c"xefgSwapChainSetEnabled"),
        tag_resource: f!(fg, c"xefgSwapChainD3D12TagFrameResource"),
        tag_constants: f!(fg, c"xefgSwapChainTagFrameConstants"),
        set_present_id: f!(fg, c"xefgSwapChainSetPresentId"),
        last_status: f!(fg, c"xefgSwapChainGetLastPresentStatus"),
        xell_create: f!(xell, c"xellD3D12CreateContext"),
        xell_sleep_mode: f!(xell, c"xellSetSleepMode"),
        xell_sleep: f!(xell, c"xellSleep"),
        xell_marker: f!(xell, c"xellAddMarkerData"),
    })
}

unsafe extern "C" fn log(message: *const c_char, level: u32, _: *mut c_void) {
    if message.is_null() {
        return;
    }
    // SAFETY: the SDK passes a terminated message for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    if level >= 3 {
        tracing::warn!(%text, "XeSS frame generation");
    } else {
        tracing::info!(%text, "XeSS frame generation");
    }
}

/// Field order matters. Chain releases all proxy references before dropping this,
/// then the generator releases its latency binding before XeLL is destroyed.
pub(super) struct Running {
    api: &'static Api,
    fg: Owned,
    xell: Owned,
    pub(super) offered: u32,
    count: u32,
    id: u32,
    pub(super) enabled: bool,
    warned: bool,
}

// SAFETY: the screen lock serializes all calls and teardown.
unsafe impl Send for Running {}

impl Drop for Running {
    fn drop(&mut self) {
        PRESENTS.store(false, Release);
    }
}

fn checked(stage: &str, code: i32) -> Result<(), String> {
    if code == SUCCESS { Ok(()) } else { Err(format!("{stage} ({code})")) }
}

pub(super) fn swap_chain(
    factory: &IDXGIFactory2,
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    hwnd: HWND,
    desc: &DXGI_SWAP_CHAIN_DESC1,
) -> Result<(IDXGISwapChain3, Running), String> {
    let api = API.get_or_init(load).as_ref().map_err(|why| format!("loading: {why}"))?;
    let mut xell = null_mut();
    // SAFETY: a live device and room for the result.
    checked("XeLL create", unsafe { (api.xell_create)(device.as_raw(), &mut xell) })?;
    if xell.is_null() {
        return Err("null XeLL handle".into());
    }
    let latency = Owned(xell, api.xell_destroy);
    // SAFETY: XeLL owns a live context. Bit zero enables latency reduction.
    checked("XeLL sleep mode", unsafe { (api.xell_sleep_mode)(xell, &SleepParams { minimum_interval_us: 0, bits: 1 }) })?;
    let mut fg = null_mut();
    // SAFETY: as above.
    checked("FG create", unsafe { (api.create)(device.as_raw(), &mut fg) })?;
    if fg.is_null() {
        return Err("null FG handle".into());
    }
    let generation = Owned(fg, api.destroy);
    let flags = INIT_INVERTED_DEPTH;
    let params = InitParams {
        application_swap_chain: null_mut(),
        init_flags: flags,
        // The most the card offers (a fixed number past it is refused: "invalid argument" off Intel cards, which
        // offer one); the multiplier asked is set below within it.
        max_interpolated_frames: u32::MAX,
        creation_node_mask: 0,
        visible_node_mask: 0,
        temp_buffer_heap: null_mut(),
        buffer_heap_offset: 0,
        temp_texture_heap: null_mut(),
        texture_heap_offset: 0,
        pipeline_library: null_mut(),
        ui_mode: UI_MODE_BACKBUFFER_HUDLESS,
    };
    let mut chain = null_mut();
    // SAFETY: live handles; the description, factory and queue outlive the call.
    unsafe {
        if let Err(why) = checked("logging", (api.set_logging)(fg, LOG_WARNING, log, null_mut())) {
            tracing::debug!(why, "XeSS FG logging unavailable");
        }
        checked("latency binding", (api.set_latency)(fg, xell))?;
        checked("initialization", (api.init_from_desc)(fg, hwnd, desc, null(), queue.as_raw(), factory.as_raw(), &params))?;
        checked("proxy fetch", (api.swap_chain_ptr)(fg, &IDXGISwapChain4::IID, &mut chain))?;
    }
    if chain.is_null() {
        return Err("null proxy".into());
    }
    // SAFETY: successful GetSwapChainPtr returned an owned reference.
    let proxy = unsafe { IDXGISwapChain4::from_raw(chain) };
    let mut props = Properties::default();
    // SAFETY: a live FG context and room for the answer.
    checked("properties", unsafe { (api.properties)(fg, &mut props) })?;
    if props.max_supported_interpolations == 0 {
        return Err("no supported interpolation count".into());
    }
    let offered = props.max_supported_interpolations.saturating_add(1);
    let swap = proxy.cast().map_err(|e| format!("proxy cast: {e}"))?;
    // SAFETY: initialized proxy. Start plain until there is a complete set of tags.
    checked("initial disable", unsafe { (api.set_enabled)(fg, 0) })?;
    tracing::info!(version = VERSION.get().map_or("?", String::as_str), offered, "XeSS frame generation");
    DECLINED.store(false, Release);
    PRESENTS.store(true, Release);
    Ok((swap, Running { api, fg: generation, xell: latency, offered, count: 0, id: 0, enabled: false, warned: false }))
}

impl Running {
    pub(super) fn generation(&self, shown: u32) -> super::streamline::Generation {
        super::streamline::Generation {
            limit: self.offered,
            accepted: if self.enabled { self.count + 1 } else { 0 },
            shown,
        }
    }

    pub(super) fn disable(&mut self) -> Result<(), String> {
        if self.enabled {
            // SAFETY: live context, between presents.
            checked("disable", unsafe { (self.api.set_enabled)(self.fg.0, 0) })?;
            self.enabled = false;
        }
        Ok(())
    }

    fn marker(&self, kind: u32) {
        // SAFETY: the latency context is bound until the proxy goes away.
        unsafe { (self.api.xell_marker)(self.xell.0, self.id, kind) };
    }

    pub(super) fn tag(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        frame: Option<(&Inputs, &ID3D12Resource, u32)>,
        size: [u32; 2],
    ) -> Result<(), String> {
        let Some((input, hudless, count)) = frame else { return self.disable() };
        let Some(camera) = input.view() else { return self.disable() };
        let s = input.said;
        let flags = (u32::from(s.depth_inverted) * INIT_INVERTED_DEPTH)
            | (u32::from(s.motion_jittered) * INIT_JITTERED_MV)
            | (u32::from(s.motion_size != s.render) * INIT_HIGH_RES_MV);
        // The title uses inverted depth and unjittered render-resolution motion.
        if flags != INIT_INVERTED_DEPTH {
            return self.disable();
        }
        let count = count.min(self.offered - 1);
        let api = self.api;
        let fg = self.fg.0;
        if count != self.count {
            self.disable()?;
            // SAFETY: positive, within the queried limit.
            checked("interpolation count", unsafe { (api.set_interpolated)(fg, count) })?;
            self.count = count;
        }
        for kind in [XELL_SIMULATION_START, XELL_SIMULATION_END, XELL_RENDERSUBMIT_START] {
            self.marker(kind);
        }
        let resource = |kind, texture: &ID3D12Resource, size, state: D3D12_RESOURCE_STATES| ResourceData {
            kind,
            validity: RV_ONLY_NOW,
            base: [0, 0],
            size,
            resource: texture.as_raw(),
            incoming_state: state.0,
        };
        let (view, projection) = camera.matrices();
        let constants = FrameConstants {
            view,
            projection,
            jitter: s.jitter,
            motion_scale: s.motion_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
            reset_history: u32::from(s.reset || !self.enabled),
            frame_render_time: 0.0,
        };
        // SAFETY: open list. ONLY_NOW records copies on this list. Flight retains the inputs until its fence passes.
        unsafe {
            for data in [
                resource(RES_DEPTH, &input.copies.depth, s.render, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
                resource(RES_MOTION_VECTOR, &input.copies.motion, s.motion_size, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
                resource(RES_HUDLESS_COLOR, hudless, size, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
            ] {
                checked("resource", (api.tag_resource)(fg, list.as_raw(), self.id, &data))?;
            }
            checked("constants", (api.tag_constants)(fg, self.id, &constants))?;
            if !self.enabled {
                checked("enable", (api.set_enabled)(fg, 1))?;
                self.enabled = true;
            }
        }
        Ok(())
    }

    pub(super) fn warn(&mut self, why: String) {
        if !self.warned {
            tracing::warn!(why, "XeSS frame generation paused");
            self.warned = true;
        }
    }

    pub(super) fn before_present(&mut self) -> Result<(), String> {
        if self.enabled {
            self.marker(XELL_RENDERSUBMIT_END);
            // SAFETY: the ID used by all tags on the submitted list.
            checked("present id", unsafe { (self.api.set_present_id)(self.fg.0, self.id) })?;
            self.marker(XELL_PRESENT_START);
        }
        Ok(())
    }

    pub(super) fn after_present(&mut self) -> Result<u32, String> {
        if self.enabled {
            self.marker(XELL_PRESENT_END);
        }
        self.id = self.id.wrapping_add(1);
        let mut status = PresentStatus::default();
        // SAFETY: the proxy just presented. Get the status before the next frame.
        checked("present status", unsafe { (self.api.last_status)(self.fg.0, &mut status) })?;
        #[cfg(test)]
        println!("XeSS FG enabled {}, result {}, presented {}", status.is_frame_gen_enabled, status.frame_gen_result, status.frames_presented);
        #[cfg(test)]
        {
            assert_eq!(status.is_frame_gen_enabled != 0, self.enabled);
            if !self.enabled {
                assert_eq!(status.frames_presented, 1);
            }
        }
        if !self.enabled {
            return Ok(1);
        }
        if status.is_frame_gen_enabled == 0 {
            return Err("proxy reported generation disabled".into());
        }
        // Hold the submitter before the next frame, once per present ID.
        // SAFETY: the next ID on the same live latency context.
        let code = unsafe { (self.api.xell_sleep)(self.xell.0, self.id) };
        if code != SUCCESS {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(code, "XeLL sleep failed");
            }
        }
        if status.frame_gen_result < 0 {
            return Err(format!("generation ({})", status.frame_gen_result));
        }
        Ok(status.frames_presented)
    }
}
