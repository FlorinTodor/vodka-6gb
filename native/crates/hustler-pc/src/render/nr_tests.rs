// VODKA Continued, 2026-12-27. Native rendering and settings integration for PR #340. See native/NOTICE.md for credits.
use super::*;
use crate::render::{
    screen,
    testgpu::{self, Gpu},
};

fn upload(gpu: &Gpu, tex: &ID3D12Resource, state: D3D12_RESOURCE_STATES, pixel: impl Fn(u32, u32) -> u32) {
    // SAFETY: single-subresource, four-byte texels and a whole row per aligned pitch.
    unsafe {
        let desc = tex.GetDesc();
        let pitch = (desc.Width as u32 * 4).next_multiple_of(256);
        let buffer = testgpu::committed(
            &gpu.device,
            D3D12_HEAP_TYPE_UPLOAD,
            u64::from(pitch) * u64::from(desc.Height),
            D3D12_RESOURCE_FLAG_NONE,
        );
        let mut p = std::ptr::null_mut();
        buffer.Map(0, None, Some(&mut p)).unwrap();
        for y in 0..desc.Height {
            let row = p.cast::<u32>().add((y * (pitch / 4)) as usize);
            for x in 0..desc.Width as u32 {
                row.add(x as usize).write(pixel(x, y));
            }
        }
        buffer.Unmap(0, None);
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: desc.Format,
                        Width: desc.Width as u32,
                        Height: desc.Height,
                        Depth: 1,
                        RowPitch: pitch,
                    },
                },
            },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(tex),
            ..Default::default()
        };
        gpu.run(|list| {
            turn(list, tex, state, D3D12_RESOURCE_STATE_COPY_DEST);
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            turn(list, tex, D3D12_RESOURCE_STATE_COPY_DEST, state);
        });
    }
}

fn read(gpu: &Gpu, tex: &ID3D12Resource, state: D3D12_RESOURCE_STATES) -> Vec<u32> {
    let mut result = None;
    // SAFETY: keep the readback buffer through completion, then strip row padding.
    gpu.run(|list| unsafe {
        turn(list, tex, state, D3D12_RESOURCE_STATE_COPY_SOURCE);
        result = Some(screen::read_back(&gpu.device, list, tex).unwrap());
        turn(list, tex, D3D12_RESOURCE_STATE_COPY_SOURCE, state);
    });
    let (buffer, footprint) = result.unwrap();
    screen::mapped(&buffer)
        .unwrap()
        .chunks(footprint.RowPitch as usize)
        .flat_map(|row| row[..footprint.Width as usize * 4].chunks_exact(4))
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .collect()
}

#[test]
fn failure_limit_counts_only_consecutive_refusals() {
    let mut failures = 0;
    for _ in 0..7 {
        assert_eq!(State::evaluated(&mut failures, 0xbad0_0001), Ok(false));
    }
    assert_eq!(State::evaluated(&mut failures, 1), Ok(true));
    assert_eq!(failures, 0);
    for _ in 0..7 {
        assert_eq!(State::evaluated(&mut failures, 0xbad0_0001), Ok(false));
    }
    assert!(State::evaluated(&mut failures, 0xbad0_0001).is_err());
    assert!(State::evaluated(&mut 0, runtime::OUT_OF_DATE).is_err());
}

