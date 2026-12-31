use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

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

pub struct GpuOverlayLayer {
    pub tex: ID3D11Texture2D,
    pub src_w: u32,
    pub src_h: u32,
    pub dst_rect: RECT,
    pub alpha: f32,
}

pub struct D3D11GpuCompositor {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    nv12_enum: ID3D11VideoProcessorEnumerator,
    nv12_proc: ID3D11VideoProcessor,
    nv12_tex: ID3D11Texture2D,
    nv12_out_view: ID3D11VideoProcessorOutputView,
    nv12_staging: ID3D11Texture2D,
    prev_enum: ID3D11VideoProcessorEnumerator,
    prev_proc: ID3D11VideoProcessor,
    prev_tex: ID3D11Texture2D,
    prev_out_view: ID3D11VideoProcessorOutputView,
    prev_staging: ID3D11Texture2D,
    pub src_w: u32,
    pub src_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub prev_w: u32,
    pub prev_h: u32,
}

impl D3D11GpuCompositor {
    pub fn new(
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
        prev_w: u32,
        prev_h: u32,
    ) -> Option<Self> {
        unsafe {
            let video_device: ID3D11VideoDevice = device.cast().ok()?;
            let video_context: ID3D11VideoContext = context.cast().ok()?;

            let nv12_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputWidth: src_w,
                InputHeight: src_h,
                OutputWidth: out_w,
                OutputHeight: out_h,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                ..Default::default()
            };
            let nv12_enum = video_device.CreateVideoProcessorEnumerator(&nv12_desc).ok()?;
            let nv12_proc = video_device.CreateVideoProcessor(&nv12_enum, 0).ok()?;

            let nv12_tex = create_tex(&device, out_w, out_h, DXGI_FORMAT_NV12, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0)?;
            let nv12_staging = create_tex(&device, out_w, out_h, DXGI_FORMAT_NV12, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)?;
            let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let mut nv12_out_view: Option<ID3D11VideoProcessorOutputView> = None;
            video_device
                .CreateVideoProcessorOutputView(&nv12_tex, &nv12_enum, &out_view_desc, Some(&mut nv12_out_view))
                .ok()?;
            let nv12_out_view = nv12_out_view?;

            let prev_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputWidth: src_w,
                InputHeight: src_h,
                OutputWidth: prev_w,
                OutputHeight: prev_h,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                ..Default::default()
            };
            let prev_enum = video_device.CreateVideoProcessorEnumerator(&prev_desc).ok()?;
            let prev_proc = video_device.CreateVideoProcessor(&prev_enum, 0).ok()?;

            let prev_tex = create_tex(&device, prev_w, prev_h, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0)?;
            let prev_staging = create_tex(&device, prev_w, prev_h, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)?;
            let mut prev_out_view: Option<ID3D11VideoProcessorOutputView> = None;
            video_device
                .CreateVideoProcessorOutputView(&prev_tex, &prev_enum, &out_view_desc, Some(&mut prev_out_view))
                .ok()?;
            let prev_out_view = prev_out_view?;

