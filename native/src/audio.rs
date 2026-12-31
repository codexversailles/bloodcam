use nnnoiseless::DenoiseState;

pub const SAMPLE_RATE: u32 = 48_000;
pub const RNNOISE_FRAME: usize = DenoiseState::FRAME_SIZE;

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
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MeterSnapshot {
    pub peak_l_db: f32,
    pub peak_r_db: f32,
    pub rms_l_db: f32,
    pub rms_r_db: f32,
    pub gate_open: bool,
    pub comp_reduction_db: f32,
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
        .and_then(|e| e.get_default_device(wasapi::Direction::Render))
        .is_ok()
}