#[test]
fn feature_18() {
    let _card = crate::d3d::tests::one_at_a_time();
    if !super::super::model_dirs()
        .iter()
        .any(|d| std::path::Path::new(d).join("nvngx_dlssnr.dll").is_file())
    {
        eprintln!("Skipping Feature 18: signed model absent");
        return;
    }
    // NGX and its model remain loaded for the process lifetime. Isolate
    // them from the renderer's fixed-address and upscaler reset tests.
    const CHILD: &str = "HUSTLER_TEST_FEATURE_18";
    if std::env::var_os(CHILD).is_none() {
        let test = concat!(module_path!(), "::feature_18").split_once("::").unwrap().1;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        eprint!("{}", String::from_utf8_lossy(&child.stderr));
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success() && stdout.contains("1 passed"), "{stdout}");
        return;
    }
    let Some(gpu) = Gpu::get() else { return };
    let device = &gpu.device;
    if !runtime::blackwell(device) {
        eprintln!("Skipping the signed Feature 18 test on a non-Blackwell adapter");
        return;
    }
    super::super::ready(device).unwrap();
    let size = [1920, 1080];
    let render = [1280, 720];
    let source = texture(device, size, PROXY_FORMAT, D3D12_RESOURCE_STATE_COMMON).unwrap();
    let depth = texture(device, render, DXGI_FORMAT_R32_FLOAT, READ).unwrap();
    let motion = texture(device, render, DXGI_FORMAT_R16G16_FLOAT, READ).unwrap();
    upload(&gpu, &source, D3D12_RESOURCE_STATE_COMMON, |x, y| {
        u32::from_le_bytes([(48 + x * 144 / size[0]) as u8, (64 + y * 128 / size[1]) as u8, 128, 193])
    });
    upload(&gpu, &depth, READ, |_, _| 0.5f32.to_bits());
    upload(&gpu, &motion, READ, |_, _| 0);
    let inputs = Inputs::test(
        depth,
        motion,
        framegen::Said {
            frame_ms: 16.0,
            render,
            motion_size: render,
            motion_scale: [1.0; 2],
            jitter: [0.0; 2],
            reset: false,
            planes: [0.1, 1000.0],
            fov: 1.0,
            depth_inverted: true,
            motion_jittered: false,
        },
    );
    let released = runtime::RELEASED.load(Relaxed);
    let mut state = State::default();
    choose(true);
    assert!(active());
    for scale in [1.0, 0.5] {
        choose_scale(Some(scale));
        let work = work_size(size, scale as f32);
        let mut record = |guides| {
            let mut held = None;
            let mut output = None;
            gpu.run(|list| {
                output = state.present(device, list, &source, size, PROXY_FORMAT, false, guides, &mut held);
            });
            (output, held)
        };
        let (output, creation) = record(Some(&inputs));
        assert!(output.is_none() && creation.is_some());
        // A creation list still owned by Air must not be evaluated yet.
        assert!(record(Some(&inputs)).1.is_none());
        drop(creation);
        assert!(record(None).1.is_none());
        let mut flights = Vec::new();
        for _ in 0..SETS {
            let (output, held) = record(Some(&inputs));
            let (resolved, _) = output.expect("Feature 18 evaluation");
            assert_ne!(resolved, source);
            assert!(flights.iter().all(|(other, _)| other != &resolved));
            flights.push((resolved, held.unwrap()));
        }
        // Simulate four pending flights. Only the retired slot may be written.
        assert!(record(Some(&inputs)).1.is_none());
        let (retired, held) = flights.remove(1);
        drop(held);
        let (output, held) = record(Some(&inputs));
        let (resolved, _) = output.unwrap();
        assert_eq!(resolved, retired);
        let held = held.unwrap();
        assert!(matches!(
            state.backend.upgrade().as_deref(),
            Some(runtime::Backend::SignedNgx(_))
        ));
        let set = held._set.as_ref().unwrap();
        assert_eq!(set.shape.work, work);
        let model = read(&gpu, &set.model, WRITE);
        let pixels = read(&gpu, &resolved, SHOW);
        for (name, data, width) in [("model", &model, work[0]), ("resolved", &pixels, size[0])] {
            let center = data[data.len() / 2 + width as usize / 2].to_le_bytes();
            eprintln!("NGX Feature 18 {work:?} {name} center {center:?}");
            assert!(
                center[..3]
                    .iter()
                    .all(|&v| (1..255).contains(&v) && (f32::from(v) / 255.0).is_finite())
            );
            assert!(data.iter().any(|&p| p & 0xff > 100) && data.iter().any(|&p| p & 0xff < 100));
        }
        assert!(pixels.iter().all(|&p| p >> 24 == 193));
        assert!(state.run.is_some());
    }
    choose(false);
    choose_scale(None);
    state.discard();
    assert!(state.backend.upgrade().is_none());
    assert_eq!(runtime::RELEASED.load(Relaxed) - released, 2);
    eprintln!("Feature 18: both handles released successfully");
    let issues = gpu.complaints();
    assert!(issues.is_empty(), "{issues:?}");
}

fn pq(nits: f64) -> u32 {
    let v = (nits / 10_000.0).powf(0.1593017578125);
    (1023.0 * ((0.8359375 + 18.8515625 * v) / (1.0 + 18.6875 * v)).powf(78.84375)).round() as u32
}

