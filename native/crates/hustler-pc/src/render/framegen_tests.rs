// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! Frame generation and Reflex on the card, with a window on the screen for some seconds: how many frames it shows for each of ours.
use std::sync::atomic::Ordering::*;
use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::{WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_VISIBLE};

use super::*;
use crate::render::{card, framegen, reflex, streamline};

fn seen([width, height]: [u32; 2]) -> Option<usize> {
    let how = WS_EX_NOACTIVATE | WS_EX_TOPMOST;
    // SAFETY: as `hidden`.
    unsafe { CreateWindowExW(how, w!("STATIC"), w!("frame generation test"), WS_POPUP | WS_VISIBLE, 0, 0, width as i32, height as i32, None, None, None, None) }
        .ok()
        .map(|w| w.0 as usize)
}

/// Fills a target that is at home with one colour, in a list that is open.
unsafe fn clear(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, tex: &Tex, format: i32, colour: [f32; 4], rect: Option<RECT>) {
    unsafe {
        let heap: ID3D12DescriptorHeap =
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() }).unwrap();
        let at = heap.GetCPUDescriptorHandleForHeapStart();
        let desc = D3D12_RENDER_TARGET_VIEW_DESC { Format: DXGI_FORMAT(format), ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D, ..Default::default() };
        device.CreateRenderTargetView(&tex.resource, Some(&desc), at);
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_RENDER_TARGET);
        list.ClearRenderTargetView(at, &colour, rect.as_ref().map(std::slice::from_ref));
        framegen::turn(list, &tex.resource, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON);
    }
}

extern "system" fn updates(_: usize) -> usize {
    framegen_turns();
    std::thread::sleep(Duration::from_millis(12));
    7
}
fn framegen_turns() {
    reflex::built();
}
extern "system" fn begins(token: u64) -> u64 {
    token
}

#[test]
#[ignore = "shows a window, and wants LARP_PC_STREAMLINE=1 and NVIDIA's files"]
fn the_window_shows_more_frames_than_there_are() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    crate::render::dlss::tests::simulate_dlss(true);
    streamline::generate(Some(2.0));
    card::make().unwrap();
    assert!(framegen::on(), "{:?}", streamline::offered());
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), seen, |_| Vec::new()).unwrap();
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 40, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    reflex::TICKS.store(updates as *const () as usize, Release);
    reflex::POSTS.store(begins as *const () as usize, Release);
    let began = Instant::now();
    let mut n = 0;
    while began.elapsed() < Duration::from_secs(6) {
        n += 1;
        assert_eq!(reflex::tick(1), 7);
        reflex::posted(0);
        reflex::submits();
        let mut copies = None;
        gpu.run(|list| unsafe {
            let x = (n * 8 % 1600) as i32;
            clear(&gpu.device, list, &picture, 28, [0.1, 0.2, 0.3, 1.0], None);
            clear(&gpu.device, list, &picture, 28, [0.9, 0.6, 0.1, 1.0], Some(RECT { left: x, top: 400, right: x + 200, bottom: 600 }));
            clear(&gpu.device, list, &interface, 28, [0.0; 4], None);
            clear(&gpu.device, list, &interface, 28, [0.0, 0.5, 0.0, 1.0], Some(RECT { left: 40, top: 40, right: 240, bottom: 100 }));
            clear(&gpu.device, list, &motion, 34, [-8.0 / 1.5, 0.0, 0.0, 0.0], None);
            copies = Some(framegen::copies(list, &depth.resource, &motion.resource).unwrap());
        });
        let said = framegen::Said {
            frame_ms: 16.0,
            render,
            motion_size: render,
            motion_scale: [1.0, 1.0],
            jitter: [0.0; 2],
            reset: n == 1,
            planes: [1000.0, 0.1],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        };
        framegen::recorded(n, copies.unwrap(), said);
        framegen::went(n);
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: pictures of the test's, there for the call.
        unsafe { screen.show(2, planes.as_ptr()) };
    }
    println!("{n} frames in {:.1} s\n{}\n{}\n{}", began.elapsed().as_secs_f64(), framegen::line().unwrap(), reflex::line().unwrap(), screen.line());
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
    let shown = streamline::shown_each();
    println!("shown for the last: {shown}");
    assert_eq!(shown, streamline::count() + 1);
    streamline::generate(None);
    crate::render::dlss::tests::simulate_dlss(false);
}

