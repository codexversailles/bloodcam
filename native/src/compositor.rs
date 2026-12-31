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

pub fn scale_pitched_bgra_box(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_pitch: usize,
    dst_w: u32,
    dst_h: u32,
    dst: &mut Vec<u8>,
) {
    let dw = (dst_w & !1).max(2) as usize;
    let dh = (dst_h & !1).max(2) as usize;
    dst.resize(dw * dh * 4, 255);
    let sw = src_w as usize;
    let sh = src_h as usize;
    if sw == 0 || sh == 0 || src.len() < src_pitch * sh {
        return;
    }
    for dy in 0..dh {
        let y0 = (dy * sh) / dh;
        let y1 = (((dy + 1) * sh) / dh).max(y0 + 1).min(sh);
        let dst_row = dy * dw * 4;
        for dx in 0..dw {
            let x0 = (dx * sw) / dw;
            let x1 = (((dx + 1) * sw) / dw).max(x0 + 1).min(sw);
            let mut b_sum: u32 = 0;
            let mut g_sum: u32 = 0;
            let mut r_sum: u32 = 0;
            let mut count: u32 = 0;
            for sy in y0..y1 {
                let srow = sy * src_pitch;
                for sx in x0..x1 {
                    let si = srow + sx * 4;
                    b_sum += src[si] as u32;
                    g_sum += src[si + 1] as u32;
                    r_sum += src[si + 2] as u32;
                    count += 1;
                }
            }
            let di = dst_row + dx * 4;
            dst[di] = (b_sum / count) as u8;
            dst[di + 1] = (g_sum / count) as u8;
            dst[di + 2] = (r_sum / count) as u8;
            dst[di + 3] = 255;
        }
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
    if src_w == 0 || src_h == 0 || src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return;
    }
    if src_w == dw && src_h == dh {
        dst.copy_from_slice(&src[..n]);
        return;
    }
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw_u = dw as usize;
    let dh_u = dh as usize;

    if dw <= src_w && dh <= src_h {
        for dy in 0..dh_u {
            let y0 = (dy * sh) / dh_u;
            let y1 = (((dy + 1) * sh) / dh_u).max(y0 + 1).min(sh);
            let dst_row = dy * dw_u * 4;
            for dx in 0..dw_u {
                let x0 = (dx * sw) / dw_u;
                let x1 = (((dx + 1) * sw) / dw_u).max(x0 + 1).min(sw);
                let mut r_sum: u32 = 0;
                let mut g_sum: u32 = 0;
                let mut b_sum: u32 = 0;
                let mut count: u32 = 0;
                for sy in y0..y1 {
                    let srow = sy * sw * 4;
                    for sx in x0..x1 {
                        let si = srow + sx * 4;
                        r_sum += src[si] as u32;
                        g_sum += src[si + 1] as u32;
                        b_sum += src[si + 2] as u32;
                        count += 1;
                    }
                }
                let di = dst_row + dx * 4;
                dst[di] = (r_sum / count) as u8;
                dst[di + 1] = (g_sum / count) as u8;
                dst[di + 2] = (b_sum / count) as u8;
                dst[di + 3] = 255;
            }
        }
    } else {
        let sx_ratio = (src_w as f32) / (dw as f32);
        let sy_ratio = (src_h as f32) / (dh as f32);
        for dy in 0..dh_u {
            let fy = ((dy as f32 + 0.5) * sy_ratio - 0.5).clamp(0.0, (src_h - 1) as f32);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(sh - 1);
            let wy = fy - (y0 as f32);
            let dst_row = dy * dw_u * 4;
            for dx in 0..dw_u {
                let fx = ((dx as f32 + 0.5) * sx_ratio - 0.5).clamp(0.0, (src_w - 1) as f32);
                let x0 = fx.floor() as usize;
                let x1 = (x0 + 1).min(sw - 1);
                let wx = fx - (x0 as f32);

                let i00 = (y0 * sw + x0) * 4;
                let i10 = (y0 * sw + x1) * 4;
                let i01 = (y1 * sw + x0) * 4;
                let i11 = (y1 * sw + x1) * 4;
                let w00 = (1.0 - wx) * (1.0 - wy);
                let w10 = wx * (1.0 - wy);
                let w01 = (1.0 - wx) * wy;
                let w11 = wx * wy;
                let di = dst_row + dx * 4;
                for c in 0..3 {
                    let v = src[i00 + c] as f32 * w00
                        + src[i10 + c] as f32 * w10
                        + src[i01 + c] as f32 * w01
                        + src[i11 + c] as f32 * w11;
                    dst[di + c] = v.round().clamp(0.0, 255.0) as u8;
                }
                dst[di + 3] = 255;
            }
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