fn linear(v: u8) -> f64 {
    let v = f64::from(v) / 255.0;
    if v < 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(v: f64) -> u8 {
    let e = if v < 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (e * 255.0).round() as u8
}

fn channels(p: u32, bits: u32) -> [u32; 4] {
    let mask = (1 << bits) - 1;
    [p & mask, (p >> bits) & mask, (p >> (2 * bits)) & mask, p >> (3 * bits)]
}

#[test]
fn encode_resolve_identity_and_ratios() {
    let _card = crate::d3d::tests::one_at_a_time();
    let Some(gpu) = Gpu::get() else { return };
    let size = [256, 128];
    let pass = Pass::new(&gpu.device).unwrap();
    for (format, hdr) in [
        (PROXY_FORMAT, false),
        (DXGI_FORMAT_B8G8R8A8_UNORM, false),
        (DXGI_FORMAT_R10G10B10A2_UNORM, false),
        (DXGI_FORMAT_R10G10B10A2_UNORM, true),
    ] {
        let ten = format == DXGI_FORMAT_R10G10B10A2_UNORM;
        let bits = if ten { 10 } else { 8 };
        let source = texture(&gpu.device, size, format, D3D12_RESOURCE_STATE_COMMON).unwrap();
        let original = |x: u32, y: u32| {
            if ten {
                // An HDR highlight, saturated BT.2020 and an alternating pair for downsampling.
                let [r, g, b] = match x / 64 {
                    0 => [pq(60.0); 3],
                    1 => [pq(2500.0); 3],
                    2 => [pq(500.0), pq(10.0), pq(12.0)],
                    _ => [if (x + y) % 2 == 0 { 350 } else { 600 }; 3],
                };
                r | g << 10 | b << 20 | 2 << 30
            } else {
                let v = if x < 192 {
                    128
                } else if (x + y) % 2 == 0 {
                    32
                } else {
                    192
                };
                u32::from_le_bytes([v, v, v, 137])
            }
        };
        upload(&gpu, &source, D3D12_RESOURCE_STATE_COMMON, original);
        for scale in [1.0, 0.5] {
            let shape = Shape::of(&source, size, format, hdr, scale).unwrap();
            let set = Set::new(&gpu.device, shape, 0).unwrap();
            gpu.run(|list| {
                set.encode(&pass, list, &source);
                // SAFETY: same shape and format, both at their rest states.
                unsafe {
                    turn(list, &set.proxy, READ, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    turn(list, &set.model, WRITE, D3D12_RESOURCE_STATE_COPY_DEST);
                    list.CopyResource(&set.model, &set.proxy);
                    turn(list, &set.model, D3D12_RESOURCE_STATE_COPY_DEST, WRITE);
                    turn(list, &set.proxy, D3D12_RESOURCE_STATE_COPY_SOURCE, READ);
                }
                set.resolve(&pass, list, &source);
            });
            let proxy = read(&gpu, &set.proxy, READ);
            let identity = read(&gpu, &set.resolved, SHOW);
            for (i, pixel) in identity.into_iter().enumerate() {
                let want = channels(original(i as u32 % size[0], i as u32 / size[0]), bits);
                let got = channels(pixel, bits);
                assert_eq!(want[3], got[3]);
                assert!(
                    (0..3).all(|c| got[c].abs_diff(want[c]) <= 2),
                    "{scale} {hdr} {i}: {got:?} vs {want:?}"
                );
            }
            if !ten && scale == 0.5 {
                let expected = srgb((linear(32) + linear(192)) / 2.0);
                assert!((proxy[120] as u8).abs_diff(expected) <= 1);
            }
            let given = if hdr { [255, 255, 255, 255] } else { [160, 96, 128, 255] };
            upload(&gpu, &set.model, WRITE, |_, _| u32::from_le_bytes(given));
            gpu.run(|list| set.resolve(&pass, list, &source));
            let changed = read(&gpu, &set.resolved, SHOW);
            let got = channels(changed[32], bits);
            let shown = proxy[0].to_le_bytes();
            if hdr {
                let white = f64::from(shape.constants().white);
                let peak = 60.0 / white;
                assert!(shown[0].abs_diff(srgb(peak / (1.0 + peak * peak).sqrt())) <= 1);
                let ratio = (peak + 0.05) * 1.05 / (linear(shown[0]) + 0.05) - 0.05;
                let expected = pq(white * ratio.min(peak * 2.0 + 0.02));
                assert!((0..3).all(|c| got[c].abs_diff(expected) <= 2), "{got:?} vs {expected}");
                let highlight = channels(changed[96], bits)[0];
                assert!((pq(2400.0)..pq(3000.0)).contains(&highlight), "{highlight}");
            } else {
                let max = (1 << bits) - 1;
                for c in 0..3 {
                    let expected = (f64::from(given[c]) * f64::from(max) / 255.0).round() as u32;
                    assert!(got[c].abs_diff(expected) <= 3, "{got:?} vs {expected}");
                }
            }
            eprintln!("DXIL {format:?} HDR={hdr} scale={scale} identity, alpha and transfer passed");
        }
    }
    let issues = gpu.complaints();
    assert!(issues.is_empty(), "{issues:?}");
}
