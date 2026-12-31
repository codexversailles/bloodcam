use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::core::BOOL;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFOEXW, ReleaseDC, SRCCOPY, SelectObject, BitBlt,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible,
};

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub index: u32,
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
                index: idx,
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
            index: 0,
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
                    vec.push(WindowSourceInfo {
                        hwnd: hwnd.0 as usize as u64,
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
