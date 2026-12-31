use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use schannel::schannel_cred::{Direction as TlsDir, SchannelCred};
use schannel::tls_stream::{Builder as TlsBuilder, TlsStream};

pub const RTMP_STATE_IDLE: u32 = 0;
pub const RTMP_STATE_CONNECTING: u32 = 1;
pub const RTMP_STATE_LIVE: u32 = 2;
pub const RTMP_STATE_ERROR: u32 = 3;

const CHUNK_SIZE_OUT: usize = 4096;
const MAX_PENDING_PACKETS: usize = 240;

#[derive(Clone, Copy, Debug)]
pub struct RtmpStatusSnapshot {
    pub state: u32,
    pub kbps: u32,
    pub dropped_frames: u64,
    pub bytes_sent: u64,
}

#[derive(Clone, Debug)]
pub struct ParsedRtmpUrl {
    pub is_tls: bool,
    pub host: String,
    pub port: u16,
    pub app: String,
    pub stream_key: String,
    pub tc_url: String,
}

pub fn parse_rtmp_url(url: &str, key_override: &str) -> Option<ParsedRtmpUrl> {
    let trimmed = url.trim();
    let (is_tls, rest) = if let Some(r) = trimmed.strip_prefix("rtmps://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("rtmp://") {
        (false, r)
    } else {
        return None;
    };

    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx + 1..]),
        None => (rest, ""),
    };
    if host_port.is_empty() {
        return None;
    }

    let (host, port) = match host_port.rfind(':') {
        Some(c) => {
            let h = &host_port[..c];
            let p: u16 = host_port[c + 1..].parse().ok()?;
            if h.is_empty() || p == 0 {
                return None;
            }
            (h.to_string(), p)
        }
        None => (host_port.to_string(), if is_tls { 443 } else { 1935 }),
    };

    let clean_path = path.trim_matches('/');
    let mut app = "live".to_string();
    let mut stream_key = key_override.trim().to_string();
    if !clean_path.is_empty() {
        if let Some(s) = clean_path.find('/') {
            app = clean_path[..s].to_string();
            if stream_key.is_empty() {
                stream_key = clean_path[s + 1..].to_string();
            }
        } else {
            app = clean_path.to_string();
        }
    }

    let scheme = if is_tls { "rtmps" } else { "rtmp" };
    let default_port = if is_tls { 443 } else { 1935 };
    let tc_url = if port == default_port {
        format!("{scheme}://{host}/{app}")
    } else {
        format!("{scheme}://{host}:{port}/{app}")
    };

    Some(ParsedRtmpUrl {
        is_tls,
        host,
        port,
        app,
        stream_key,
        tc_url,
    })
}

enum Transport {
    Plain(TcpStream),
    Tls(TlsStream<TcpStream>),
}

impl Transport {
    fn connect(ep: &ParsedRtmpUrl) -> Result<Self, String> {
        let tcp = TcpStream::connect((ep.host.as_str(), ep.port))
            .map_err(|e| format!("RTMP TCP connect failed ({}:{}): {e}", ep.host, ep.port))?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
        if ep.is_tls {
            let cred = SchannelCred::builder()
                .acquire(TlsDir::Outbound)
                .map_err(|e| format!("Schannel cred failed: {e}"))?;
            let tls = TlsBuilder::new()
                .domain(&ep.host)
                .connect(cred, tcp)
                .map_err(|e| format!("RTMPS TLS handshake failed: {e}"))?;
            Ok(Self::Tls(tls))
        } else {
            Ok(Self::Plain(tcp))
        }
    }

    fn write_all(&mut self, buf: &[u8]) -> Result<(), String> {
        match self {
            Self::Plain(s) => s.write_all(buf).map_err(|e| format!("RTMP write failed: {e}")),
            Self::Tls(s) => s.write_all(buf).map_err(|e| format!("RTMPS write failed: {e}")),
        }
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), String> {
        match self {
            Self::Plain(s) => s.read_exact(buf).map_err(|e| format!("RTMP read failed: {e}")),
            Self::Tls(s) => s.read_exact(buf).map_err(|e| format!("RTMPS read failed: {e}")),
        }
    }

