use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use nnnoiseless::DenoiseState;
use parking_lot::Mutex;
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
pub const RNNOISE_FRAME: usize = DenoiseState::FRAME_SIZE;
const MIX_BLOCK_FRAMES: usize = RNNOISE_FRAME;
const MIX_BLOCK_SAMPLES: usize = MIX_BLOCK_FRAMES * CHANNELS;
const CAPTURE_RING_CAP: usize = MIX_BLOCK_SAMPLES * 12;
const OUTPUT_RING_CAP: usize = (SAMPLE_RATE as usize) * CHANNELS;
const MONITOR_BUFFER_HNS: i64 = 200_000;

#[derive(Clone, Copy, Debug)]
pub struct DspConfig {
    pub rnnoise: bool,
    pub gate_enabled: bool,
    pub gate_open_db: f32,
    pub gate_close_db: f32,
    pub comp_enabled: bool,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub comp_makeup_db: f32,
    pub gain_db: f32,
    pub muted: bool,
    pub ducking_enabled: bool,
    pub monitor_mode: u32,
    pub process_pid: u32,
    pub include_process_tree: bool,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            rnnoise: false,
            gate_enabled: false,
            gate_open_db: -36.0,
            gate_close_db: -42.0,
            comp_enabled: false,
            comp_threshold_db: -18.0,
            comp_ratio: 4.0,
            comp_makeup_db: 0.0,
            gain_db: 0.0,
            muted: false,
            ducking_enabled: false,
            monitor_mode: 0,
            process_pid: 0,
            include_process_tree: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MeterSnapshot {
    pub peak_l_db: f32,
    pub peak_r_db: f32,
    pub rms_l_db: f32,
    pub rms_r_db: f32,
    pub gate_open: bool,
    pub comp_reduction_db: f32,
}

impl Default for MeterSnapshot {
    fn default() -> Self {
        Self {
            peak_l_db: -100.0,
            peak_r_db: -100.0,
            rms_l_db: -100.0,
            rms_r_db: -100.0,
            gate_open: true,
            comp_reduction_db: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DualMeterSnapshot {
    pub sys: MeterSnapshot,
    pub mic: MeterSnapshot,
}

#[derive(Clone, Debug)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
}

pub fn db_to_gain(db: f32) -> f32 {
    if db <= -96.0 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 1e-5 {
        -100.0
    } else {
        20.0 * gain.log10()
    }
}

pub struct ChannelDsp {
    denoiser_l: Box<DenoiseState<'static>>,
    denoiser_r: Box<DenoiseState<'static>>,
    gate_open: bool,
    gate_gain: f32,
    comp_env: f32,
}

impl ChannelDsp {
    pub fn new() -> Self {
        Self {
            denoiser_l: DenoiseState::new(),
            denoiser_r: DenoiseState::new(),
            gate_open: true,
            gate_gain: 1.0,
            comp_env: 0.0,
        }
    }

    pub fn process_stereo_f32(&mut self, cfg: &DspConfig, stereo: &mut [f32]) -> MeterSnapshot {
        if cfg.muted {
            stereo.fill(0.0);
            return MeterSnapshot {
                peak_l_db: -100.0,
                peak_r_db: -100.0,
                rms_l_db: -100.0,
                rms_r_db: -100.0,
                gate_open: false,
                comp_reduction_db: 0.0,
            };
        }

        if cfg.rnnoise && stereo.len() >= RNNOISE_FRAME * 2 {
            let mut in_l = [0.0f32; RNNOISE_FRAME];
            let mut in_r = [0.0f32; RNNOISE_FRAME];
            let mut out_l = [0.0f32; RNNOISE_FRAME];
            let mut out_r = [0.0f32; RNNOISE_FRAME];
            for chunk in stereo.chunks_exact_mut(RNNOISE_FRAME * 2) {
                for i in 0..RNNOISE_FRAME {
                    in_l[i] = chunk[i * 2] * 32768.0;
                    in_r[i] = chunk[i * 2 + 1] * 32768.0;
                }
                self.denoiser_l.process_frame(&mut out_l, &in_l);
                self.denoiser_r.process_frame(&mut out_r, &in_r);
                for i in 0..RNNOISE_FRAME {
                    chunk[i * 2] = out_l[i] / 32768.0;
                    chunk[i * 2 + 1] = out_r[i] / 32768.0;
                }
            }
        }

        let user_gain = db_to_gain(cfg.gain_db);
        let makeup = if cfg.comp_enabled { db_to_gain(cfg.comp_makeup_db) } else { 1.0 };
        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;
        let mut sum_sq_l = 0.0f32;
        let mut sum_sq_r = 0.0f32;
        let mut max_gr_db = 0.0f32;

        for frame in stereo.chunks_exact_mut(2) {
            let mut l = frame[0];
            let mut r = frame[1];
            let level = l.abs().max(r.abs());
            let level_db = gain_to_db(level);

            if cfg.gate_enabled {
                if self.gate_open {
                    if level_db < cfg.gate_close_db {
                        self.gate_open = false;
                    }
                } else if level_db >= cfg.gate_open_db {
                    self.gate_open = true;
                }
                let target = if self.gate_open { 1.0 } else { 0.0 };
                self.gate_gain += (target - self.gate_gain) * 0.02;
                l *= self.gate_gain;
                r *= self.gate_gain;
            }

            if cfg.comp_enabled {
                self.comp_env = self.comp_env * 0.995 + level * 0.005;
                let env_db = gain_to_db(self.comp_env);
                if env_db > cfg.comp_threshold_db && cfg.comp_ratio > 1.0 {
                    let over = env_db - cfg.comp_threshold_db;
                    let gr = over * (1.0 - 1.0 / cfg.comp_ratio);
                    max_gr_db = max_gr_db.max(gr);
                    let g = db_to_gain(-gr) * makeup;
                    l *= g;
                    r *= g;
                } else {
                    l *= makeup;
                    r *= makeup;
                }
            }

            l = (l * user_gain).clamp(-1.0, 1.0);
            r = (r * user_gain).clamp(-1.0, 1.0);
            frame[0] = l;
            frame[1] = r;

            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
            sum_sq_l += l * l;
            sum_sq_r += r * r;
        }

        let frames = (stereo.len() / 2).max(1) as f32;
        MeterSnapshot {
            peak_l_db: gain_to_db(peak_l),
            peak_r_db: gain_to_db(peak_r),
            rms_l_db: gain_to_db((sum_sq_l / frames).sqrt()),
            rms_r_db: gain_to_db((sum_sq_r / frames).sqrt()),
            gate_open: self.gate_open,
            comp_reduction_db: max_gr_db,
        }
    }
}

pub fn f32_to_i16_stereo(src: &[f32], dst: &mut Vec<i16>) {
    dst.resize(src.len(), 0);
    for (i, &s) in src.iter().enumerate() {
        dst[i] = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
    }
}

pub fn probe_wasapi_available() -> bool {
    let _ = wasapi::initialize_mta();
    wasapi::DeviceEnumerator::new()
        .and_then(|e| e.get_default_device(Direction::Render))
        .is_ok()
}

pub fn list_audio_devices(capture: bool) -> Vec<AudioDeviceInfo> {
    let dir = if capture { Direction::Capture } else { Direction::Render };
    thread::spawn(move || {
        let _ = wasapi::initialize_mta();
        let Ok(enumerator) = DeviceEnumerator::new() else {
            return Vec::new();
        };
        let Ok(collection) = enumerator.get_device_collection(dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in &collection {
            if let Ok(dev) = item {
                if let (Ok(id), Ok(name)) = (dev.get_id(), dev.get_friendlyname()) {
                    out.push(AudioDeviceInfo { id, name });
                }
            }
        }
        let default_id = enumerator.get_default_device(dir).and_then(|d| d.get_id()).ok();
        out.sort_by_key(|d| default_id.as_deref() != Some(d.id.as_str()));
        out
    })
    .join()
    .unwrap_or_default()
}

struct AudioEngineShared {
    stop: AtomicBool,
    record_enabled: AtomicBool,
    sys_cfg: Mutex<DspConfig>,
    mic_cfg: Mutex<DspConfig>,
    sys_ring: Mutex<VecDeque<f32>>,
    mic_ring: Mutex<VecDeque<f32>>,
    monitor_ring: Mutex<VecDeque<f32>>,
    mix_out: Mutex<VecDeque<f32>>,
    sys_out: Mutex<VecDeque<f32>>,
    mic_out: Mutex<VecDeque<f32>>,
    meters: Mutex<DualMeterSnapshot>,
}

pub struct AudioEngine {
    shared: Arc<AudioEngineShared>,
    threads: Vec<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn start(record_enabled: bool) -> Self {
        let shared = Arc::new(AudioEngineShared {
            stop: AtomicBool::new(false),
            record_enabled: AtomicBool::new(record_enabled),
            sys_cfg: Mutex::new(DspConfig::default()),
            mic_cfg: Mutex::new(DspConfig::default()),
            sys_ring: Mutex::new(VecDeque::with_capacity(CAPTURE_RING_CAP)),
            mic_ring: Mutex::new(VecDeque::with_capacity(CAPTURE_RING_CAP)),
            monitor_ring: Mutex::new(VecDeque::with_capacity(CAPTURE_RING_CAP)),
            mix_out: Mutex::new(VecDeque::with_capacity(OUTPUT_RING_CAP)),
            sys_out: Mutex::new(VecDeque::with_capacity(OUTPUT_RING_CAP)),
            mic_out: Mutex::new(VecDeque::with_capacity(OUTPUT_RING_CAP)),
            meters: Mutex::new(DualMeterSnapshot::default()),
        });

        let mut threads = Vec::with_capacity(4);
        let s_sys = shared.clone();
        threads.push(thread::spawn(move || capture_sys_loop(&s_sys)));
        let s_mic = shared.clone();
        threads.push(thread::spawn(move || capture_mic_loop(&s_mic)));
        let s_mix = shared.clone();
        threads.push(thread::spawn(move || mixer_loop(&s_mix)));
        let s_mon = shared.clone();
        threads.push(thread::spawn(move || monitor_render_loop(&s_mon)));

        Self { shared, threads }
    }

    pub fn set_channel_config(&self, channel: u32, cfg: DspConfig) {
        if channel == 0 {
            *self.shared.sys_cfg.lock() = cfg;
        } else {
            *self.shared.mic_cfg.lock() = cfg;
        }
    }

    pub fn meters(&self) -> DualMeterSnapshot {
        *self.shared.meters.lock()
    }

    pub fn pop_track_1024(&self, track_index: usize, dst: &mut [f32]) {
        let ring = match track_index {
            1 => &self.shared.sys_out,
            2 => &self.shared.mic_out,
            _ => &self.shared.mix_out,
        };
        let mut q = ring.lock();
        let avail = q.len().min(dst.len());
        for i in 0..avail {
            dst[i] = q.pop_front().unwrap_or(0.0);
        }
        for s in &mut dst[avail..] {
            *s = 0.0;
        }
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for jh in self.threads.drain(..) {
            let _ = jh.join();
        }
    }
}

fn push_ring_capped(ring: &Mutex<VecDeque<f32>>, samples: &[f32], cap: usize) {
    let mut q = ring.lock();
    if q.len() + samples.len() > cap {
        let drop_n = (q.len() + samples.len() - cap).min(q.len());
        let aligned = drop_n & !1;
        q.drain(..aligned);
    }
    q.extend(samples.iter().copied());
}

fn drain_block(ring: &Mutex<VecDeque<f32>>, dst: &mut [f32]) {
    let mut q = ring.lock();
    let avail = q.len().min(dst.len());
    for i in 0..avail {
        dst[i] = q.pop_front().unwrap_or(0.0);
    }
    for s in &mut dst[avail..] {
        *s = 0.0;
    }
}

fn sleep_interruptible(stop: &AtomicBool, total_ms: u64) {
    let mut waited = 0u64;
    while waited < total_ms && !stop.load(Ordering::Relaxed) {
        let step = (total_ms - waited).min(50);
        thread::sleep(Duration::from_millis(step));
        waited += step;
    }
}

fn capture_sys_loop(shared: &AudioEngineShared) {
    let _ = wasapi::initialize_mta();
    while !shared.stop.load(Ordering::Relaxed) {
        let (pid, include_tree) = {
            let c = shared.sys_cfg.lock();
            (c.process_pid, c.include_process_tree)
        };
        let res = run_capture_stream(shared, Direction::Render, pid, include_tree, &shared.sys_ring);
        if res.is_err() {
            sleep_interruptible(&shared.stop, 500);
        }
    }
}

fn capture_mic_loop(shared: &AudioEngineShared) {
    let _ = wasapi::initialize_mta();
    while !shared.stop.load(Ordering::Relaxed) {
        let res = run_capture_stream(shared, Direction::Capture, 0, true, &shared.mic_ring);
        if res.is_err() {
            sleep_interruptible(&shared.stop, 1000);
        }
    }
}

fn run_capture_stream(
    shared: &AudioEngineShared,
    dir: Direction,
    pid: u32,
    include_tree: bool,
    ring: &Mutex<VecDeque<f32>>,
) -> Result<(), String> {
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, CHANNELS, None);
    let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
    let mut device_in_use: Option<String> = None;
    let is_sys = matches!(dir, Direction::Render);

    let (mut client, mode) = if is_sys && pid > 0 {
        let c = AudioClient::new_application_loopback_client(pid, include_tree)
            .map_err(|e| e.to_string())?;
        (
            c,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 0,
            },
        )
    } else {
        let device = enumerator
            .get_default_device(dir)
            .map_err(|e| e.to_string())?;
        device_in_use = device.get_id().ok();
        let c = device.get_iaudioclient().map_err(|e| e.to_string())?;
        (
            c,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 1_000_000,
            },
        )
    };

