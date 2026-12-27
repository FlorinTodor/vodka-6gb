// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
//! DLSS 5 Neural Rendering of the scene before frame generation and UI.
#![warn(dead_code)]
#[path = "nr_runtime.rs"]
mod runtime;
use super::{Map, ngx, succeeded};
use crate::render::framegen::{self, Inputs, SETS, turn};
pub(super) use runtime::{Models, discover};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

const NGX_FEATURE_NEURAL_RENDERING: i32 = 18;
const GIVE_UP_AFTER: u32 = 8;
const PROXY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const SHOW: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;

static ENABLED: AtomicBool = AtomicBool::new(false);
static SCALE: AtomicU32 = AtomicU32::new(1f32.to_bits());
static STOPPED: AtomicBool = AtomicBool::new(false);

pub(crate) fn choose(on: bool) {
    ENABLED.store(on, Relaxed);
}

pub(crate) fn choose_scale(scale: Option<f64>) {
    let scale = match scale {
        Some(0.5) => 0.5f32,
        Some(0.75) => 0.75,
        _ => 1.0,
    };
    SCALE.store(scale.to_bits(), Relaxed);
}

pub(crate) fn there() -> bool {
    !super::switched_off() && !STOPPED.load(Relaxed) && super::there() && ngx().is_none_or(|ngx| ngx.nr.is_ok())
}

pub(in crate::render) fn active() -> bool {
    ENABLED.load(Relaxed)
        && !super::switched_off()
        && !STOPPED.load(Relaxed)
        && ngx().is_some_and(|ngx| ngx.nr.as_ref().is_ok_and(|models| !models.blocked()))
}

/// The model's working size for a picture of `size` at `scale`: even, and
/// at least 64 pixels a side (the picture's own size at a scale of 1).
fn work_size(size: [u32; 2], scale: f32) -> [u32; 2] {
    if scale >= 1.0 {
        return size;
    }
    let side = |v: u32| (((v as f32 * scale).round() as u32) & !1).clamp(64.min(v), v);
    [side(size[0]), side(size[1])]
}

/// A motion vector scale as the upscalers take it: 0 says none, which is 1.
fn scale_or_one(v: f32) -> f32 {
    if v == 0.0 { 1.0 } else { v }
}

/// The part of a guide texture the frame uses, within the texture: the
/// whole texture where the frame did not say (a size of 0).
fn guide_region(used: [u32; 2], texture: [u32; 2]) -> [u32; 2] {
    [
        if used[0] == 0 { texture[0] } else { used[0].min(texture[0]) },
        if used[1] == 0 { texture[1] } else { used[1].min(texture[1]) },
    ]
}

/// Root signature and compute pipeline for the embedded shader, with two tables per set.
struct Pass {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
}

/// The shader's constants, as its `Params`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Constants {
    mode: u32,
    hdr: u32,
    src_srgb: u32,
    same_size: u32,
    src: [u32; 2],
    work: [u32; 2],
    white: f32,
    max_ratio: f32,
    mix: f32,
    pad: f32,
}

const CONSTANT_WORDS: u32 = (size_of::<Constants>() / 4) as u32;
const _: () = assert!(CONSTANT_WORDS == 12);

/// Descriptors a frame takes: three views read and one written, for each
/// of the two passes.
const VIEWS_PER_FRAME: u32 = 8;