            Some(Self {
                device,
                context,
                video_device,
                video_context,
                nv12_enum,
                nv12_proc,
                nv12_tex,
                nv12_out_view,
                nv12_staging,
                prev_enum,
                prev_proc,
                prev_tex,
                prev_out_view,
                prev_staging,
                src_w,
                src_h,
                out_w,
                out_h,
                prev_w,
                prev_h,
            })
        }
    }

    pub fn create_bgra_layer(&self, bgra: &[u8], w: u32, h: u32, dst_rect: RECT, alpha: f32) -> Option<GpuOverlayLayer> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: 0,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let init = windows::Win32::Graphics::Direct3D11::D3D11_SUBRESOURCE_DATA {
                pSysMem: bgra.as_ptr() as *const _,
                SysMemPitch: w * 4,
                SysMemSlicePitch: 0,
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            self.device.CreateTexture2D(&desc, Some(&init), Some(&mut tex)).ok()?;
            Some(GpuOverlayLayer {
                tex: tex?,
                src_w: w,
                src_h: h,
                dst_rect,
                alpha,
            })
        }
    }

    pub fn compose_to_nv12(
        &self,
        src_tex: &ID3D11Texture2D,
        crop: RECT,
        overlays: &[GpuOverlayLayer],
        out_nv12: &mut Vec<u8>,
    ) -> bool {
        unsafe {
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 },
                },
            };
            let mut base_view = None;
            if self
                .video_device
                .CreateVideoProcessorInputView(src_tex, &self.nv12_enum, &in_desc, Some(&mut base_view))
                .is_err()
            {
                return false;
            }
            let Some(base_view) = base_view else {
                return false;
            };

            let dst_full = RECT {
                left: 0,
                top: 0,
                right: self.out_w as i32,
                bottom: self.out_h as i32,
            };
            self.video_context.VideoProcessorSetStreamSourceRect(&self.nv12_proc, 0, true, Some(&crop));
            self.video_context.VideoProcessorSetStreamDestRect(&self.nv12_proc, 0, true, Some(&dst_full));
            self.video_context.VideoProcessorSetStreamAlpha(&self.nv12_proc, 0, false, 1.0);

            let mut streams = Vec::with_capacity(1 + overlays.len());
            streams.push(D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(base_view)),
                ..Default::default()
            });

            let mut ov_views = Vec::with_capacity(overlays.len());
            for (idx, ov) in overlays.iter().enumerate() {
                let mut v = None;
                if self
                    .video_device
                    .CreateVideoProcessorInputView(&ov.tex, &self.nv12_enum, &in_desc, Some(&mut v))
                    .is_ok()
                {
                    if let Some(iv) = v {
                        let s_idx = (idx + 1) as u32;
                        let ov_src = RECT {
                            left: 0,
                            top: 0,
                            right: ov.src_w as i32,
                            bottom: ov.src_h as i32,
                        };
                        self.video_context.VideoProcessorSetStreamSourceRect(&self.nv12_proc, s_idx, true, Some(&ov_src));
                        self.video_context.VideoProcessorSetStreamDestRect(&self.nv12_proc, s_idx, true, Some(&ov.dst_rect));
                        self.video_context.VideoProcessorSetStreamAlpha(&self.nv12_proc, s_idx, true, ov.alpha);
                        ov_views.push(iv.clone());
                        streams.push(D3D11_VIDEO_PROCESSOR_STREAM {
                            Enable: true.into(),
                            pInputSurface: std::mem::ManuallyDrop::new(Some(iv)),
                            ..Default::default()
                        });
                    }
                }
            }

            let blt_ok = self
                .video_context
                .VideoProcessorBlt(&self.nv12_proc, &self.nv12_out_view, 0, &streams)
                .is_ok();

            for st in &mut streams {
                std::mem::ManuallyDrop::drop(&mut st.pInputSurface);
            }
            drop(ov_views);

            if !blt_ok {
                return false;
            }

            self.context.CopyResource(&self.nv12_staging, &self.nv12_tex);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self.context.Map(&self.nv12_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).is_err() {
                return false;
            }
            let pitch = mapped.RowPitch as usize;
            let w = self.out_w as usize;
            let h = self.out_h as usize;
            let y_size = w * h;
            let uv_h = h / 2;
            out_nv12.resize(y_size + y_size / 2, 128);
            let src = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * (h + uv_h));
            for row in 0..h {
                out_nv12[row * w..(row + 1) * w].copy_from_slice(&src[row * pitch..row * pitch + w]);
            }
            let uv_src_base = h * pitch;
            for row in 0..uv_h {
                let s0 = uv_src_base + row * pitch;
                let d0 = y_size + row * w;
                out_nv12[d0..d0 + w].copy_from_slice(&src[s0..s0 + w]);
            }
            self.context.Unmap(&self.nv12_staging, 0);
            true
        }
    }

    pub fn compose_to_preview_bgra(
        &self,
        src_tex: &ID3D11Texture2D,
        crop: RECT,
        out_bgra: &mut Vec<u8>,
    ) -> bool {
        unsafe {
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 },
                },
            };
            let mut base_view = None;
            if self
                .video_device
                .CreateVideoProcessorInputView(src_tex, &self.prev_enum, &in_desc, Some(&mut base_view))
                .is_err()
            {
                return false;
            }
            let Some(base_view) = base_view else {
                return false;
            };
            let dst_full = RECT {
                left: 0,
                top: 0,
                right: self.prev_w as i32,
                bottom: self.prev_h as i32,
            };
            self.video_context.VideoProcessorSetStreamSourceRect(&self.prev_proc, 0, true, Some(&crop));
            self.video_context.VideoProcessorSetStreamDestRect(&self.prev_proc, 0, true, Some(&dst_full));
            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(base_view)),
                ..Default::default()
            }];
            let blt_ok = self
                .video_context
                .VideoProcessorBlt(&self.prev_proc, &self.prev_out_view, 0, &streams)
                .is_ok();
            std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
            if !blt_ok {
                return false;
            }

            self.context.CopyResource(&self.prev_staging, &self.prev_tex);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self.context.Map(&self.prev_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).is_err() {
                return false;
            }
            let pitch = mapped.RowPitch as usize;
            let row_bytes = (self.prev_w as usize) * 4;
            let h = self.prev_h as usize;
            out_bgra.resize(row_bytes * h, 255);
            let src = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * h);
            for row in 0..h {
                out_bgra[row * row_bytes..(row + 1) * row_bytes]
                    .copy_from_slice(&src[row * pitch..row * pitch + row_bytes]);
            }
            self.context.Unmap(&self.prev_staging, 0);
            true
        }
    }
}

fn create_tex(
    device: &ID3D11Device,
    w: u32,
    h: u32,
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    usage: windows::Win32::Graphics::Direct3D11::D3D11_USAGE,
    bind: u32,
    cpu: u32,
) -> Option<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: usage,
        BindFlags: bind,
        CPUAccessFlags: cpu,
        MiscFlags: 0,
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut tex)).ok()?;
    }
    tex
}

pub fn bgra_to_rgba(bgra: &[u8], out_rgba: &mut Vec<u8>) {
    out_rgba.resize(bgra.len(), 255);
    for (dst, src) in out_rgba.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = 255;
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
