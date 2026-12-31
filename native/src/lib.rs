mod audio;
mod capture;
mod compositor;
mod mf;
mod os;
mod rtmp;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

pub const BC_ABI_VERSION: u32 = 1;
pub const BC_ERR_NULL: i32 = -1;
pub const BC_ERR_BAD_HANDLE: i32 = -2;
pub const BC_ERR_FAILED: i32 = -3;
pub const BC_ERR_EMPTY: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BcVersion {
    pub abi: u32,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BcCapabilities {
    pub has_d3d11: bool,
    pub has_wgc: bool,
    pub has_dxgi_dup: bool,
    pub has_nvenc: bool,
    pub has_qsv: bool,
    pub has_amf: bool,
    pub has_wasapi_process_loopback: bool,
    pub reserved: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcSessionConfig {
    pub display_index: u32,
    pub fps: u32,
    pub out_width: u32,
    pub out_height: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub crop_w: u32,
    pub crop_h: u32,
    pub codec: u32,
    pub bitrate_bps: u32,
    pub audio_tracks: u32,
    pub preview_fps: u32,
    pub webcam_overlay: bool,
    pub preview_only: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcPacketHeader {
    pub track_id: u32,
    pub dts: u64,
    pub duration: u32,
    pub payload_len: u32,
    pub keyframe: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcFrameInfo {
    pub width: u32,
    pub height: u32,
    pub byte_len: u32,
    pub seq: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcAudioMeters {
    pub sys_peak_l_db: f32,
    pub sys_peak_r_db: f32,
    pub sys_rms_l_db: f32,
    pub sys_rms_r_db: f32,
    pub mic_peak_l_db: f32,
    pub mic_peak_r_db: f32,
    pub mic_rms_l_db: f32,
    pub mic_rms_r_db: f32,
    pub sys_comp_reduction_db: f32,
    pub mic_comp_reduction_db: f32,
    pub sys_gate_open: bool,
    pub mic_gate_open: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcAudioChannelConfig {
    pub gain_db: f32,
    pub gate_open_db: f32,
    pub gate_close_db: f32,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub comp_makeup_db: f32,
    pub monitor_mode: u32,
    pub process_pid: u32,
    pub muted: bool,
    pub rnnoise: bool,
    pub gate_enabled: bool,
    pub comp_enabled: bool,
    pub ducking_enabled: bool,
    pub include_process_tree: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcTelemetry {
    pub disk_free_mb: u64,
    pub cpu_tenths_pct: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BcRtmpStatus {
    pub state: u32,
    pub kbps: u32,
    pub dropped_frames: u64,
    pub bytes_sent: u64,
}

struct QueuedPacket {
    header: BcPacketHeader,
    data: Vec<u8>,
}

struct SessionShared {
    stop: AtomicBool,
    packets: Mutex<VecDeque<QueuedPacket>>,
    video_config: Mutex<Vec<u8>>,
    preview_rgba: Mutex<(u32, u32, u64, Vec<u8>)>,
    snapshot_rgba: Mutex<(u32, u32, u64, Vec<u8>)>,
    audio: audio::AudioEngine,
}

struct SessionHandle {
    shared: Arc<SessionShared>,
    worker: Option<JoinHandle<()>>,
}

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
static SESSIONS: Mutex<Option<HashMap<u64, SessionHandle>>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "C" fn bc_abi_version() -> u32 {
    BC_ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_query_version(out: *mut BcVersion) -> i32 {
    if out.is_null() {
        return BC_ERR_NULL;
    }
    unsafe {
        *out = BcVersion {
            abi: BC_ABI_VERSION,
            major: 0,
            minor: 1,
            patch: 0,
        };
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_probe_capabilities(out: *mut BcCapabilities) -> i32 {
    if out.is_null() {
        return BC_ERR_NULL;
    }
    let d3d11 = compositor::probe_d3d11_hardware();
    let hw_h264 = mf::probe_hw_video_encoder(0);
    unsafe {
        *out = BcCapabilities {
            has_d3d11: d3d11,
            has_wgc: true,
            has_dxgi_dup: d3d11,
            has_nvenc: hw_h264,
            has_qsv: hw_h264,
            has_amf: hw_h264,
            has_wasapi_process_loopback: audio::probe_wasapi_available(),
            reserved: false,
        };
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_last_error_utf8(out_ptr: *mut u8, out_cap: u32) -> u32 {
    if out_ptr.is_null() || out_cap == 0 {
        return 0;
    }
    let slice = unsafe { std::slice::from_raw_parts_mut(out_ptr, out_cap as usize) };
    os::copy_last_error(slice) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_source_display_count() -> u32 {
    capture::list_displays().len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_source_window_count() -> u32 {
    capture::list_windows().len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_source_display_label(index: u32, out_ptr: *mut u8, out_cap: u32) -> u32 {
    if out_ptr.is_null() || out_cap == 0 {
        return 0;
    }
    let displays = capture::list_displays();
    let Some(d) = displays.get(index as usize) else {
        return 0;
    };
    let text = format!(
        "{} ({}x{}{})",
        d.label,
        d.width,
        d.height,
        if d.primary { ", Primary" } else { "" }
    );
    let bytes = text.as_bytes();
    let n = bytes.len().min(out_cap as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, n);
    }
    n as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_source_window_title(index: u32, out_ptr: *mut u8, out_cap: u32) -> u32 {
    if out_ptr.is_null() || out_cap == 0 {
        return 0;
    }
    let windows = capture::list_windows();
    let Some(w) = windows.get(index as usize) else {
        return 0;
    };
    let text = format!("{} ({}x{}, 0x{:X})", w.title, w.width, w.height, w.hwnd);
    let bytes = text.as_bytes();
    let n = bytes.len().min(out_cap as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, n);
    }
    n as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_source_window_pid(index: u32) -> u32 {
    capture::list_windows()
        .get(index as usize)
        .map(|w| w.pid)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_audio_device_count(capture: bool) -> u32 {
    audio::list_audio_devices(capture).len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_audio_device_name(capture: bool, index: u32, out_ptr: *mut u8, out_cap: u32) -> u32 {
    if out_ptr.is_null() || out_cap == 0 {
        return 0;
    }
    let devices = audio::list_audio_devices(capture);
    let Some(dev) = devices.get(index as usize) else {
        return 0;
    };
    let bytes = dev.name.as_bytes();
    let n = bytes.len().min(out_cap as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, n);
    }
    n as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_set_audio_channel(
    handle: u64,
    channel: u32,
    cfg: *const BcAudioChannelConfig,
) -> i32 {
    if cfg.is_null() {
        return BC_ERR_NULL;
    }
    let shared = {
        let guard = SESSIONS.lock();
        guard.as_ref().and_then(|m| m.get(&handle)).map(|h| h.shared.clone())
    };
    let Some(shared) = shared else {
        return BC_ERR_BAD_HANDLE;
    };
    let c = unsafe { *cfg };
    shared.audio.set_channel_config(
        channel,
        audio::DspConfig {
            rnnoise: c.rnnoise,
            gate_enabled: c.gate_enabled,
            gate_open_db: c.gate_open_db,
            gate_close_db: c.gate_close_db,
            comp_enabled: c.comp_enabled,
            comp_threshold_db: c.comp_threshold_db,
            comp_ratio: c.comp_ratio.max(1.0),
            comp_makeup_db: c.comp_makeup_db,
            gain_db: c.gain_db,
            muted: c.muted,
            ducking_enabled: c.ducking_enabled,
            monitor_mode: c.monitor_mode,
            process_pid: c.process_pid,
            include_process_tree: c.include_process_tree,
        },
    );
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_audio_meters(handle: u64, out: *mut BcAudioMeters) -> i32 {
    if out.is_null() {
        return BC_ERR_NULL;
    }
    let shared = {
        let guard = SESSIONS.lock();
        guard.as_ref().and_then(|m| m.get(&handle)).map(|h| h.shared.clone())
    };
    let Some(shared) = shared else {
        return BC_ERR_BAD_HANDLE;
    };
    let m = shared.audio.meters();
    unsafe {
        *out = BcAudioMeters {
            sys_peak_l_db: m.sys.peak_l_db,
            sys_peak_r_db: m.sys.peak_r_db,
            sys_rms_l_db: m.sys.rms_l_db,
            sys_rms_r_db: m.sys.rms_r_db,
            mic_peak_l_db: m.mic.peak_l_db,
            mic_peak_r_db: m.mic.peak_r_db,
            mic_rms_l_db: m.mic.rms_l_db,
            mic_rms_r_db: m.mic.rms_r_db,
            sys_comp_reduction_db: m.sys.comp_reduction_db,
            mic_comp_reduction_db: m.mic.comp_reduction_db,
            sys_gate_open: m.sys.gate_open,
            mic_gate_open: m.mic.gate_open,
        };
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_start(cfg: *const BcSessionConfig, out_handle: *mut u64) -> i32 {
    if cfg.is_null() || out_handle.is_null() {
        return BC_ERR_NULL;
    }
    let cfg = unsafe { *cfg };
    let displays = capture::list_displays();
    let disp = displays
        .get(cfg.display_index as usize)
        .or_else(|| displays.first())
        .cloned()
        .unwrap_or(capture::DisplayInfo {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            primary: true,
            label: "Display 1".to_string(),
        });

    let cap_x = disp.x + cfg.crop_x as i32;
    let cap_y = disp.y + cfg.crop_y as i32;
    let cap_w = if cfg.crop_w >= 2 { cfg.crop_w } else { disp.width };
    let cap_h = if cfg.crop_h >= 2 { cfg.crop_h } else { disp.height };
    let out_w = (if cfg.out_width >= 2 { cfg.out_width } else { cap_w } & !1).max(2);
    let out_h = (if cfg.out_height >= 2 { cfg.out_height } else { cap_h } & !1).max(2);
    let fps = cfg.fps.clamp(1, 60);
    let tracks = cfg.audio_tracks.clamp(1, 4);

    let shared = Arc::new(SessionShared {
        stop: AtomicBool::new(false),
        packets: Mutex::new(VecDeque::with_capacity(512)),
        video_config: Mutex::new(Vec::new()),
        preview_rgba: Mutex::new((0, 0, 0, Vec::new())),
        snapshot_rgba: Mutex::new((0, 0, 0, Vec::new())),
        audio: audio::AudioEngine::start(!cfg.preview_only),
    });

    let shared_bg = shared.clone();
    let worker = thread::spawn(move || {
        let mut cap_rgba = Vec::new();
        let mut scaled_rgba = Vec::new();
        let frame_dur = Duration::from_secs_f64(1.0 / (fps as f64));
        let mut preview_seq: u64 = 0;

        if cfg.preview_only {
            let mut dupl = capture::DxgiDuplicator::open(cfg.display_index);
            let mut dupl_fail_streak: u32 = 0;
            while !shared_bg.stop.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                let mut updated = false;
                if let Some(ref mut d) = dupl {
                    match d.capture_scaled_bgra(40, out_w, out_h, &mut scaled_rgba) {
                        Ok(true) => {
                            updated = true;
                            dupl_fail_streak = 0;
                        }
                        Ok(false) => {
                            updated = false;
                        }
                        Err(()) => {
                            dupl_fail_streak += 1;
                            if dupl_fail_streak >= 3 {
                                dupl = None;
                            }
                        }
                    }
                } else {
                    capture::capture_rect_bgra(cap_x, cap_y, cap_w, cap_h, &mut cap_rgba);
                    compositor::scale_pitched_bgra_box(
                        &cap_rgba,
                        cap_w,
                        cap_h,
                        (cap_w as usize) * 4,
                        out_w,
                        out_h,
                        &mut scaled_rgba,
                    );
                    updated = true;
                }

                if updated {
                    let mut prev = shared_bg.preview_rgba.lock();
                    preview_seq += 1;
                    prev.0 = out_w;
                    prev.1 = out_h;
                    prev.2 = preview_seq;
                    prev.3.clear();
                    prev.3.extend_from_slice(&scaled_rgba);
                }
                let elapsed = t0.elapsed();
                if elapsed < frame_dur {
                    thread::sleep(frame_dur - elapsed);
                }
            }
            return;
        }

        let mut venc = match mf::VideoEncoder::open(out_w, out_h, fps, cfg.bitrate_bps.max(2_000_000), cfg.codec) {
            Ok(v) => v,
            Err(e) => {
                os::set_last_error(e);
                return;
            }
        };
        let mut aencs: Vec<mf::AacEncoder> = Vec::new();
        for _ in 0..tracks {
            if let Ok(ae) = mf::AacEncoder::open(192_000) {
                aencs.push(ae);
            }
        }

        let mut nv12 = Vec::new();
        let mut preview_buf = Vec::new();
        let mut snap_rgba = Vec::new();
        let mut pcm_f32 = vec![0.0f32; 1024 * 2];
        let mut pcm_i16 = Vec::new();
        let webcam_bgra: Vec<u8> = [255u8, 0, 255, 255].repeat(320 * 240);

        let mut dupl = capture::DxgiDuplicator::open(cfg.display_index);
        let mut gpu_comp: Option<compositor::D3D11GpuCompositor> = None;
        let mut gpu_overlays: Vec<compositor::GpuOverlayLayer> = Vec::new();
        let mut last_gpu_tex: Option<(windows::Win32::Graphics::Direct3D11::ID3D11Texture2D, u32, u32)> = None;
        let mut dupl_fail_streak: u32 = 0;
        let mut has_nv12 = false;

        let preview_step = if cfg.preview_fps > 0 {
            (fps / cfg.preview_fps.clamp(1, fps)).max(1)
        } else {
            0
        };
        let prev_w: u32 = 768;
        let prev_h: u32 = 432;
        let mut frame_no: u64 = 0;
        let mut snap_seq: u64 = 0;
        let mut audio_accum: f64 = 0.0;

        while !shared_bg.stop.load(Ordering::Relaxed) {
            let t0 = Instant::now();
            let mut gpu_updated = false;
            let mut used_gpu = false;

            let mut drop_dupl = false;
            if let Some(ref mut d) = dupl {
                match d.acquire_gpu_copy(4) {
                    Ok(Some((tex, tw, th))) => {
                        dupl_fail_streak = 0;
                        last_gpu_tex = Some((tex, tw, th));
                        gpu_updated = true;
                    }
                    Ok(None) => {
                        dupl_fail_streak = 0;
                    }
                    Err(()) => {
                        dupl_fail_streak += 1;
                        if dupl_fail_streak >= 3 {
                            drop_dupl = true;
                            gpu_comp = None;
                            gpu_overlays.clear();
                            last_gpu_tex = None;
                        }
                    }
                }
                if !drop_dupl {
                    if let Some((ref tex, tw, th)) = last_gpu_tex {
                    let need_init = match gpu_comp {
                        Some(ref gc) => gc.src_w != tw || gc.src_h != th,
                        None => true,
                    };
                    if need_init {
                        gpu_comp = compositor::D3D11GpuCompositor::new(
                            d.device(),
                            d.context(),
                            tw,
                            th,
                            out_w,
                            out_h,
                            prev_w,
                            prev_h,
                        );
                        gpu_overlays.clear();
                        if cfg.webcam_overlay {
                            if let Some(ref gc) = gpu_comp {
                                let ox = (out_w as i32 - 336).max(0);
                                let oy = (out_h as i32 - 256).max(0);
                                let rect = windows::Win32::Foundation::RECT {
                                    left: ox,
                                    top: oy,
                                    right: ox + 320,
                                    bottom: oy + 240,
                                };
                                if let Some(ov) = gc.create_bgra_layer(&webcam_bgra, 320, 240, rect, 1.0) {
                                    gpu_overlays.push(ov);
                                }
                            }
                        }
                    }
                    if let Some(ref gc) = gpu_comp {
                        let cx0 = cfg.crop_x.min(tw.saturating_sub(2)) as i32;
                        let cy0 = cfg.crop_y.min(th.saturating_sub(2)) as i32;
                        let cw = if cfg.crop_w >= 2 { cfg.crop_w.min(tw - cx0 as u32) } else { tw - cx0 as u32 };
                        let ch = if cfg.crop_h >= 2 { cfg.crop_h.min(th - cy0 as u32) } else { th - cy0 as u32 };
                        let crop = windows::Win32::Foundation::RECT {
                            left: cx0,
                            top: cy0,
                            right: cx0 + cw as i32,
                            bottom: cy0 + ch as i32,
                        };
                        if gpu_updated || !has_nv12 {
                            if gc.compose_to_nv12(tex, crop, &gpu_overlays, &mut nv12) {
                                has_nv12 = true;
                                used_gpu = true;
                                if preview_step > 0 && frame_no % (preview_step as u64) == 0 {
                                    if gc.compose_to_preview_bgra(tex, crop, &mut preview_buf) {
                                        {
                                            let mut prev = shared_bg.preview_rgba.lock();
                                            preview_seq += 1;
                                            prev.0 = prev_w;
                                            prev.1 = prev_h;
                                            prev.2 = preview_seq;
                                            prev.3.clear();
                                            prev.3.extend_from_slice(&preview_buf);
                                        }
                                        compositor::bgra_to_rgba(&preview_buf, &mut snap_rgba);
                                        let mut snap = shared_bg.snapshot_rgba.lock();
                                        snap_seq += 1;
                                        snap.0 = prev_w;
                                        snap.1 = prev_h;
                                        snap.2 = snap_seq;
                                        snap.3.clear();
                                        snap.3.extend_from_slice(&snap_rgba);
                                    }
                                }
                            }
                        } else {
                            used_gpu = true;
                        }
                    }
                }
                }
            }
            if drop_dupl {
                dupl = None;
            }

            if !used_gpu {
                capture::capture_rect_rgba(cap_x, cap_y, cap_w, cap_h, &mut cap_rgba);
                compositor::scale_rgba_bilinear(&cap_rgba, cap_w, cap_h, out_w, out_h, &mut scaled_rgba);
                if cfg.webcam_overlay {
                    let ox = (out_w as i32 - 336).max(0);
                    let oy = (out_h as i32 - 256).max(0);
                    compositor::composite_overlay_rgba(&mut scaled_rgba, out_w, out_h, &webcam_bgra, 320, 240, ox, oy);
                }
                {
                    let mut snap = shared_bg.snapshot_rgba.lock();
                    snap_seq += 1;
                    snap.0 = out_w;
                    snap.1 = out_h;
                    snap.2 = snap_seq;
                    snap.3.clear();
                    snap.3.extend_from_slice(&scaled_rgba);
                }
                if preview_step > 0 && frame_no % (preview_step as u64) == 0 {
                    compositor::scale_rgba_bilinear(&scaled_rgba, out_w, out_h, prev_w, prev_h, &mut preview_buf);
                    for px in preview_buf.chunks_exact_mut(4) {
                        px.swap(0, 2);
                    }
                    let mut prev = shared_bg.preview_rgba.lock();
                    preview_seq += 1;
                    prev.0 = prev_w;
                    prev.1 = prev_h;
                    prev.2 = preview_seq;
                    prev.3.clear();
                    prev.3.extend_from_slice(&preview_buf);
                }
                compositor::rgba_to_nv12(&scaled_rgba, out_w, out_h, &mut nv12);
                has_nv12 = true;
            }

            if has_nv12 {
                if let Ok(vpkts) = venc.encode_nv12(&nv12) {
                    let vcfg = venc.build_codec_config();
                    if !vcfg.is_empty() {
                        let mut vc = shared_bg.video_config.lock();
                        if vc.is_empty() {
                            *vc = vcfg;
                        }
                    }
                    let mut q = shared_bg.packets.lock();
                    for p in vpkts {
                        q.push_back(QueuedPacket {
                            header: BcPacketHeader {
                                track_id: 1,
                                dts: p.dts_90k,
                                duration: p.duration_90k,
                                payload_len: p.avcc_data.len() as u32,
                                keyframe: p.keyframe,
                            },
                            data: p.avcc_data,
                        });
                    }
                }
            }

            audio_accum += (audio::SAMPLE_RATE as f64) / (fps as f64);
            while audio_accum >= 1024.0 {
                audio_accum -= 1024.0;
                for (ti, ae) in aencs.iter_mut().enumerate() {
                    shared_bg.audio.pop_track_1024(ti, &mut pcm_f32);
                    audio::f32_to_i16_stereo(&pcm_f32, &mut pcm_i16);
                    if let Ok(apkts) = ae.encode_pcm_i16(&pcm_i16) {
                        let mut q = shared_bg.packets.lock();
                        for p in apkts {
                            q.push_back(QueuedPacket {
                                header: BcPacketHeader {
                                    track_id: 2 + ti as u32,
                                    dts: p.dts_48k,
                                    duration: p.duration_48k,
                                    payload_len: p.data.len() as u32,
                                    keyframe: true,
                                },
                                data: p.data,
                            });
                        }
                    }
                }
            }

            frame_no += 1;
            let elapsed = t0.elapsed();
            if elapsed < frame_dur {
                thread::sleep(frame_dur - elapsed);
            }
        }

        if let Ok(vpkts) = venc.flush() {
            let vcfg = venc.build_codec_config();
            if !vcfg.is_empty() {
                *shared_bg.video_config.lock() = vcfg;
            }
            let mut q = shared_bg.packets.lock();
            for p in vpkts {
                q.push_back(QueuedPacket {
                    header: BcPacketHeader {
                        track_id: 1,
                        dts: p.dts_90k,
                        duration: p.duration_90k,
                        payload_len: p.avcc_data.len() as u32,
                        keyframe: p.keyframe,
                    },
                    data: p.avcc_data,
                });
            }
        }
        for (ti, ae) in aencs.iter_mut().enumerate() {
            if let Ok(apkts) = ae.flush() {
                let mut q = shared_bg.packets.lock();
                for p in apkts {
                    q.push_back(QueuedPacket {
                        header: BcPacketHeader {
                            track_id: 2 + ti as u32,
                            dts: p.dts_48k,
                            duration: p.duration_48k,
                            payload_len: p.data.len() as u32,
                            keyframe: true,
                        },
                        data: p.data,
                    });
                }
            }
        }
    });

    let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    let mut guard = SESSIONS.lock();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(
        id,
        SessionHandle {
            shared,
            worker: Some(worker),
        },
    );
    unsafe {
        *out_handle = id;
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_stop(handle: u64) -> i32 {
    let mut guard = SESSIONS.lock();
    let Some(sess) = guard.as_mut().and_then(|m| m.get_mut(&handle)) else {
        return BC_ERR_BAD_HANDLE;
    };
    sess.shared.stop.store(true, Ordering::Relaxed);
    sess.shared.audio.stop();
    let worker = sess.worker.take();
    drop(guard);
    if let Some(jh) = worker {
        let _ = jh.join();
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_destroy(handle: u64) -> i32 {
    let _ = bc_session_stop(handle);
    let mut guard = SESSIONS.lock();
    if guard.as_mut().and_then(|m| m.remove(&handle)).is_some() {
        0
    } else {
        BC_ERR_BAD_HANDLE
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_copy_video_config(handle: u64, out_ptr: *mut u8, out_cap: u32) -> i32 {
    if out_ptr.is_null() {
        return BC_ERR_NULL;
    }
    let guard = SESSIONS.lock();
    let Some(sess) = guard.as_ref().and_then(|m| m.get(&handle)) else {
        return BC_ERR_BAD_HANDLE;
    };
    let vc = sess.shared.video_config.lock();
    let n = vc.len().min(out_cap as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(vc.as_ptr(), out_ptr, n);
    }
    n as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_pop_packet(
    handle: u64,
    out_hdr: *mut BcPacketHeader,
    out_ptr: *mut u8,
    out_cap: u32,
) -> i32 {
    if out_hdr.is_null() || out_ptr.is_null() {
        return BC_ERR_NULL;
    }
    let guard = SESSIONS.lock();
    let Some(sess) = guard.as_ref().and_then(|m| m.get(&handle)) else {
        return BC_ERR_BAD_HANDLE;
    };
    let mut q = sess.shared.packets.lock();
    let Some(pkt) = q.pop_front() else {
        return BC_ERR_EMPTY;
    };
    let n = pkt.data.len().min(out_cap as usize);
    unsafe {
        *out_hdr = BcPacketHeader {
            payload_len: n as u32,
            ..pkt.header
        };
        std::ptr::copy_nonoverlapping(pkt.data.as_ptr(), out_ptr, n);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_copy_snapshot(
    handle: u64,
    out_info: *mut BcFrameInfo,
    out_ptr: *mut u8,
    out_cap: u32,
) -> i32 {
    if out_info.is_null() || out_ptr.is_null() {
        return BC_ERR_NULL;
    }
    let guard = SESSIONS.lock();
    let Some(sess) = guard.as_ref().and_then(|m| m.get(&handle)) else {
        return BC_ERR_BAD_HANDLE;
    };
    let snap = sess.shared.snapshot_rgba.lock();
    if snap.2 == 0 || snap.3.is_empty() {
        return BC_ERR_EMPTY;
    }
    let n = snap.3.len().min(out_cap as usize);
    unsafe {
        *out_info = BcFrameInfo {
            width: snap.0,
            height: snap.1,
            byte_len: n as u32,
            seq: snap.2,
        };
        std::ptr::copy_nonoverlapping(snap.3.as_ptr(), out_ptr, n);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_session_copy_preview(
    handle: u64,
    out_info: *mut BcFrameInfo,
    out_ptr: *mut u8,
    out_cap: u32,
) -> i32 {
    if out_info.is_null() || out_ptr.is_null() {
        return BC_ERR_NULL;
    }
    let guard = SESSIONS.lock();
    let Some(sess) = guard.as_ref().and_then(|m| m.get(&handle)) else {
        return BC_ERR_BAD_HANDLE;
    };
    let prev = sess.shared.preview_rgba.lock();
    if prev.2 == 0 || prev.3.is_empty() {
        return BC_ERR_EMPTY;
    }
    let n = prev.3.len().min(out_cap as usize);
    unsafe {
        *out_info = BcFrameInfo {
            width: prev.0,
            height: prev.1,
            byte_len: n as u32,
            seq: prev.2,
        };
        std::ptr::copy_nonoverlapping(prev.3.as_ptr(), out_ptr, n);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_dpapi_protect(
    in_ptr: *const u8,
    in_len: u32,
    out_ptr: *mut u8,
    out_cap: u32,
) -> i32 {
    if in_ptr.is_null() || out_ptr.is_null() {
        return BC_ERR_NULL;
    }
    let plain = unsafe { std::slice::from_raw_parts(in_ptr, in_len as usize) };
    match os::dpapi_protect(plain) {
        Ok(cipher) => {
            if cipher.len() > out_cap as usize {
                return BC_ERR_FAILED;
            }
            unsafe {
                std::ptr::copy_nonoverlapping(cipher.as_ptr(), out_ptr, cipher.len());
            }
            cipher.len() as i32
        }
        Err(e) => {
            os::set_last_error(e);
            BC_ERR_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_dpapi_unprotect(
    in_ptr: *const u8,
    in_len: u32,
    out_ptr: *mut u8,
    out_cap: u32,
) -> i32 {
    if in_ptr.is_null() || out_ptr.is_null() {
        return BC_ERR_NULL;
    }
    let cipher = unsafe { std::slice::from_raw_parts(in_ptr, in_len as usize) };
    match os::dpapi_unprotect(cipher) {
        Ok(plain) => {
            if plain.len() > out_cap as usize {
                return BC_ERR_FAILED;
            }
            unsafe {
                std::ptr::copy_nonoverlapping(plain.as_ptr(), out_ptr, plain.len());
            }
            plain.len() as i32
        }
        Err(e) => {
            os::set_last_error(e);
            BC_ERR_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_shell_single_instance(name_ptr: *const u8, name_len: u32) -> bool {
    if name_ptr.is_null() || name_len == 0 {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let Ok(name) = std::str::from_utf8(bytes) else {
        return false;
    };
    os::single_instance(name)
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_shell_release_instance() {
    os::release_instance_mutex();
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_shell_open_folder(path_ptr: *const u8, path_len: u32) -> bool {
    if path_ptr.is_null() || path_len == 0 {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) };
    let Ok(path) = std::str::from_utf8(bytes) else {
        return false;
    };
    os::open_folder(path)
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_query_telemetry(out: *mut BcTelemetry) -> i32 {
    if out.is_null() {
        return BC_ERR_NULL;
    }
    let (disk_free_mb, cpu_tenths_pct) = os::query_telemetry();
    unsafe {
        *out = BcTelemetry {
            disk_free_mb,
            cpu_tenths_pct,
        };
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_tls_connect(host_ptr: *const u8, host_len: u32, port: u16, out_handle: *mut u64) -> i32 {
    if host_ptr.is_null() || out_handle.is_null() || host_len == 0 {
        return BC_ERR_NULL;
    }
    let bytes = unsafe { std::slice::from_raw_parts(host_ptr, host_len as usize) };
    let Ok(host) = std::str::from_utf8(bytes) else {
        return BC_ERR_FAILED;
    };
    match os::tls_connect(host, port) {
        Ok(h) => {
            unsafe {
                *out_handle = h;
            }
            0
        }
        Err(e) => {
            os::set_last_error(e);
            BC_ERR_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_tls_write(handle: u64, ptr: *const u8, len: u32) -> i32 {
    if ptr.is_null() {
        return BC_ERR_NULL;
    }
    let data = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    match os::tls_write(handle, data) {
        Ok(n) => n as i32,
        Err(e) => {
            os::set_last_error(e);
            BC_ERR_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_tls_read(handle: u64, ptr: *mut u8, cap: u32) -> i32 {
    if ptr.is_null() {
        return BC_ERR_NULL;
    }
    let out = unsafe { std::slice::from_raw_parts_mut(ptr, cap as usize) };
    match os::tls_read(handle, out) {
        Ok(n) => n as i32,
        Err(e) => {
            os::set_last_error(e);
            BC_ERR_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_tls_close(handle: u64) -> i32 {
    if os::tls_close(handle) { 0 } else { BC_ERR_BAD_HANDLE }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_rtmp_start(
    url_ptr: *const u8,
    url_len: u32,
    key_ptr: *const u8,
    key_len: u32,
    codec: u32,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    out_handle: *mut u64,
) -> i32 {
    if url_ptr.is_null() || out_handle.is_null() || url_len == 0 {
        return BC_ERR_NULL;
    }
    let url_bytes = unsafe { std::slice::from_raw_parts(url_ptr, url_len as usize) };
    let Ok(url) = std::str::from_utf8(url_bytes) else {
        return BC_ERR_FAILED;
    };
    let key = if key_ptr.is_null() || key_len == 0 {
        ""
    } else {
        let kb = unsafe { std::slice::from_raw_parts(key_ptr, key_len as usize) };
        std::str::from_utf8(kb).unwrap_or("")
    };
    match rtmp::start_publisher(url, key, codec, width, height, fps, bitrate_kbps) {
        Ok(h) => {
            unsafe {
                *out_handle = h;
            }
            0
        }
        Err(e) => {
            os::set_last_error(e);
            BC_ERR_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_rtmp_set_video_config(handle: u64, ptr: *const u8, len: u32) -> i32 {
    if ptr.is_null() || len == 0 {
        return BC_ERR_NULL;
    }
    let cfg = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    if rtmp::set_video_config(handle, cfg) { 0 } else { BC_ERR_BAD_HANDLE }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_rtmp_push_packet(
    handle: u64,
    track_id: u32,
    dts_ms: u32,
    keyframe: bool,
    ptr: *const u8,
    len: u32,
) -> i32 {
    if ptr.is_null() || len == 0 {
        return BC_ERR_NULL;
    }
    let data = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    if rtmp::push_packet(handle, track_id, dts_ms, keyframe, data) { 0 } else { BC_ERR_BAD_HANDLE }
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_rtmp_status(handle: u64, out: *mut BcRtmpStatus) -> i32 {
    if out.is_null() {
        return BC_ERR_NULL;
    }
    let Some(st) = rtmp::query_status(handle) else {
        return BC_ERR_BAD_HANDLE;
    };
    unsafe {
        *out = BcRtmpStatus {
            state: st.state,
            kbps: st.kbps,
            dropped_frames: st.dropped_frames,
            bytes_sent: st.bytes_sent,
        };
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn bc_rtmp_stop(handle: u64) -> i32 {
    if rtmp::stop_publisher(handle) { 0 } else { BC_ERR_BAD_HANDLE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_abi_layouts_and_handshake_are_stable() {
        assert_eq!(bc_abi_version(), 1);
        assert_eq!(std::mem::size_of::<BcVersion>(), 16);
        assert_eq!(std::mem::size_of::<BcCapabilities>(), 8);
        let mut ver = BcVersion { abi: 0, major: 0, minor: 0, patch: 0 };
        assert_eq!(bc_query_version(&mut ver), 0);
        assert_eq!(ver.abi, 1);
    }

    #[test]
    fn dpapi_round_trip_protects_and_restores_secret() {
        let secret = b"live_stream_key_test_99123";
        let protected = os::dpapi_protect(secret).expect("dpapi protect");
        assert_ne!(protected.as_slice(), secret);
        let restored = os::dpapi_unprotect(&protected).expect("dpapi unprotect");
        assert_eq!(restored.as_slice(), secret);
    }

    #[test]
    fn dsp_gate_compressor_and_rnnoise_run_cleanly() {
        let mut dsp = audio::ChannelDsp::new();
        let cfg = audio::DspConfig {
            rnnoise: true,
            gate_enabled: true,
            comp_enabled: true,
            ..Default::default()
        };
        let mut buf = vec![0.25f32; audio::RNNOISE_FRAME * 2];
        let meter = dsp.process_stereo_f32(&cfg, &mut buf);
        assert!(meter.peak_l_db > -60.0);
    }

    #[test]
    fn annexb_splitter_extracts_sps_pps_and_idr() {
        let stream = [
            0u8, 0, 0, 1, 0x67, 0x4D, 0x40, 0x2A,
            0, 0, 0, 1, 0x68, 0xEE, 0x3C,
            0, 0, 1, 0x65, 0x88, 0x84,
        ];
        let nals = mf::split_annexb_nals(&stream);
        assert_eq!(nals.len(), 3);
        assert_eq!(nals[0][0] & 0x1F, 7);
        assert_eq!(nals[1][0] & 0x1F, 8);
        assert_eq!(nals[2][0] & 0x1F, 5);
    }

    #[test]
    fn wasapi_audio_engine_starts_updates_dsp_and_stops_cleanly() {
        let engine = audio::AudioEngine::start(true);
        engine.set_channel_config(
            0,
            audio::DspConfig {
                gain_db: -3.0,
                rnnoise: true,
                gate_enabled: true,
                comp_enabled: true,
                ..Default::default()
            },
        );
        engine.set_channel_config(
            1,
            audio::DspConfig {
                gain_db: 0.0,
                muted: true,
                ..Default::default()
            },
        );
        thread::sleep(Duration::from_millis(60));
        let m = engine.meters();
        assert!(m.mic.peak_l_db <= -99.0);
        let mut frame = vec![0.0f32; 1024 * 2];
        engine.pop_track_1024(0, &mut frame);
        engine.stop();
    }

    #[test]
    fn rtmp_url_parser_handles_facebook_twitch_youtube_and_custom() {
        let fb = rtmp::parse_rtmp_url("rtmps://live-api-s.facebook.com:443/rtmp/", "FB-12345").expect("fb");
        assert!(fb.is_tls);
        assert_eq!(fb.host, "live-api-s.facebook.com");
        assert_eq!(fb.port, 443);
        assert_eq!(fb.app, "rtmp");
        assert_eq!(fb.stream_key, "FB-12345");

        let tw = rtmp::parse_rtmp_url("rtmps://live.twitch.tv/app", "live_abc").expect("tw");
        assert!(tw.is_tls);
        assert_eq!(tw.app, "app");
        assert_eq!(tw.stream_key, "live_abc");

        let cu = rtmp::parse_rtmp_url("rtmp://127.0.0.1:1935/live/mykey", "").expect("custom");
        assert!(!cu.is_tls);
        assert_eq!(cu.port, 1935);
        assert_eq!(cu.app, "live");
        assert_eq!(cu.stream_key, "mykey");
    }

    #[test]
    fn mf_h264_encoder_produces_real_video_packets_and_avcc() {
        let mut enc = mf::VideoEncoder::open(320, 240, 30, 1_500_000, 0).expect("open h264");
        let nv12 = vec![128u8; 320 * 240 * 3 / 2];
        let mut total = 0usize;
        for _ in 0..10 {
            total += enc.encode_nv12(&nv12).expect("encode").len();
        }
        total += enc.flush().expect("flush").len();
        assert!(total > 0, "expected encoded H.264 packets");
        assert!(!enc.sps.is_empty(), "expected SPS extracted");
        assert!(!enc.pps.is_empty(), "expected PPS extracted");
    }
}