impl Pass {
    fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 3,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 3,
            },
        ];
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        ShaderRegister: 0,
                        RegisterSpace: 0,
                        Num32BitValues: CONSTANT_WORDS,
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        let code = include_bytes!(concat!(env!("OUT_DIR"), "/nr.dxil"));
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        // SAFETY: the descriptions point at live parameters, ranges, sampler
        // and code; the blob's bytes are used before it is dropped.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("its root signature was refused ({e})"))?;
            let blob = blob.ok_or("no root signature blob")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device
                .CreateRootSignature(0, bytes)
                .map_err(|e| format!("its root signature was not made ({e})"))?;
            let pipeline: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .map_err(|e| format!("its pipeline was not made ({e})"))?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: VIEWS_PER_FRAME * SETS as u32,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .map_err(|e| format!("its descriptor heap was not made ({e})"))?;
            Ok(Pass {
                device: device.clone(),
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                root,
                pipeline,
                views,
            })
        }
    }

    /// Records one dispatch over `groups_of` pixels into `list`: `read` as
    /// t0 to t2 (none: a null view), `target` as u0, with `constants`.
    /// Descriptors from `slot` on are written: no list still to run may
    /// use them.
    ///
    /// # Safety
    /// An open list of ours; the resources live and in the states the
    /// views ask for until the list has run.
    unsafe fn dispatch(
        &self,
        list: &ID3D12GraphicsCommandList,
        slot: u32,
        read: [Option<(&ID3D12Resource, DXGI_FORMAT)>; 3],
        target: (&ID3D12Resource, DXGI_FORMAT),
        constants: &Constants,
        groups_of: [u32; 2],
    ) {
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
            ptr: self.cpu + ((slot + at) * self.step) as usize,
        };
        let srv = |format: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        // SAFETY: the caller's.
        unsafe {
            for (at, view) in read.iter().enumerate() {
                let at = cpu(at as u32);
                match view {
                    Some((resource, format)) => self.device.CreateShaderResourceView(*resource, Some(&srv(*format)), at),
                    None => self
                        .device
                        .CreateShaderResourceView(None::<&ID3D12Resource>, Some(&srv(PROXY_FORMAT)), at),
                }
            }
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: target.1,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_UAV {
                        MipSlice: 0,
                        PlaneSlice: 0,
                    },
                },
            };
            self.device
                .CreateUnorderedAccessView(target.0, None::<&ID3D12Resource>, Some(&uav), cpu(3));
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, CONSTANT_WORDS, (&raw const *constants).cast(), 0);
            list.SetComputeRootDescriptorTable(
                1,
                D3D12_GPU_DESCRIPTOR_HANDLE {
                    ptr: self.gpu + u64::from(slot * self.step),
                },
            );
            list.Dispatch(groups_of[0].div_ceil(8), groups_of[1].div_ceil(8), 1);
        }
    }
}

fn tuning(map: &Map) {
    map.set_f32(c"DLSSNR.Intensity", 1.0);
    map.set_u32(c"DLSSNR.Style", 1);
    map.set_f32(c"DLSSNR.LocalStructureStrength", 1.0);
    map.set_f32(c"DLSSNR.LocalToneStrength", 0.0);
    map.set_f32(c"DLSSNR.SkinStructureStrength", -1.0);
    map.set_u32(c"DLSSNR.UseAutoMask", 1);
}

fn configure_creation(map: &Map, [width, height]: [u32; 2]) {
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", width);
    map.set_u32(c"DLSSNR.Height", height);
    map.set_u32(c"CreationNodeMask", 1);
    map.set_u32(c"VisibilityNodeMask", 1);
    map.set_u32(c"DLSSNR.Hint.Render.Preset", 0);
    tuning(map);
    map.set_u32(c"DLSSNR.UICorrection", 1);
    for name in [c"DLSSNR.ControlMask", c"DLSSNR.UI", c"DLSSNR.UIAlpha", c"DLSSNR.Backbuffer"] {
        map.set_resource(name, std::ptr::null_mut());
    }
    for name in [
        c"DLSSNR.UISubrectBaseX",
        c"DLSSNR.UISubrectBaseY",
        c"DLSSNR.UISubrectWidth",
        c"DLSSNR.UISubrectHeight",
        c"DLSSNR.UIAlphaSubrectBaseX",
        c"DLSSNR.UIAlphaSubrectBaseY",
        c"DLSSNR.UIAlphaSubrectWidth",
        c"DLSSNR.UIAlphaSubrectHeight",
        c"DLSSNR.BackbufferSubrectBaseX",
        c"DLSSNR.BackbufferSubrectBaseY",
        c"DLSSNR.BackbufferSubrectWidth",
        c"DLSSNR.BackbufferSubrectHeight",
    ] {
        map.set_u32(name, 0);
    }
}

