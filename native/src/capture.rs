use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::core::{BOOL, Interface};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIDevice, IDXGIOutput1,
    IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFOEXW, ReleaseDC, SRCCOPY, SelectObject, BitBlt,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible,
};

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct WindowSourceInfo {
    pub hwnd: u64,
    pub pid: u32,
    pub width: u32,
    pub height: u32,
    pub title: String,
}

pub fn list_displays() -> Vec<DisplayInfo> {
    let mut out: Vec<DisplayInfo> = Vec::new();
    unsafe extern "system" fn callback(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let vec = unsafe { &mut *(data.0 as *mut Vec<DisplayInfo>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _) }.as_bool() {
            let rc = info.monitorInfo.rcMonitor;
            let w = (rc.right - rc.left).max(2) as u32;
            let h = (rc.bottom - rc.top).max(2) as u32;
            let primary = (info.monitorInfo.dwFlags & 1) != 0;
            let idx = vec.len() as u32;
            vec.push(DisplayInfo {
                x: rc.left,
                y: rc.top,
                width: w,
                height: h,
                primary,
                label: format!("Display {} ({}x{})", idx + 1, w, h),
            });
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(callback), LPARAM(&mut out as *mut _ as isize));
    }
    if out.is_empty() {
        out.push(DisplayInfo {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            primary: true,
            label: "Display 1 (1920x1080)".to_string(),
        });
    }
    out
}

pub fn list_windows() -> Vec<WindowSourceInfo> {
    let mut out: Vec<WindowSourceInfo> = Vec::new();
    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        let vec = unsafe { &mut *(data.0 as *mut Vec<WindowSourceInfo>) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let got = GetWindowTextW(hwnd, &mut buf);
            if got <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&buf[..got as usize]);
            let mut rc = RECT::default();
            if GetWindowRect(hwnd, &mut rc).is_ok() {
                let w = (rc.right - rc.left).max(0) as u32;
                let h = (rc.bottom - rc.top).max(0) as u32;
                if w >= 64 && h >= 64 {
                    let mut pid: u32 = 0;
                    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    vec.push(WindowSourceInfo {
                        hwnd: hwnd.0 as usize as u64,
                        pid,
                        width: w,
                        height: h,
                        title,
                    });
                }
            }
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

pub fn capture_rect_rgba(x: i32, y: i32, width: u32, height: u32, out_rgba: &mut Vec<u8>) -> bool {
    let w = (width & !1).max(2);
    let h = (height & !1).max(2);
    let byte_len = (w as usize) * (h as usize) * 4;
    out_rgba.resize(byte_len, 255);

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            fill_fallback_pattern(w, h, out_rgba);
            return false;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            fill_fallback_pattern(w, h, out_rgba);
            return false;
        }
        let bmp = CreateCompatibleBitmap(screen_dc, w as i32, h as i32);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            fill_fallback_pattern(w, h, out_rgba);
            return false;
        }
        let old = SelectObject(mem_dc, bmp.into());
        let ok = BitBlt(mem_dc, 0, 0, w as i32, h as i32, Some(screen_dc), x, y, SRCCOPY).is_ok();

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = if ok {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                h,
                Some(out_rgba.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        if lines <= 0 {
            fill_fallback_pattern(w, h, out_rgba);
            return false;
        }

        for px in out_rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        true
    }
}

pub struct DxgiDuplicator {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    staging_w: u32,
    staging_h: u32,
    gpu_copy: Option<ID3D11Texture2D>,
    gpu_w: u32,
    gpu_h: u32,
}

