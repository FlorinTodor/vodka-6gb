// VODKA Continued, 2026-12-26. Isolate tests sharing the renderer device and counters.
//! DLSS on the card, through the recorder: a picture of one colour comes out as that colour, at the output's size.
use super::sheet::fill;
use super::*;
use crate::render::dlss;
use crate::render::textures::Tex;

/// The middle texel of a texture of four halves, which is at home.
fn middle(d: &Desk, tex: &Tex, [width, height]: [u32; 2]) -> [f32; 4] {
    let row = (width * 8).next_multiple_of(256);
    let bytes = u64::from(row) * u64::from(height);
    let to = crate::render::testgpu::committed(&d.gpu.device, D3D12_HEAP_TYPE_DEFAULT, bytes, D3D12_RESOURCE_FLAG_NONE);
    let mut from = D3D12_TEXTURE_COPY_LOCATION { pResource: unsafe { std::mem::transmute_copy(&tex.resource) }, ..Default::default() };
    from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    let mut into = D3D12_TEXTURE_COPY_LOCATION { pResource: unsafe { std::mem::transmute_copy(&to) }, ..Default::default() };
    into.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    into.Anonymous.PlacedFootprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        Offset: 0,
        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(10), Width: width, Height: height, Depth: 1, RowPitch: row },
    };
    // SAFETY: a copy of a whole texture into a buffer that has the room.
    d.gpu.run(|list| unsafe { list.CopyTextureRegion(&into, 0, 0, 0, &from, None) });
    let at = u64::from(row) * u64::from(height / 2) + u64::from(width / 2) * 8;
    let half = |b: &[u8]| {
        let h = u16::from_le_bytes([b[0], b[1]]);
        let (e, m) = (i32::from(h >> 10 & 31), f32::from(h & 1023));
        let v = if e == 0 { m / 1024.0 * 2f32.powi(-14) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) };
        if h >> 15 == 1 { -v } else { v }
    };
    let got = d.gpu.read_buffer(&to, at, 8);
    std::array::from_fn(|i| half(&got[2 * i..]))
}

#[test]
#[ignore = "wants NVIDIA's model (LARP_DLSS_PATH)"]
fn a_plain_picture_comes_out_plain_and_larger() {
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(mut d) = Desk::new("dlss", &[], &[]) else { panic!("no card") };
    println!("{}", dlss::ready(&d.gpu.device).expect("DLSS"));
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    for (render, output) in [([1280, 720], [1920, 1080]), ([2560, 1440], [3840, 2160])] {
        let base = 0xa000 + output[0] as usize * 0x100;
        let want = [0.5, 0.25, 0.125, 1.0];
        let these = [
            (shape(render, 10, TARGET), want),
            (shape(render, 40, DEPTH), [0.25, 0.0, 0.0, 0.0]),
            (shape(render, 34, TARGET), [0.0; 4]),
            (shape(output, 10, UNORDERED | TARGET), [0.0; 4]),
        ];
        let textures: Vec<Arc<Tex>> = these.iter().enumerate().map(|(i, (s, _))| d.r.textures.of(base + 0x10 * i, s).expect("a texture")).collect();
        let context = dlss::tests::begins(render);
        // SAFETY: the context's thread.
        unsafe {
            let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
            assert!(rec.aside(&textures, |list| textures.iter().zip(&these).for_each(|(t, (_, value))| fill(&d, list, t, *value))));
            for _ in 0..8 {
                let mut result = Err("nothing was recorded".to_owned());
                rec.upscale([base, base + 0x10, base + 0x20, 0, 0, 0, base + 0x30], |list, given| {
                    result = dlss::tests::picture(context, list, given, [render, output]);
                })
                .unwrap();
                result.unwrap();
            }
            rec.end();
            d.rec = rec;
        }
        dlss::tests::end(context);
        let got = middle(&d, &textures[3], output);
        println!("{render:?} to {output:?}: {got:?}, of {want:?}");
        assert!(got.iter().zip(&want).take(3).all(|(g, w)| (g - w).abs() < 0.03), "{got:?}");
    }
    d.quiet();
}

#[test]
fn fsr_gpu_readback() { vendor_readback(&[true]); }

#[test]
fn xess_gpu_readback() { vendor_readback(&[false]); }

#[test]
fn switching_gpu_readback() { vendor_readback(&[true, false, true]); }

