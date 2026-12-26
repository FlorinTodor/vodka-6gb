// VODKA Continued, 2026-12-26. Check frame generation in a focused test window.
// VODKA Continued, 2026-12-26. Apply frame generation Off at present.
// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! Frame generation and Reflex on the card, with a window on the screen for some seconds: how many frames it shows for each of ours.
use std::cell::Cell;
use std::sync::atomic::Ordering::*;
use std::time::Duration;

use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, GetForegroundWindow, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, TranslateMessage, WM_QUIT, WS_VISIBLE,
};

use super::*;
use crate::render::{card, framegen, reflex, streamline};

// Screen takes a function pointer. Give it only the popup created on this test thread.
thread_local! {
    static POPUP: Cell<Option<HWND>> = const { Cell::new(None) };
}

struct Popup(HWND);

impl Popup {
    fn open([width, height]: [u32; 2]) -> Self {
        // SAFETY: the system's STATIC class, on the thread that pumps and destroys the window.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("frame generation test"),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create frame generation test window");
        POPUP.set(Some(window));
        Self(window)
    }

    fn focused(&self) -> bool {
        // SAFETY: a writable message and the current thread's queue. Bound work per frame even under continuous input.
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..128 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam.0 as i32);
                    panic!("quit during frame generation test");
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            assert!(window::lives(self.0.0 as usize), "frame generation test window closed");
            GetForegroundWindow() == self.0
        }
    }

    fn wait_for_focus(&self) {
        let start = Instant::now();
        while !self.focused() {
            assert!(start.elapsed() < Duration::from_secs(5), "focus the frame generation test window to allow interpolation");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        POPUP.set(None);
        // SAFETY: this thread owns the window and has already dropped the screen.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn matches_output(requested: u32, accepted: u32, shown: u32) -> bool {
    (1..=requested).contains(&accepted) && shown == accepted + 1
}

#[test]
fn generation_requires_the_accepted_extra_frames() {
    assert!(matches_output(2, 2, 3));
    assert!(matches_output(2, 1, 2));
    assert!(!matches_output(2, 0, 1));
    assert!(!matches_output(2, 2, 1));
    assert!(!matches_output(2, 1, 3));
    assert!(!matches_output(2, 3, 4));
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
#[ignore = "keep the test window focused, requires LARP_PC_STREAMLINE=1 and NVIDIA's files"]
fn the_window_shows_more_frames_than_there_are() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    streamline::generate(Some(2.0));
    card::make().unwrap();
    assert!(framegen::on(), "{:?}", streamline::offered());
    let c = card::get().unwrap();
    let gpu = Gpu { device: c.device.clone(), queue: c.graphics.clone() };
    let textures = Arc::new(Textures::new(&gpu.device).unwrap());
    let (size, render) = ([1920u32, 1080], [1280u32, 720]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let (scene, over) = (0x100usize, 0x200usize);
    let picture = textures.of(scene, &shape(size, 28, 5)).unwrap();
    let interface = textures.of(over, &shape(size, 28, 5)).unwrap();
    let depth = textures.of(0x300, &shape(render, 40, 2)).unwrap();
    let motion = textures.of(0x400, &shape(render, 34, 5)).unwrap();
    let popup = Popup::open(size);
    popup.wait_for_focus();
    let screen = Screen::new(&gpu.device, gpu.queue.clone(), textures.clone(), Box::new(Never), |_| POPUP.get().map(|w| w.0 as usize), |_| Vec::new()).unwrap();
    reflex::TICKS.store(updates as *const () as usize, Release);
    reflex::POSTS.store(begins as *const () as usize, Release);
    let began = Instant::now();
    let mut n = 0;
    while began.elapsed() < Duration::from_secs(6) {
        assert!(popup.focused(), "frame generation test window lost focus");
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
    assert!(popup.focused(), "frame generation test window lost focus");
    let shown = streamline::shown_each();
    let (requested, accepted) = (streamline::count(), streamline::generating());
    println!("last frame requested {requested} extra, accepted {accepted} extra, showed {shown} total");
    assert!(matches_output(requested, accepted, shown), "requested {requested} extra, accepted {accepted} extra, showed {shown} total");

    // Like the live F10 switch, stop recording inputs. The previous options must
    // still be turned off at the next present, before any new depth or motion.
    streamline::generate(Some(0.0));
    assert!(!framegen::on());
    for _ in 0..2 {
        assert!(popup.focused(), "frame generation test window lost focus");
        assert_eq!(reflex::tick(1), 7);
        reflex::posted(0);
        reflex::submits();
        let planes = [plane(&scene, 0), plane(&over, 0)];
        // SAFETY: the same live test pictures.
        unsafe { screen.show(2, planes.as_ptr()) };
        assert_eq!(streamline::generating(), 0);
        assert_eq!(streamline::shown_each(), 0);
    }
    // SAFETY: a plain query.
    unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap();
}