const OUTPUT: [u32; 2] = [1920, 1080];
const RENDER: [u32; 2] = [1280, 720];

struct Scene {
    sets: framegen::Sets,
    picture: Arc<Tex>,
    overlay: Arc<Tex>,
    depth: Arc<Tex>,
    motion: Arc<Tex>,
}

impl Scene {
    fn new(gpu: &Gpu, textures: &Textures) -> Self {
        let make = |id, [w, h]: [u32; 2], format| {
            textures.of(id, &[3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, 5, 0]).unwrap()
        };
        let scene = Self {
            sets: framegen::Sets::default(),
            picture: make(0x100, OUTPUT, 28),
            overlay: make(0x200, OUTPUT, 28),
            depth: make(0x300, RENDER, 41),
            motion: make(0x400, RENDER, 34),
        };
        // SAFETY: GPU.run waits for the clears to finish before copying the inputs.
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &scene.overlay, 28, [0.0; 4], None);
            clear(&gpu.device, list, &scene.overlay, 28, [0.0, 1.0, 0.0, 1.0], Some(RECT { left: 20, top: 20, right: 100, bottom: 100 }));
            clear(&gpu.device, list, &scene.depth, 41, [0.4; 4], None);
            clear(&gpu.device, list, &scene.motion, 34, [-8.0, 0.0, 0.0, 0.0], None);
        });
        scene
    }

    fn next(&mut self, gpu: &Gpu, n: u32) -> framegen::Inputs {
        let mut copies = None;
        let left = 600 + 12 * n as i32;
        gpu.run(|list| unsafe {
            clear(&gpu.device, list, &self.picture, 28, [0.0, 0.0, 0.0, 1.0], None);
            let rect = RECT { left, top: 400, right: left + 240, bottom: 640 };
            clear(&gpu.device, list, &self.picture, 28, [0.9, 0.5, 0.1, 1.0], Some(rect));
            copies = Some(framegen::copy_into(&mut self.sets, &gpu.device, list, &self.depth.resource, &self.motion.resource).unwrap());
        });
        framegen::Inputs::synthetic(copies.unwrap(), framegen::Said {
            render: RENDER, motion_size: RENDER, motion_scale: [1.0; 2], jitter: [0.0; 2],
            frame_ms: 16.67, reset: n == 0, planes: [1000.0, 0.1], fov: 60f32.to_radians(),
            depth_inverted: true, motion_jittered: false,
        })
    }
}

fn adapter(gpu: &Gpu) -> String {
    // SAFETY: query the adapter of this device.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(gpu.device.GetAdapterLuid()).unwrap();
        let desc = adapter.GetDesc1().unwrap();
        let name = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned();
        let debug = gpu.device.cast::<ID3D12InfoQueue>().is_ok();
        println!("Frame generation on {name}, debug queue {debug}");
        if std::env::var("HUSTLER_D3D_DEBUG").as_deref() == Ok("1") {
            assert!(debug, "D3D12 debug layer required");
        }
        name
    }
}