    fn set_nonblocking_reads(&mut self) {
        match self {
            Self::Plain(s) => {
                let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
            }
            Self::Tls(s) => {
                let _ = s.get_ref().set_read_timeout(Some(Duration::from_millis(200)));
            }
        }
    }

    fn try_drain(&mut self) {
        let mut scratch = [0u8; 2048];
        match self {
            Self::Plain(s) => {
                let _ = s.read(&mut scratch);
            }
            Self::Tls(s) => {
                let _ = s.read(&mut scratch);
            }
        }
    }
}

fn amf_str(out: &mut Vec<u8>, s: &str) {
    out.push(0x02);
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u16).to_be_bytes());
    out.extend_from_slice(b);
}

fn amf_num(out: &mut Vec<u8>, n: f64) {
    out.push(0x00);
    out.extend_from_slice(&n.to_be_bytes());
}

fn amf_bool(out: &mut Vec<u8>, v: bool) {
    out.push(0x01);
    out.push(if v { 1 } else { 0 });
}

fn amf_null(out: &mut Vec<u8>) {
    out.push(0x05);
}

fn amf_prop_str(out: &mut Vec<u8>, k: &str, v: &str) {
    let kb = k.as_bytes();
    out.extend_from_slice(&(kb.len() as u16).to_be_bytes());
    out.extend_from_slice(kb);
    amf_str(out, v);
}

fn amf_prop_num(out: &mut Vec<u8>, k: &str, v: f64) {
    let kb = k.as_bytes();
    out.extend_from_slice(&(kb.len() as u16).to_be_bytes());
    out.extend_from_slice(kb);
    amf_num(out, v);
}

fn amf_prop_bool(out: &mut Vec<u8>, k: &str, v: bool) {
    let kb = k.as_bytes();
    out.extend_from_slice(&(kb.len() as u16).to_be_bytes());
    out.extend_from_slice(kb);
    amf_bool(out, v);
}

fn amf_obj_end(out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x00, 0x00, 0x09]);
}

fn build_chunked(csid: u8, ts: u32, msg_type: u8, stream_id: u32, payload: &[u8], chunk_size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 32);
    let ext = ts >= 0xFFFFFF;
    let ts_hdr = if ext { 0xFFFFFF } else { ts };
    out.push(csid & 0x3F);
    out.push(((ts_hdr >> 16) & 0xFF) as u8);
    out.push(((ts_hdr >> 8) & 0xFF) as u8);
    out.push((ts_hdr & 0xFF) as u8);
    let len = payload.len() as u32;
    out.push(((len >> 16) & 0xFF) as u8);
    out.push(((len >> 8) & 0xFF) as u8);
    out.push((len & 0xFF) as u8);
    out.push(msg_type);
    out.extend_from_slice(&stream_id.to_le_bytes());
    if ext {
        out.extend_from_slice(&ts.to_be_bytes());
    }
    let mut off = 0usize;
    while off < payload.len() {
        if off > 0 {
            out.push(0xC0 | (csid & 0x3F));
            if ext {
                out.extend_from_slice(&ts.to_be_bytes());
            }
        }
        let take = (payload.len() - off).min(chunk_size);
        out.extend_from_slice(&payload[off..off + take]);
        off += take;
    }
    out
}

fn flv_video_seq(codec: u32, cfg: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(cfg.len() + 8);
    match codec {
        1 => {
            out.push(0x90);
            out.extend_from_slice(b"hvc1");
            out.extend_from_slice(cfg);
        }
        2 => {
            out.push(0x90);
            out.extend_from_slice(b"av01");
            out.extend_from_slice(cfg);
        }
        _ => {
            out.extend_from_slice(&[0x17, 0x00, 0x00, 0x00, 0x00]);
            out.extend_from_slice(cfg);
        }
    }
    out
}

