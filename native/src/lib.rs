pub const BS_ABI_VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BsVersion {
    pub abi: u32,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BsCapabilities {
    pub has_d3d11: bool,
    pub has_wgc: bool,
    pub has_dxgi_dup: bool,
    pub has_nvenc: bool,
    pub has_qsv: bool,
    pub has_amf: bool,
    pub has_wasapi_process_loopback: bool,
    pub reserved: bool,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BsStatus {
    Ok = 0,
    NullPointer = -1,
    InvalidArgument = -2,
    DeviceLost = -3,
    Unsupported = -4,
    InternalError = -5,
}

#[unsafe(no_mangle)]
pub extern "C" fn bs_abi_version() -> u32 {
    BS_ABI_VERSION
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bs_query_version(out: *mut BsVersion) -> i32 {
    if out.is_null() {
        return BsStatus::NullPointer as i32;
    }
    unsafe {
        *out = BsVersion {
            abi: BS_ABI_VERSION,
            major: 0,
            minor: 1,
            patch: 0,
        };
    }
    BsStatus::Ok as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bs_probe_capabilities(out: *mut BsCapabilities) -> i32 {
    if out.is_null() {
        return BsStatus::NullPointer as i32;
    }
    unsafe {
        *out = BsCapabilities {
            has_d3d11: cfg!(windows),
            has_wgc: cfg!(windows),
            has_dxgi_dup: cfg!(windows),
            has_nvenc: false,
            has_qsv: false,
            has_amf: false,
            has_wasapi_process_loopback: cfg!(windows),
            reserved: false,
        };
    }
    BsStatus::Ok as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, size_of};

    #[test]
    fn c_abi_layouts_and_handshake_are_stable() {
        assert_eq!(size_of::<BsVersion>(), 16);
        assert_eq!(align_of::<BsVersion>(), 4);
        assert_eq!(size_of::<BsCapabilities>(), 8);
        assert_eq!(align_of::<BsCapabilities>(), 1);
        assert_eq!(bs_abi_version(), 1);

        let mut ver = BsVersion::default();
        let rc = unsafe { bs_query_version(&mut ver) };
        assert_eq!(rc, BsStatus::Ok as i32);
        assert_eq!(ver.abi, 1);
        assert_eq!(ver.minor, 1);

        assert_eq!(
            unsafe { bs_query_version(std::ptr::null_mut()) },
            BsStatus::NullPointer as i32
        );
    }
}