fn vendor_readback(sequence: &[bool]) {
    use crate::render::{fsr, xess};
    let name = match sequence { [true] => "fsr", [false] => "xess", _ => "switching" };
    if (sequence.contains(&true) && !fsr::installed()) || (sequence.contains(&false) && !xess::installed()) {
        println!("{name} skipped, runtime absent");
        return;
    }
    let _card_test = crate::d3d::tests::one_at_a_time();
    let Some(mut d) = Desk::new(name, &[], &[]) else { panic!("no D3D12 test device") };
    if std::env::var("HUSTLER_D3D_DEBUG").as_deref() == Ok("1") {
        d.gpu.device.cast::<ID3D12InfoQueue>().expect("D3D12 debug layer required");
    }
    // SAFETY: use the adapter of the actual test device, even on multi-GPU machines.
    unsafe {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory4, IDXGIAdapter1};
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(d.gpu.device.GetAdapterLuid()).unwrap();
        let desc = adapter.GetDesc1().unwrap();
        println!("{name} on {}", String::from_utf16_lossy(&desc.Description).trim_end_matches('\0'));
    }
    let (render, output) = ([1280, 720], [1920, 1080]);
    let shape = |[w, h]: [u32; 2], format, flags| [3, 0, 0, 0, w, 0, h, 1 | 1 << 16, format, 1, 0, 0, flags, 0u32];
    let base = 0xb000;
    let want = [0.5, 0.25, 0.125, 1.0];
    let these = [
        (shape(render, 10, TARGET), want),
        (shape(render, 40, DEPTH), [0.25, 0.0, 0.0, 0.0]),
        (shape(render, 34, TARGET), [0.0; 4]),
        (shape(output, 10, UNORDERED | TARGET), [0.0; 4]),
        (shape(render, 61, TARGET), [0.0; 4]),
        (shape(render, 61, TARGET), [0.0; 4]),
    ];
    let textures: Vec<Arc<Tex>> = these.iter().enumerate().map(|(i, (s, _))| d.r.textures.of(base + 0x10 * i, s).unwrap()).collect();
    let mut rec = std::mem::replace(&mut d.rec, Recorder::new(d.r.clone(), d.ctx, false, Arc::default()).unwrap());
    // SAFETY: owned recorder on its context thread. AtOnce waits for each list.
    unsafe {
        assert!(rec.aside(&textures, |list| textures.iter().zip(&these).for_each(|(t, (_, value))| fill(&d, list, t, *value))));
    }
    d.quiet();
    let mut vendor = dlss::tests::Vendor::new(&d.gpu.device, render, output);
    let missing = d.m.take(0x100);
    for (turn, &amd) in sequence.iter().enumerate() {
        let name = if amd { "FSR" } else { "XeSS" };
        // Clear the previous result so a missed dispatch cannot pass on an old pixel.
        unsafe {
            assert!(rec.aside(&textures[3..4], |list| fill(&d, list, &textures[3], [0.0; 4])));
        }
        d.quiet();
        vendor.switch(amd, turn as u64);
        for i in 0..4 {
            // A nonresident optional texture is treated as absent.
            let masks = if amd && i >= 2 { [base + 0x40, base + 0x50] } else { [0; 2] };
            let exposure = if i == 1 { missing } else { 0 };
            let mut result = Err("nothing was recorded".to_owned());
            // SAFETY: recorder and textures remain live through execution.
            unsafe {
                rec.upscale([base, base + 0x10, base + 0x20, exposure, masks[0], masks[1], base + 0x30], |list, given| {
                    result = vendor.picture(list, given, i);
                }).unwrap();
            }
            result.unwrap();
        }
        let got = middle(&d, &textures[3], output);
        println!("{name} {render:?} to {output:?}: {got:?}");
        assert!(got.iter().zip(&want).take(3).all(|(g, w)| (g - w).abs() < 0.05), "{got:?}");
        let complaints = d.gpu.complaints();
        assert!(complaints.is_empty(), "{}", complaints.join(" | "));
    }
    drop(vendor);
    let complaints = d.gpu.complaints();
    let debug = if d.gpu.device.cast::<ID3D12InfoQueue>().is_ok() { "active" } else { "unavailable" };
    println!("{name} debug queue {debug}, {} complaints", complaints.len());
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
    d.quiet();
}