fn flv_video_frame(codec: u32, keyframe: bool, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 8);
    match codec {
        1 => {
            let ft: u8 = if keyframe { 1 } else { 2 };
            out.push(0x80 | (ft << 4) | 0x01);
            out.extend_from_slice(b"hvc1");
            out.extend_from_slice(&[0x00, 0x00, 0x00]);
            out.extend_from_slice(payload);
        }
        2 => {
            let ft: u8 = if keyframe { 1 } else { 2 };
            out.push(0x80 | (ft << 4) | 0x03);
            out.extend_from_slice(b"av01");
            out.extend_from_slice(payload);
        }
        _ => {
            out.push(if keyframe { 0x17 } else { 0x27 });
            out.extend_from_slice(&[0x01, 0x00, 0x00, 0x00]);
            out.extend_from_slice(payload);
        }
    }
    out
}

fn flv_audio_seq() -> [u8; 4] {
    [0xAF, 0x00, 0x11, 0x90]
}

fn flv_audio_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 2);
    out.push(0xAF);
    out.push(0x01);
    out.extend_from_slice(payload);
    out
}

struct OutPacket {
    track_id: u32,
    dts_ms: u32,
    keyframe: bool,
    data: Vec<u8>,
}

struct RtmpShared {
    stop: AtomicBool,
    state: AtomicU32,
    kbps: AtomicU32,
    dropped: AtomicU64,
    bytes_sent: AtomicU64,
    video_cfg: Mutex<Vec<u8>>,
    queue: Mutex<VecDeque<OutPacket>>,
}

struct RtmpHandle {
    shared: Arc<RtmpShared>,
    worker: Option<JoinHandle<()>>,
}

static NEXT_RTMP_ID: AtomicU64 = AtomicU64::new(1);
static RTMP_PUBLISHERS: Mutex<Option<HashMap<u64, RtmpHandle>>> = Mutex::new(None);

fn do_handshake_and_publish(
    tr: &mut Transport,
    ep: &ParsedRtmpUrl,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
) -> Result<(), String> {
    let mut c0c1 = vec![0u8; 1537];
    c0c1[0] = 3;
    let mut rng: u64 = 0x517CC1B727220A95;
    for b in &mut c0c1[9..] {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        *b = (rng & 0xFF) as u8;
    }
    tr.write_all(&c0c1)?;

    let mut s0s1s2 = vec![0u8; 1 + 1536 + 1536];
    tr.read_exact(&mut s0s1s2)?;
    if s0s1s2[0] != 3 {
        return Err(format!("RTMP server version mismatch: {}", s0s1s2[0]));
    }
    tr.write_all(&s0s1s2[1..1537])?;

    let mut cs_payload = Vec::with_capacity(4);
    cs_payload.extend_from_slice(&(CHUNK_SIZE_OUT as u32).to_be_bytes());
    tr.write_all(&build_chunked(2, 0, 1, 0, &cs_payload, 128))?;

    let mut connect = Vec::new();
    amf_str(&mut connect, "connect");
    amf_num(&mut connect, 1.0);
    connect.push(0x03);
    amf_prop_str(&mut connect, "app", &ep.app);
    amf_prop_str(&mut connect, "type", "nonprivate");
    amf_prop_str(&mut connect, "flashVer", "FMLE/3.0 (compatible; BloodCam/0.1)");
    amf_prop_str(&mut connect, "tcUrl", &ep.tc_url);
    amf_prop_bool(&mut connect, "fpad", false);
    amf_prop_num(&mut connect, "audioCodecs", 1024.0);
    amf_prop_num(&mut connect, "videoCodecs", 128.0);
    amf_obj_end(&mut connect);
    tr.write_all(&build_chunked(3, 0, 20, 0, &connect, CHUNK_SIZE_OUT))?;

    let mut release = Vec::new();
    amf_str(&mut release, "releaseStream");
    amf_num(&mut release, 2.0);
    amf_null(&mut release);
    amf_str(&mut release, &ep.stream_key);
    tr.write_all(&build_chunked(3, 0, 20, 0, &release, CHUNK_SIZE_OUT))?;

    let mut fcpub = Vec::new();
    amf_str(&mut fcpub, "FCPublish");
    amf_num(&mut fcpub, 3.0);
    amf_null(&mut fcpub);
    amf_str(&mut fcpub, &ep.stream_key);
    tr.write_all(&build_chunked(3, 0, 20, 0, &fcpub, CHUNK_SIZE_OUT))?;

    let mut create_stream = Vec::new();
    amf_str(&mut create_stream, "createStream");
    amf_num(&mut create_stream, 4.0);
    amf_null(&mut create_stream);
    tr.write_all(&build_chunked(3, 0, 20, 0, &create_stream, CHUNK_SIZE_OUT))?;

    tr.set_nonblocking_reads();
    tr.try_drain();

    let mut publish = Vec::new();
    amf_str(&mut publish, "publish");
    amf_num(&mut publish, 5.0);
    amf_null(&mut publish);
    amf_str(&mut publish, &ep.stream_key);
    amf_str(&mut publish, "live");
    tr.write_all(&build_chunked(3, 0, 20, 1, &publish, CHUNK_SIZE_OUT))?;

    let mut meta = Vec::new();
    amf_str(&mut meta, "@setDataFrame");
    amf_str(&mut meta, "onMetaData");
    meta.push(0x08);
    meta.extend_from_slice(&7u32.to_be_bytes());
    amf_prop_num(&mut meta, "width", width as f64);
    amf_prop_num(&mut meta, "height", height as f64);
    amf_prop_num(&mut meta, "framerate", fps as f64);
    amf_prop_num(&mut meta, "videodatarate", bitrate_kbps as f64);
    amf_prop_num(&mut meta, "audiodatarate", 192.0);
    amf_prop_num(&mut meta, "audiosamplerate", 48000.0);
    amf_prop_bool(&mut meta, "stereo", true);
    amf_obj_end(&mut meta);
    tr.write_all(&build_chunked(4, 0, 18, 1, &meta, CHUNK_SIZE_OUT))?;
    Ok(())
}