struct Frame<'a> {
    color: &'a ID3D12Resource,
    output: &'a ID3D12Resource,
    inputs: &'a Inputs,
    size: [u32; 2],
    reset: bool,
}

/// What the model reads at an evaluation: the frame's resources, the part
/// of each it uses, and how its guides are encoded.
fn set_evaluation(map: &Map, frame: &Frame) {
    let Frame {
        color,
        output,
        inputs,
        size,
        reset,
    } = frame;
    map.set_resource(c"DLSSNR.Color", color.as_raw());
    map.set_resource(c"DLSSNR.Depth", inputs.copies.depth.as_raw());
    map.set_resource(c"DLSSNR.MVec", inputs.copies.motion.as_raw());
    map.set_resource(c"DLSSNR.Output", output.as_raw());
    map.set_u32(c"DLSSNR.Enabled", 1);
    map.set_u32(c"DLSSNR.Width", size[0]);
    map.set_u32(c"DLSSNR.Height", size[1]);
    map.set_u32(c"DLSSNR.DepthInverted", u32::from(inputs.said.depth_inverted));
    map.set_u32(c"DLSSNR.Reset", u32::from(*reset));
    let extent = |texture: &ID3D12Resource| {
        // SAFETY: a live resource.
        let desc = unsafe { texture.GetDesc() };
        [desc.Width as u32, desc.Height]
    };
    let depth = guide_region(inputs.said.render, extent(&inputs.copies.depth));
    let vectors = guide_region(inputs.said.motion_size, extent(&inputs.copies.motion));
    for (base_x, base_y, width, height, region) in [
        (
            c"DLSSNR.ColorSubrectBaseX",
            c"DLSSNR.ColorSubrectBaseY",
            c"DLSSNR.ColorSubrectWidth",
            c"DLSSNR.ColorSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.OutputSubrectBaseX",
            c"DLSSNR.OutputSubrectBaseY",
            c"DLSSNR.OutputSubrectWidth",
            c"DLSSNR.OutputSubrectHeight",
            *size,
        ),
        (
            c"DLSSNR.DepthSubrectBaseX",
            c"DLSSNR.DepthSubrectBaseY",
            c"DLSSNR.DepthSubrectWidth",
            c"DLSSNR.DepthSubrectHeight",
            depth,
        ),
        (
            c"DLSSNR.MVecSubrectBaseX",
            c"DLSSNR.MVecSubrectBaseY",
            c"DLSSNR.MVecSubrectWidth",
            c"DLSSNR.MVecSubrectHeight",
            vectors,
        ),
    ] {
        map.set_u32(base_x, 0);
        map.set_u32(base_y, 0);
        map.set_u32(width, region[0]);
        map.set_u32(height, region[1]);
    }
    // The title's own encoding, as its upscaler is told it.
    map.set_f32(c"DLSSNR.MVecScaleX", scale_or_one(inputs.said.motion_scale[0]));
    map.set_f32(c"DLSSNR.MVecScaleY", scale_or_one(inputs.said.motion_scale[1]));
    tuning(map);
}

