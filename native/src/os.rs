use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use schannel::tls_stream::TlsStream;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, FILETIME, GetLastError, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Threading::{CreateMutexW, GetSystemTimes};
use windows::core::PCWSTR;

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());
static NEXT_TLS_HANDLE: AtomicU64 = AtomicU64::new(1);
static TLS_STREAMS: Mutex<Option<HashMap<u64, TlsStream<TcpStream>>>> = Mutex::new(None);
static INSTANCE_MUTEX: Mutex<Option<usize>> = Mutex::new(None);
static PREV_CPU: Mutex<Option<(u64, u64)>> = Mutex::new(None);

pub fn set_last_error(msg: impl Into<String>) {
    *LAST_ERROR.lock() = msg.into();
}

pub fn copy_last_error(out: &mut [u8]) -> usize {
    let err = LAST_ERROR.lock();
    let bytes = err.as_bytes();
    let n = bytes.len().min(out.len());
    out[..n].copy_from_slice(&bytes[..n]);
    n
}

pub fn single_instance(name: &str) -> bool {
    let mut guard = INSTANCE_MUTEX.lock();
    if guard.is_some() {
        return true;
    }
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let handle = match CreateMutexW(None, false, PCWSTR(wide.as_ptr())) {
            Ok(h) => h,
            Err(e) => {
                set_last_error(format!("CreateMutexW failed: {e}"));
                return false;
            }
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return false;
        }
        *guard = Some(handle.0 as usize);
        true
    }
}

pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &mut in_blob,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("CryptProtectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        Ok(vec)
    }
}

pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("CryptUnprotectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut _)));
        Ok(vec)
    }
}

pub fn tls_connect(host: &str, port: u16) -> Result<u64, String> {
    let tcp = TcpStream::connect((host, port)).map_err(|e| format!("tcp connect failed: {e}"))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(15)));
    let cred = schannel::schannel_cred::SchannelCred::builder()
        .acquire(schannel::schannel_cred::Direction::Outbound)
        .map_err(|e| format!("schannel cred failed: {e}"))?;
    let stream = schannel::tls_stream::Builder::new()
        .domain(host)
        .connect(cred, tcp)
        .map_err(|e| format!("schannel handshake failed: {e}"))?;
    let id = NEXT_TLS_HANDLE.fetch_add(1, Ordering::Relaxed);
    let mut guard = TLS_STREAMS.lock();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(id, stream);
    Ok(id)
}

pub fn tls_write(handle: u64, data: &[u8]) -> Result<usize, String> {
    let mut guard = TLS_STREAMS.lock();
    let stream = guard
        .as_mut()
        .and_then(|m| m.get_mut(&handle))
        .ok_or_else(|| "invalid tls handle".to_string())?;
    stream.write(data).map_err(|e| format!("tls write failed: {e}"))
}

pub fn tls_read(handle: u64, out: &mut [u8]) -> Result<usize, String> {
    let mut guard = TLS_STREAMS.lock();
    let stream = guard
        .as_mut()
        .and_then(|m| m.get_mut(&handle))
        .ok_or_else(|| "invalid tls handle".to_string())?;
    stream.read(out).map_err(|e| format!("tls read failed: {e}"))
}

pub fn tls_close(handle: u64) -> bool {
    let mut guard = TLS_STREAMS.lock();
    guard.as_mut().and_then(|m| m.remove(&handle)).is_some()
}

pub fn release_instance_mutex() {
    let mut guard = INSTANCE_MUTEX.lock();
    if let Some(raw) = guard.take() {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(HANDLE(raw as *mut _));
        }
    }
}

pub fn open_folder(path: &str) -> bool {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .is_ok()
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

pub fn query_telemetry() -> (u64, u32) {
    let mut free_avail: u64 = 0;
    unsafe {
        let _ = GetDiskFreeSpaceExW(PCWSTR::null(), Some(&mut free_avail), None, None);
    }
    let disk_free_mb = free_avail / (1024 * 1024);

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let mut cpu_tenths: u32 = 0;
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            let idle_u = ft_to_u64(idle);
            let total_u = ft_to_u64(kernel).saturating_add(ft_to_u64(user));
            let mut prev = PREV_CPU.lock();
            if let Some((p_idle, p_total)) = *prev {
                let d_idle = idle_u.saturating_sub(p_idle);
                let d_total = total_u.saturating_sub(p_total);
                if d_total > 0 {
                    let busy = d_total.saturating_sub(d_idle);
                    cpu_tenths = ((busy * 1000) / d_total).min(1000) as u32;
                }
            }
            *prev = Some((idle_u, total_u));
        }
    }
    (disk_free_mb, cpu_tenths)
}