impl DxgiDuplicator {
    pub fn open(display_index: u32) -> Option<Self> {
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .ok()?;
            let device = device?;
            let context = context?;
            let dxgi_dev: IDXGIDevice = device.cast().ok()?;
            let adapter = dxgi_dev.GetAdapter().ok()?;
            let output = adapter.EnumOutputs(display_index).or_else(|_| adapter.EnumOutputs(0)).ok()?;
            let output1: IDXGIOutput1 = output.cast().ok()?;
            let dupl = output1.DuplicateOutput(&device).ok()?;
            Some(Self {
                device,
                context,
                dupl,
                staging: None,
                staging_w: 0,
                staging_h: 0,
                gpu_copy: None,
                gpu_w: 0,
                gpu_h: 0,
            })
        }
    }

    pub fn device(&self) -> ID3D11Device {
        self.device.clone()
    }

    pub fn context(&self) -> ID3D11DeviceContext {
        self.context.clone()
    }

    pub fn acquire_gpu_copy(&mut self, timeout_ms: u32) -> Result<Option<(ID3D11Texture2D, u32, u32)>, ()> {
        unsafe {
            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            match self.dupl.AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                Err(_) => return Err(()),
            }
            let Some(res) = resource else {
                let _ = self.dupl.ReleaseFrame();
                return Ok(None);
            };
            let Ok(tex) = res.cast::<ID3D11Texture2D>() else {
                let _ = self.dupl.ReleaseFrame();
                return Err(());
            };
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            if self.gpu_copy.is_none() || self.gpu_w != desc.Width || self.gpu_h != desc.Height {
                let mut gdesc = desc;
                gdesc.Usage = D3D11_USAGE_DEFAULT;
                gdesc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                gdesc.CPUAccessFlags = 0;
                gdesc.MiscFlags = 0;
                let mut gt: Option<ID3D11Texture2D> = None;
                if self.device.CreateTexture2D(&gdesc, None, Some(&mut gt)).is_err() || gt.is_none() {
                    let _ = self.dupl.ReleaseFrame();
                    return Err(());
                }
                self.gpu_copy = gt;
                self.gpu_w = desc.Width;
                self.gpu_h = desc.Height;
            }
            let dst = self.gpu_copy.as_ref().unwrap();
            self.context.CopyResource(dst, &tex);
            let _ = self.dupl.ReleaseFrame();
            Ok(Some((dst.clone(), self.gpu_w, self.gpu_h)))
        }
    }

    pub fn capture_scaled_bgra(
        &mut self,
        timeout_ms: u32,
        dst_w: u32,
        dst_h: u32,
        out_bgra: &mut Vec<u8>,
    ) -> Result<bool, ()> {
        unsafe {
            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            match self.dupl.AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(_) => return Err(()),
            }
            let res = match resource {
                Some(r) => r,
                None => {
                    let _ = self.dupl.ReleaseFrame();
                    return Ok(false);
                }
            };
            let tex_res: Result<ID3D11Texture2D, _> = res.cast();
            let Ok(tex) = tex_res else {
                let _ = self.dupl.ReleaseFrame();
                return Err(());
            };
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            if self.staging.is_none() || self.staging_w != desc.Width || self.staging_h != desc.Height {
                let mut sdesc = desc;
                sdesc.Usage = D3D11_USAGE_STAGING;
                sdesc.BindFlags = 0;
                sdesc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                sdesc.MiscFlags = 0;
                let mut st: Option<ID3D11Texture2D> = None;
                if self.device.CreateTexture2D(&sdesc, None, Some(&mut st)).is_err() || st.is_none() {
                    let _ = self.dupl.ReleaseFrame();
                    return Err(());
                }
                self.staging = st;
                self.staging_w = desc.Width;
                self.staging_h = desc.Height;
            }
            let staging = self.staging.as_ref().unwrap();
            self.context.CopyResource(staging, &tex);
            let _ = self.dupl.ReleaseFrame();

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).is_err() {
                return Err(());
            }
            let pitch = mapped.RowPitch as usize;
            let src_slice = std::slice::from_raw_parts(
                mapped.pData as *const u8,
                pitch * (desc.Height as usize),
            );
            crate::compositor::scale_pitched_bgra_box(
                src_slice,
                desc.Width,
                desc.Height,
                pitch,
                dst_w,
                dst_h,
                out_bgra,
            );
            self.context.Unmap(staging, 0);
            Ok(true)
        }
    }
}

pub fn capture_rect_bgra(x: i32, y: i32, width: u32, height: u32, out_bgra: &mut Vec<u8>) -> bool {
    let w = (width & !1).max(2);
    let h = (height & !1).max(2);
    let byte_len = (w as usize) * (h as usize) * 4;
    out_bgra.resize(byte_len, 255);
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            fill_fallback_pattern(w, h, out_bgra);
            return false;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            fill_fallback_pattern(w, h, out_bgra);
            return false;
        }
        let bmp = CreateCompatibleBitmap(screen_dc, w as i32, h as i32);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            fill_fallback_pattern(w, h, out_bgra);
            return false;
        }
        let old = SelectObject(mem_dc, bmp.into());
        let ok = BitBlt(mem_dc, 0, 0, w as i32, h as i32, Some(screen_dc), x, y, SRCCOPY).is_ok();
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = if ok {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                h,
                Some(out_bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        if lines <= 0 {
            fill_fallback_pattern(w, h, out_bgra);
            return false;
        }
        true
    }
}

fn fill_fallback_pattern(w: u32, h: u32, out: &mut [u8]) {
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            out[idx] = ((x * 255) / w.max(1)) as u8;
            out[idx + 1] = ((y * 255) / h.max(1)) as u8;
            out[idx + 2] = 48;
            out[idx + 3] = 255;
        }
    }
}