fn texture(
    device: &ID3D12Device,
    [w, h]: [u32; 2],
    format: DXGI_FORMAT,
    state: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: w.into(),
        Height: h,
        Format: format,
        MipLevels: 1,
        DepthOrArraySize: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: if state == D3D12_RESOURCE_STATE_COMMON {
            D3D12_RESOURCE_FLAG_NONE
        } else {
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
        },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: plain texture creation, one subresource.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
        .map_err(crate::d3d::err("a neural rendering texture"))?;
    made.ok_or_else(|| "No neural rendering texture".into())
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Shape {
    size: [u32; 2],
    work: [u32; 2],
    format: DXGI_FORMAT,
    hdr: bool,
}

impl Shape {
    fn of(source: &ID3D12Resource, size: [u32; 2], format: DXGI_FORMAT, hdr: bool, scale: f32) -> Option<Self> {
        // SAFETY: live scene texture, as described to the compositor.
        let desc = unsafe { source.GetDesc() };
        if !matches!(
            format,
            DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R10G10B10A2_UNORM
        ) || (hdr && format != DXGI_FORMAT_R10G10B10A2_UNORM)
            || desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
            || desc.Width != u64::from(size[0])
            || desc.Height != size[1]
            || size.iter().any(|&v| v < 64)
            || desc.MipLevels != 1
            || desc.DepthOrArraySize != 1
            || desc.SampleDesc.Count != 1
            || desc.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        {
            return None;
        }
        Some(Self {
            size,
            work: work_size(size, scale),
            format,
            hdr,
        })
    }

    // BGRA typed UAV stores are optional. The compositor samples logical RGBA.
    fn store(self) -> DXGI_FORMAT {
        if self.format == DXGI_FORMAT_B8G8R8A8_UNORM {
            PROXY_FORMAT
        } else {
            self.format
        }
    }

    fn constants(self) -> Constants {
        static WHITE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
        let white = *WHITE.get_or_init(|| {
            std::env::var("LARP_HDR_PAPER_WHITE")
                .ok()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|n| n.is_finite() && *n > 0.0)
                .unwrap_or(150.0)
        });
        Constants {
            hdr: self.hdr.into(),
            same_size: (self.size == self.work).into(),
            src: self.size,
            work: self.work,
            white,
            max_ratio: 2.0,
            mix: 1.0,
            ..Default::default()
        }
    }
}

struct Set {
    slot: u32,
    shape: Shape,
    proxy: ID3D12Resource,
    model: ID3D12Resource,
    resolved: ID3D12Resource,
}

impl Set {
    fn new(device: &ID3D12Device, shape: Shape, index: usize) -> Result<Self, String> {
        Ok(Self {
            slot: index as u32 * VIEWS_PER_FRAME,
            shape,
            proxy: texture(device, shape.work, PROXY_FORMAT, READ)?,
            model: texture(device, shape.work, PROXY_FORMAT, WRITE)?,
            resolved: texture(device, shape.size, shape.store(), SHOW)?,
        })
    }

    // The source stays in the engine's COMMON layout, just as for the screen draw.
    fn encode(&self, pass: &Pass, list: &ID3D12GraphicsCommandList7, source: &ID3D12Resource) {
        // SAFETY: this set and both tables are exclusive until the flight retires.
        unsafe {
            turn(list, &self.proxy, READ, WRITE);
            pass.dispatch(
                list,
                self.slot,
                [Some((source, self.shape.format)), None, None],
                (&self.proxy, PROXY_FORMAT),
                &self.shape.constants(),
                self.shape.work,
            );
            turn(list, &self.proxy, WRITE, READ);
        }
    }

    fn resolve(&self, pass: &Pass, list: &ID3D12GraphicsCommandList7, source: &ID3D12Resource) {
        // SAFETY: NGX returns the model output in UAV state. Bind the entire
        // pipeline again and leave the result ready for both graphics draws.
        unsafe {
            turn(list, &self.model, WRITE, READ);
            turn(list, &self.resolved, SHOW, WRITE);
            pass.dispatch(
                list,
                self.slot + 4,
                [
                    Some((source, self.shape.format)),
                    Some((&self.proxy, PROXY_FORMAT)),
                    Some((&self.model, PROXY_FORMAT)),
                ],
                (&self.resolved, self.shape.store()),
                &Constants {
                    mode: 1,
                    ..self.shape.constants()
                },
                self.shape.size,
            );
            turn(list, &self.resolved, WRITE, SHOW);
            turn(list, &self.model, READ, WRITE);
        }
    }
}

struct Run {
    feature: runtime::Feature,
    pass: Pass,
    sets: Vec<Arc<Set>>,
}

// Held by the submitting Flight, including lists on which create or evaluate failed.
pub(in crate::render) struct Held {
    _run: Arc<Run>,
    _copies: Arc<framegen::Copies>,
    _set: Option<Arc<Set>>,
}

#[derive(Default)]
pub(in crate::render) struct State {
    run: Option<Arc<Run>>,
    backend: std::sync::Weak<runtime::Backend>,
    creating: bool,
    next: usize,
    gap: bool,
    failures: u32,
}

type Output = (ID3D12Resource, DXGI_FORMAT);