    client
        .initialize_client(&format, Direction::Capture, mode, None)
        .map_err(|e| e.to_string())?;
    let event = match mode {
        StreamMode::EventsShared { .. } => {
            Some(client.set_get_eventhandle().map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    let capture = client.get_audiocaptureclient().map_err(|e| e.to_string())?;
    client.start_stream().map_err(|e| e.to_string())?;

    let mut raw: VecDeque<u8> = VecDeque::new();
    let mut f32_buf: Vec<f32> = Vec::with_capacity(MIX_BLOCK_SAMPLES * 2);
    let mut checked = Instant::now();
    let mut last_sound = Instant::now();

    while !shared.stop.load(Ordering::Relaxed) {
        if is_sys {
            let cur = shared.sys_cfg.lock();
            if cur.process_pid != pid || (pid > 0 && cur.include_process_tree != include_tree) {
                break;
            }
        }

        loop {
            let before = raw.len();
            let info = capture
                .read_from_device_to_deque(&mut raw)
                .map_err(|e| e.to_string())?;
            if raw.len() == before {
                break;
            }
            if info.flags.silent {
                raw.range_mut(before..).for_each(|b| *b = 0);
            }
        }

        let usable = (raw.len() / 8) * 8;
        if usable > 0 {
            f32_buf.clear();
            for _ in 0..(usable / 4) {
                let b0 = raw.pop_front().unwrap_or(0);
                let b1 = raw.pop_front().unwrap_or(0);
                let b2 = raw.pop_front().unwrap_or(0);
                let b3 = raw.pop_front().unwrap_or(0);
                f32_buf.push(f32::from_le_bytes([b0, b1, b2, b3]));
            }
            push_ring_capped(ring, &f32_buf, CAPTURE_RING_CAP);
            last_sound = Instant::now();
        }

        if pid == 0 && checked.elapsed() >= Duration::from_secs(1) {
            checked = Instant::now();
            let cur_default = enumerator.get_default_device(dir).and_then(|d| d.get_id()).ok();
            if cur_default != device_in_use {
                break;
            }
        }

        match &event {
            Some(ev) => {
                let _ = ev.wait_for_event(20);
            }
            None => {
                let ms = if last_sound.elapsed() >= Duration::from_millis(50) { 10 } else { 5 };
                thread::sleep(Duration::from_millis(ms));
            }
        }
    }

    let _ = client.stop_stream();
    Ok(())
}

fn smooth_meter(prev: MeterSnapshot, cur: MeterSnapshot) -> MeterSnapshot {
    let decay = 3.0f32;
    let peak_l_db = cur.peak_l_db.max(prev.peak_l_db - decay).max(-100.0);
    let peak_r_db = cur.peak_r_db.max(prev.peak_r_db - decay).max(-100.0);
    let rms_l_db = cur.rms_l_db.max(prev.rms_l_db - decay).max(-100.0);
    let rms_r_db = cur.rms_r_db.max(prev.rms_r_db - decay).max(-100.0);
    MeterSnapshot {
        peak_l_db,
        peak_r_db,
        rms_l_db,
        rms_r_db,
        gate_open: cur.gate_open,
        comp_reduction_db: cur.comp_reduction_db,
    }
}

fn mixer_loop(shared: &AudioEngineShared) {
    let mut sys_dsp = ChannelDsp::new();
    let mut mic_dsp = ChannelDsp::new();
    let mut sys_block = [0.0f32; MIX_BLOCK_SAMPLES];
    let mut mic_block = [0.0f32; MIX_BLOCK_SAMPLES];
    let mut mix_block = [0.0f32; MIX_BLOCK_SAMPLES];
    let mut mon_block = [0.0f32; MIX_BLOCK_SAMPLES];
    let mut duck_gain = 1.0f32;
    let period = Duration::from_millis(10);

    while !shared.stop.load(Ordering::Relaxed) {
        let t0 = Instant::now();
        let sys_cfg = *shared.sys_cfg.lock();
        let mic_cfg = *shared.mic_cfg.lock();

        drain_block(&shared.sys_ring, &mut sys_block);
        drain_block(&shared.mic_ring, &mut mic_block);

        let mic_meter_raw = mic_dsp.process_stereo_f32(&mic_cfg, &mut mic_block);

        if sys_cfg.ducking_enabled && !mic_cfg.muted {
            let mic_hot = mic_meter_raw.rms_l_db.max(mic_meter_raw.rms_r_db) > -36.0;
            let target = if mic_hot { 0.25 } else { 1.0 };
            for frame in sys_block.chunks_exact_mut(2) {
                duck_gain += (target - duck_gain) * 0.01;
                frame[0] *= duck_gain;
                frame[1] *= duck_gain;
            }
        } else {
            duck_gain = 1.0;
        }

        let sys_meter_raw = sys_dsp.process_stereo_f32(&sys_cfg, &mut sys_block);

        {
            let mut m = shared.meters.lock();
            m.sys = if sys_cfg.muted {
                MeterSnapshot::default()
            } else {
                smooth_meter(m.sys, sys_meter_raw)
            };
            m.mic = if mic_cfg.muted {
                MeterSnapshot::default()
            } else {
                smooth_meter(m.mic, mic_meter_raw)
            };
        }

        let mon_sys = sys_cfg.monitor_mode == 1 || sys_cfg.monitor_mode == 2;
        let mon_mic = mic_cfg.monitor_mode == 1 || mic_cfg.monitor_mode == 2;
        if mon_sys || mon_mic {
            for i in 0..MIX_BLOCK_SAMPLES {
                let mut s = 0.0f32;
                if mon_sys {
                    s += sys_block[i];
                }
                if mon_mic {
                    s += mic_block[i];
                }
                mon_block[i] = s.clamp(-1.0, 1.0);
            }
            push_ring_capped(&shared.monitor_ring, &mon_block, CAPTURE_RING_CAP);
        }

        if shared.record_enabled.load(Ordering::Relaxed) {
            let out_sys = sys_cfg.monitor_mode != 1;
            let out_mic = mic_cfg.monitor_mode != 1;
            for i in 0..MIX_BLOCK_SAMPLES {
                let mut s = 0.0f32;
                if out_sys {
                    s += sys_block[i];
                }
                if out_mic {
                    s += mic_block[i];
                }
                mix_block[i] = s.clamp(-1.0, 1.0);
            }
            push_ring_capped(&shared.mix_out, &mix_block, OUTPUT_RING_CAP);
            push_ring_capped(&shared.sys_out, &sys_block, OUTPUT_RING_CAP);
            push_ring_capped(&shared.mic_out, &mic_block, OUTPUT_RING_CAP);
        }

        let elapsed = t0.elapsed();
        if elapsed < period {
            thread::sleep(period - elapsed);
        }
    }
}

fn monitor_active(shared: &AudioEngineShared) -> bool {
    let s = shared.sys_cfg.lock().monitor_mode;
    let m = shared.mic_cfg.lock().monitor_mode;
    s == 1 || s == 2 || m == 1 || m == 2
}

fn monitor_render_loop(shared: &AudioEngineShared) {
    let _ = wasapi::initialize_mta();
    while !shared.stop.load(Ordering::Relaxed) {
        if !monitor_active(shared) {
            sleep_interruptible(&shared.stop, 100);
            continue;
        }
        let res = run_monitor_stream(shared);
        if res.is_err() {
            sleep_interruptible(&shared.stop, 500);
        }
    }
}

fn run_monitor_stream(shared: &AudioEngineShared) -> Result<(), String> {
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, CHANNELS, None);
    let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
    let device = enumerator
        .get_default_device(Direction::Render)
        .map_err(|e| e.to_string())?;
    let in_use = device.get_id().ok();
    let mut client = device.get_iaudioclient().map_err(|e| e.to_string())?;
    client
        .initialize_client(
            &format,
            Direction::Render,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: MONITOR_BUFFER_HNS,
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    let event = client.set_get_eventhandle().map_err(|e| e.to_string())?;
    let render = client.get_audiorenderclient().map_err(|e| e.to_string())?;

    let init_space = client
        .get_available_space_in_frames()
        .map_err(|e| e.to_string())? as usize;
    if init_space > 0 {
        let zeros = vec![0u8; init_space * CHANNELS * 4];
        render
            .write_to_device(&zeros, None)
            .map_err(|e| e.to_string())?;
    }
    client.start_stream().map_err(|e| e.to_string())?;

    let mut samples: Vec<f32> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    let mut checked = Instant::now();

    while !shared.stop.load(Ordering::Relaxed) && monitor_active(shared) {
        let _ = event.wait_for_event(25);
        let frames = client
            .get_available_space_in_frames()
            .map_err(|e| e.to_string())? as usize;
        if frames > 0 {
            let need = frames * CHANNELS;
            samples.resize(need, 0.0);
            drain_block(&shared.monitor_ring, &mut samples);
            bytes.clear();
            bytes.reserve(need * 4);
            for &s in &samples {
                bytes.extend_from_slice(&s.to_le_bytes());
            }
            render
                .write_to_device(&bytes, None)
                .map_err(|e| e.to_string())?;
        }
        if checked.elapsed() >= Duration::from_secs(1) {
            checked = Instant::now();
            let cur = enumerator
                .get_default_device(Direction::Render)
                .and_then(|d| d.get_id())
                .ok();
            if cur != in_use {
                break;
            }
        }
    }

    let _ = client.stop_stream();
    Ok(())
}
