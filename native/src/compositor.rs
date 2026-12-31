use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};

pub fn probe_d3d11_hardware() -> bool {
    unsafe {
        let mut dev: Option<ID3D11Device> = None;
        let levels = [D3D_FEATURE_LEVEL_11_0];
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            None,
        )
        .is_ok()
            && dev.is_some()
    }
}

pub fn scale_rgba_bilinear(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    dst: &mut Vec<u8>,
) {
    let dw = (dst_w & !1).max(2);
    let dh = (dst_h & !1).max(2);
    dst.resize((dw as usize) * (dh as usize) * 4, 255);
    let n = dst.len();
    if src_w == dw && src_h == dh && src.len() >= n {
        dst.copy_from_slice(&src[..n]);
        return;
    }
    let sx_ratio = (src_w as f32) / (dw as f32);
    let sy_ratio = (src_h as f32) / (dh as f32);
    for dy in 0..dh {
        let sy = ((dy as f32) * sy_ratio).min((src_h - 1) as f32) as u32;
        let src_row = (sy * src_w * 4) as usize;
        let dst_row = (dy * dw * 4) as usize;
        for dx in 0..dw {
            let sx = ((dx as f32) * sx_ratio).min((src_w - 1) as f32) as u32;
            let si = src_row + (sx * 4) as usize;
            let di = dst_row + (dx * 4) as usize;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
}

pub fn composite_overlay_rgba(
    canvas: &mut [u8],
    canvas_w: u32,
    canvas_h: u32,
    overlay: &[u8],
    ov_w: u32,
    ov_h: u32,
    dst_x: i32,
    dst_y: i32,
) {
    for oy in 0..ov_h {
        let cy = dst_y + oy as i32;
        if cy < 0 || cy >= canvas_h as i32 {
            continue;
        }
        for ox in 0..ov_w {
            let cx = dst_x + ox as i32;
            if cx < 0 || cx >= canvas_w as i32 {
                continue;
            }
            let si = ((oy * ov_w + ox) * 4) as usize;
            let di = (((cy as u32) * canvas_w + (cx as u32)) * 4) as usize;
            let a = overlay[si + 3] as u32;
            if a == 255 {
                canvas[di..di + 4].copy_from_slice(&overlay[si..si + 4]);
            } else if a > 0 {
                let inv = 255 - a;
                canvas[di] = ((overlay[si] as u32 * a + canvas[di] as u32 * inv) / 255) as u8;
                canvas[di + 1] =
                    ((overlay[si + 1] as u32 * a + canvas[di + 1] as u32 * inv) / 255) as u8;
                canvas[di + 2] =
                    ((overlay[si + 2] as u32 * a + canvas[di + 2] as u32 * inv) / 255) as u8;
                canvas[di + 3] = 255;
            }
        }
    }
}

pub fn rgba_to_nv12(rgba: &[u8], width: u32, height: u32, nv12: &mut Vec<u8>) {
    let w = (width & !1).max(2) as usize;
    let h = (height & !1).max(2) as usize;
    let y_size = w * h;
    nv12.resize(y_size + y_size / 2, 128);

    for row in 0..h {
        let rgba_row = row * w * 4;
        let y_row = row * w;
        for col in 0..w {
            let p = rgba_row + col * 4;
            let r = rgba[p] as i32;
            let g = rgba[p + 1] as i32;
            let b = rgba[p + 2] as i32;
            let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            nv12[y_row + col] = y.clamp(16, 235) as u8;
        }
    }

    let uv_base = y_size;
    for row in (0..h).step_by(2) {
        let uv_row = uv_base + (row / 2) * w;
        for col in (0..w).step_by(2) {
            let p00 = (row * w + col) * 4;
            let p01 = p00 + 4;
            let p10 = ((row + 1) * w + col) * 4;
            let p11 = p10 + 4;
            let r = (rgba[p00] as i32 + rgba[p01] as i32 + rgba[p10] as i32 + rgba[p11] as i32) >> 2;
            let g = (rgba[p00 + 1] as i32
                + rgba[p01 + 1] as i32
                + rgba[p10 + 1] as i32
                + rgba[p11 + 1] as i32)
                >> 2;
            let b = (rgba[p00 + 2] as i32
                + rgba[p01 + 2] as i32
                + rgba[p10 + 2] as i32
                + rgba[p11 + 2] as i32)
                >> 2;
            let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
            nv12[uv_row + col] = u.clamp(16, 240) as u8;
            nv12[uv_row + col + 1] = v.clamp(16, 240) as u8;
        }
    }
}