#[test]
fn fsr_framegen_gpu_readback() {
    if !fsrfg::there() {
        println!("FSR FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    adapter(&gpu);
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures);
    let every = Every::default();
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(every.clone()), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let planes = [plane(&0x100, 0), plane(&0x200, 0)];
    for n in 0..2 {
        state.show_with(&planes, Some(Generator::Fsr), Some(scene.next(&gpu, n)), false).unwrap();
        assert_eq!(framegen::shown_for_one(), (n > 0).then_some(2.0));
    }
    let window = state.chain.as_ref().unwrap().window;
    state.air.settle(&gpu.queue).unwrap();
    let output = lock(state.fsr.context.as_ref().unwrap()).last_output();
    let mut read = None;
    // SAFETY: the present has finished sampling the interpolated output.
    gpu.run(|list| unsafe {
        framegen::turn(list, &output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
        read = Some(read_back(&gpu.device, list, &output).unwrap());
        framegen::turn(list, &output, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    });
    let (data, desc) = read.unwrap();
    assert_eq!([desc.Width, desc.Height], OUTPUT);
    let shot = Shot { size: OUTPUT, rows: mapped(&data).unwrap(), pitch: desc.RowPitch as usize, format: desc.Format, white: 0.0 };
    let pixel = eight(at(&shot, 720, 500)).map(|c| c as f32 / 255.0);
    let edge = (590..630).find(|&x| eight(at(&shot, x, 500))[0] > 128).unwrap();
    println!("FSR interpolated RGB {pixel:?}, moving edge at {edge}");
    assert!((601..612).contains(&edge), "expected an intermediate edge, got {edge}");
    assert!(pixel.iter().all(|c| c.is_finite() && *c > 0.02) && pixel[0] > 0.6);
    assert_eq!(eight(at(&shot, 40, 40)), [0; 3], "HUD leaked into interpolation");
    let shots = lock(&every.0);
    assert_eq!(shots.len(), 2);
    assert_eq!(eight(at(&shots[1], 40, 40)), [0, 255, 0]);
    assert_eq!(eight(at(&shots[1], 605, 500)), [0; 3], "capture was not the real frame");
    drop(shots);
    // A menu cuts history. Both the first frame back and a reset show just one picture.
    state.show_with(&planes, Some(Generator::Fsr), None, false).unwrap();
    for (n, shown) in [(2, None), (3, Some(2.0)), (0, None)] {
        state.show_with(&planes[..1], Some(Generator::Fsr), Some(scene.next(&gpu, n)), false).unwrap();
        assert_eq!(framegen::shown_for_one(), shown);
    }
    drop(state);
    drop(screen);
    unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap() };
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:?}");
}

#[test]
fn xess_framegen_gpu_readback() {
    if !xefg::there() {
        println!("XeSS FG skipped, runtime absent");
        return;
    }
    let _serial = crate::d3d::tests::one_at_a_time();
    let gpu = Gpu::get().expect("D3D12");
    let name = adapter(&gpu);
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let mut scene = Scene::new(&gpu, &textures);
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures, Box::new(Never), hidden, |_| Vec::new()).unwrap();
    let mut state = lock(&screen.0);
    let planes = [plane(&0x100, 0), plane(&0x200, 0)];
    // First switch a plain, already presenting chain to Intel's proxy.
    let first = scene.next(&gpu, 0);
    state.show_with(&planes, None, Some(first), false).unwrap();
    let mut generated = [false; 3];
    for n in 0..17 {
        let off = n == 5;
        let menu = n == 11;
        let inputs = (!menu).then(|| scene.next(&gpu, n));
        let generator = (!off).then_some(Generator::Xess(3));
        state.show_with(&planes[..1 + n as usize % 2], generator, inputs, true).unwrap();
        let x = state.chain.as_ref().unwrap().intel.as_ref().expect("real XeFG proxy");
        if n == 0 { println!("XeSS FG offered {}x", x.offered); }
        if !name.contains("Intel") { assert_eq!(x.offered, 2); }
        assert_eq!(x.enabled, !off && !menu);
        if off || menu {
            assert_eq!(framegen::shown_for_one(), None);
        } else if let Some(each) = framegen::shown_for_one() {
            assert_eq!(each, x.offered.min(4) as f32);
            generated[n as usize / 6] = true;
        }
    }
    state.air.settle(&gpu.queue).unwrap();
    let chain = state.chain.as_mut().unwrap();
    let window = chain.window;
    chain.change(&gpu.device, RENDER, DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
    assert_eq!(chain.targets.len(), BUFFERS as usize);
    for n in 17..21 {
        state.show_with(&planes, Some(Generator::Xess(1)), Some(scene.next(&gpu, n)), true).unwrap();
    }
    assert_eq!(framegen::shown_for_one(), Some(2.0), "resized chain did not resume");
    let mut invalid = scene.next(&gpu, 21);
    invalid = framegen::Inputs::synthetic(invalid.copies, framegen::Said { fov: f32::NAN, ..invalid.said });
    state.show_with(&planes, Some(Generator::Xess(1)), Some(invalid), true).unwrap();
    assert!(!state.chain.as_ref().unwrap().intel.as_ref().unwrap().enabled);
    state.show_with(&planes, None, None, false).unwrap();
    assert!(!xefg::presents());
    assert_eq!(generated, [true; 3], "generation before and after off and menu");
    drop(state);
    drop(screen);
    unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(HWND(window as _)).unwrap() };
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{complaints:?}");
}