pub fn start_publisher(
    url: &str,
    key: &str,
    codec: u32,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
) -> Result<u64, String> {
    let ep = parse_rtmp_url(url, key).ok_or_else(|| "Invalid RTMP/RTMPS URL".to_string())?;
    if ep.stream_key.is_empty() {
        return Err("Stream key is empty".to_string());
    }

    let shared = Arc::new(RtmpShared {
        stop: AtomicBool::new(false),
        state: AtomicU32::new(RTMP_STATE_CONNECTING),
        kbps: AtomicU32::new(0),
        dropped: AtomicU64::new(0),
        bytes_sent: AtomicU64::new(0),
        video_cfg: Mutex::new(Vec::new()),
        queue: Mutex::new(VecDeque::with_capacity(MAX_PENDING_PACKETS)),
    });

    let bg = shared.clone();
    let worker = thread::spawn(move || {
        let mut tr = match Transport::connect(&ep) {
            Ok(t) => t,
            Err(e) => {
                crate::os::set_last_error(e);
                bg.state.store(RTMP_STATE_ERROR, Ordering::Relaxed);
                return;
            }
        };
        if let Err(e) = do_handshake_and_publish(&mut tr, &ep, width, height, fps, bitrate_kbps) {
            crate::os::set_last_error(e);
            bg.state.store(RTMP_STATE_ERROR, Ordering::Relaxed);
            return;
        }
        bg.state.store(RTMP_STATE_LIVE, Ordering::Relaxed);

        let mut sent_v_seq = false;
        let mut sent_a_seq = false;
        let mut window_start = Instant::now();
        let mut window_bytes: u64 = 0;

        while !bg.stop.load(Ordering::Relaxed) {
            if !sent_v_seq {
                let vcfg = bg.video_cfg.lock().clone();
                if !vcfg.is_empty() {
                    let flv = flv_video_seq(codec, &vcfg);
                    let wire = build_chunked(6, 0, 9, 1, &flv, CHUNK_SIZE_OUT);
                    if let Err(e) = tr.write_all(&wire) {
                        crate::os::set_last_error(e);
                        bg.state.store(RTMP_STATE_ERROR, Ordering::Relaxed);
                        return;
                    }
                    sent_v_seq = true;
                }
            }
            if !sent_a_seq {
                let flv = flv_audio_seq();
                let wire = build_chunked(4, 0, 8, 1, &flv, CHUNK_SIZE_OUT);
                if let Err(e) = tr.write_all(&wire) {
                    crate::os::set_last_error(e);
                    bg.state.store(RTMP_STATE_ERROR, Ordering::Relaxed);
                    return;
                }
                sent_a_seq = true;
            }

            let pkt = bg.queue.lock().pop_front();
            let Some(p) = pkt else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };

            let wire = if p.track_id == 1 {
                if !sent_v_seq {
                    continue;
                }
                let flv = flv_video_frame(codec, p.keyframe, &p.data);
                build_chunked(6, p.dts_ms, 9, 1, &flv, CHUNK_SIZE_OUT)
            } else {
                let flv = flv_audio_frame(&p.data);
                build_chunked(4, p.dts_ms, 8, 1, &flv, CHUNK_SIZE_OUT)
            };

            if let Err(e) = tr.write_all(&wire) {
                crate::os::set_last_error(e);
                bg.state.store(RTMP_STATE_ERROR, Ordering::Relaxed);
                return;
            }
            let n = wire.len() as u64;
            bg.bytes_sent.fetch_add(n, Ordering::Relaxed);
            window_bytes += n;
            let dt = window_start.elapsed();
            if dt >= Duration::from_secs(1) {
                let kbps = ((window_bytes * 8) as f64 / dt.as_secs_f64() / 1000.0) as u32;
                bg.kbps.store(kbps, Ordering::Relaxed);
                window_bytes = 0;
                window_start = Instant::now();
            }
        }
    });

    let id = NEXT_RTMP_ID.fetch_add(1, Ordering::Relaxed);
    let mut guard = RTMP_PUBLISHERS.lock();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(
        id,
        RtmpHandle {
            shared,
            worker: Some(worker),
        },
    );
    Ok(id)
}