impl State {
    fn evaluated(failures: &mut u32, code: u32) -> Result<bool, String> {
        if succeeded(code) {
            *failures = 0;
            return Ok(true);
        }
        *failures += 1;
        if code == runtime::OUT_OF_DATE || *failures >= GIVE_UP_AFTER {
            return Err(format!("Feature 18 refused {failures} evaluations (last {code:#x})"));
        }
        Ok(false)
    }

    pub(in crate::render) fn discard(&mut self) {
        self.run = None;
        self.gap = true;
    }

    pub(in crate::render) fn present(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        source: &ID3D12Resource,
        size: [u32; 2],
        format: DXGI_FORMAT,
        hdr: bool,
        inputs: Option<&Inputs>,
        held: &mut Option<Held>,
    ) -> Option<Output> {
        if !active() {
            self.discard();
            return None;
        }
        let shape = inputs.and_then(|_| Shape::of(source, size, format, hdr, f32::from_bits(SCALE.load(Relaxed))));
        let (Some(inputs), Some(shape)) = (inputs, shape) else {
            self.gap = true;
            return None;
        };
        match self.record(device, list, source, shape, inputs, held) {
            Ok(result) => result,
            Err(why) => {
                if !STOPPED.swap(true, Relaxed) {
                    tracing::warn!("DLSS NR disabled for this session: {why}");
                }
                self.discard();
                None
            }
        }
    }

    fn record(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        source: &ID3D12Resource,
        shape: Shape,
        inputs: &Inputs,
        held: &mut Option<Held>,
    ) -> Result<Option<Output>, String> {
        if let Some(run) = &self.run
            && run.sets[0].shape != shape
        {
            // Avoid allocating another model while old presents still own one.
            if Arc::strong_count(run) > 1 {
                self.gap = true;
                return Ok(None);
            }
            self.discard();
        }
        let Some(run) = self.run.as_ref() else {
            let backend = match self.backend.upgrade() {
                Some(session) => session,
                None => Arc::new(runtime::Backend::open(device)?),
            };
            self.backend = Arc::downgrade(&backend);
            let pass = Pass::new(device)?;
            let sets = (0..SETS)
                .map(|index| Set::new(device, shape, index).map(Arc::new))
                .collect::<Result<_, _>>()?;
            let mut feature = runtime::Feature::prepare(&backend, |map| configure_creation(map, shape.work))?;
            let code = feature.create(list);
            let ok = succeeded(code) && feature.created();
            let run = Arc::new(Run { feature, pass, sets });
            *held = Some(Held {
                _run: run.clone(),
                _copies: inputs.copies.clone(),
                _set: None,
            });
            if !ok {
                return Err(format!("Feature 18 creation failed ({code:#x})"));
            }
            self.run = Some(run);
            self.creating = true;
            self.gap = true;
            return Ok(None);
        };
        // Wait for creation without blocking a present. A busy ring likewise
        // skips a frame instead of overwriting an in-flight descriptor table.
        if self.creating && Arc::strong_count(run) > 1 {
            return Ok(None);
        }
        self.creating = false;
        let Some(index) = (0..SETS)
            .map(|i| (self.next + i) % SETS)
            .find(|&i| Arc::strong_count(&run.sets[i]) == 1)
        else {
            self.gap = true;
            return Ok(None);
        };
        self.next = (index + 1) % SETS;
        let set = &run.sets[index];
        *held = Some(Held {
            _run: run.clone(),
            _copies: inputs.copies.clone(),
            _set: Some(set.clone()),
        });
        set.encode(&run.pass, list, source);
        let frame = Frame {
            color: &set.proxy,
            output: &set.model,
            inputs,
            size: shape.work,
            reset: inputs.said.reset || self.gap,
        };
        let code = run.feature.evaluate(list, |map| set_evaluation(map, &frame));
        if !Self::evaluated(&mut self.failures, code)? {
            self.gap = true;
            return Ok(None);
        }
        self.gap = false;
        set.resolve(&run.pass, list, source);
        Ok(Some((set.resolved.clone(), shape.store())))
    }
}

#[cfg(test)]
#[path = "nr_tests.rs"]
mod tests;