pub fn set_video_config(handle: u64, cfg: &[u8]) -> bool {
    let guard = RTMP_PUBLISHERS.lock();
    let Some(h) = guard.as_ref().and_then(|m| m.get(&handle)) else {
        return false;
    };
    *h.shared.video_cfg.lock() = cfg.to_vec();
    true
}

pub fn push_packet(handle: u64, track_id: u32, dts_ms: u32, keyframe: bool, data: &[u8]) -> bool {
    let guard = RTMP_PUBLISHERS.lock();
    let Some(h) = guard.as_ref().and_then(|m| m.get(&handle)) else {
        return false;
    };
    let mut q = h.shared.queue.lock();
    if q.len() >= MAX_PENDING_PACKETS {
        if track_id == 1 && !keyframe {
            h.shared.dropped.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        q.pop_front();
        h.shared.dropped.fetch_add(1, Ordering::Relaxed);
    }
    q.push_back(OutPacket {
        track_id,
        dts_ms,
        keyframe,
        data: data.to_vec(),
    });
    true
}

pub fn query_status(handle: u64) -> Option<RtmpStatusSnapshot> {
    let guard = RTMP_PUBLISHERS.lock();
    let h = guard.as_ref().and_then(|m| m.get(&handle))?;
    Some(RtmpStatusSnapshot {
        state: h.shared.state.load(Ordering::Relaxed),
        kbps: h.shared.kbps.load(Ordering::Relaxed),
        dropped_frames: h.shared.dropped.load(Ordering::Relaxed),
        bytes_sent: h.shared.bytes_sent.load(Ordering::Relaxed),
    })
}

pub fn stop_publisher(handle: u64) -> bool {
    let removed = {
        let mut guard = RTMP_PUBLISHERS.lock();
        guard.as_mut().and_then(|m| m.remove(&handle))
    };
    let Some(mut h) = removed else {
        return false;
    };
    h.shared.stop.store(true, Ordering::Relaxed);
    if let Some(jh) = h.worker.take() {
        let _ = jh.join();
    }
    true
}
