use std::sync::OnceLock;

use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFSample, IMFTransform, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Audio, MFMediaType_Video, MFSTARTUP_LITE, MFStartup, MFTEnumEx,
    MFT_CATEGORY_AUDIO_ENCODER, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_DRAIN,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
    MFT_REGISTER_TYPE_INFO, MFSampleExtension_CleanPoint, MFVideoFormat_AV1, MFVideoFormat_H264,
    MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::core::GUID;

static MF_INIT: OnceLock<Result<(), String>> = OnceLock::new();

pub fn ensure_mf() -> Result<(), String> {
    MF_INIT
        .get_or_init(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| format!("MFStartup failed: {e}"))
        })
        .clone()
}

fn pack_u64(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | (lo as u64)
}

pub fn probe_hw_video_encoder(codec: u32) -> bool {
    if ensure_mf().is_err() {
        return false;
    }
    let subtype = codec_guid(codec);
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    unsafe {
        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count: u32 = 0;
        let ok = MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&out_info),
            &mut ptr,
            &mut count,
        )
        .is_ok();
        if !ptr.is_null() {
            let slice = std::slice::from_raw_parts_mut(ptr, count as usize);
            for item in slice.iter_mut() {
                drop(item.take());
            }
            CoTaskMemFree(Some(ptr as *const _));
        }
        ok && count > 0
    }
}

fn codec_guid(codec: u32) -> GUID {
    match codec {
        1 => MFVideoFormat_HEVC,
        2 => MFVideoFormat_AV1,
        _ => MFVideoFormat_H264,
    }
}

pub struct EncodedVideoPacket {
    pub dts_90k: u64,
    pub duration_90k: u32,
    pub keyframe: bool,
    pub avcc_data: Vec<u8>,
}

pub struct VideoEncoder {
    mft: IMFTransform,
    width: u32,
    height: u32,
    fps: u32,
    codec: u32,
    frame_index: u64,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
}

impl VideoEncoder {
    pub fn open(width: u32, height: u32, fps: u32, bitrate_bps: u32, codec: u32) -> Result<Self, String> {
        ensure_mf()?;
        let w = (width & !1).max(2);
        let h = (height & !1).max(2);
        let f = fps.clamp(1, 120);
        let subtype = codec_guid(codec);
        let mft = activate_mft(MFT_CATEGORY_VIDEO_ENCODER, MFMediaType_Video, subtype)?;

        unsafe {
            let out_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.to_string())?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &subtype).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, bitrate_bps.max(500_000)).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| e.to_string())?;
            out_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(w, h)).map_err(|e| e.to_string())?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(f, 1)).map_err(|e| e.to_string())?;
            out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1)).map_err(|e| e.to_string())?;
            if codec == 0 {
                let _ = out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, 77);
            }
            mft.SetOutputType(0, &out_type, 0).map_err(|e| format!("SetOutputType video: {e}"))?;

            let in_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType in: {e}"))?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.to_string())?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(|e| e.to_string())?;
            in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| e.to_string())?;
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(w, h)).map_err(|e| e.to_string())?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(f, 1)).map_err(|e| e.to_string())?;
            in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1)).map_err(|e| e.to_string())?;
            mft.SetInputType(0, &in_type, 0).map_err(|e| format!("SetInputType video: {e}"))?;

            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        }

        Ok(Self {
            mft,
            width: w,
            height: h,
            fps: f,
            codec,
            frame_index: 0,
            sps: Vec::new(),
            pps: Vec::new(),
        })
    }

    pub fn encode_nv12(&mut self, nv12: &[u8]) -> Result<Vec<EncodedVideoPacket>, String> {
        let dur_100ns = 10_000_000i64 / (self.fps as i64);
        let pts_100ns = (self.frame_index as i64) * dur_100ns;
        self.frame_index += 1;

        unsafe {
            let sample = make_sample(nv12, pts_100ns, dur_100ns)?;
            self.mft
                .ProcessInput(0, &sample, 0)
                .map_err(|e| format!("ProcessInput video: {e}"))?;
        }
        self.drain_available()
    }

    pub fn flush(&mut self) -> Result<Vec<EncodedVideoPacket>, String> {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        self.drain_available()
    }

    pub fn build_codec_config(&self) -> Vec<u8> {
        if self.codec == 0 && !self.sps.is_empty() && !self.pps.is_empty() {
            let profile = *self.sps.get(1).unwrap_or(&0x4D);
            let compat = *self.sps.get(2).unwrap_or(&0x40);
            let level = *self.sps.get(3).unwrap_or(&0x2A);
            let mut out = Vec::with_capacity(11 + self.sps.len() + self.pps.len());
            out.push(1);
            out.push(profile);
            out.push(compat);
            out.push(level);
            out.push(0xFF);
            out.push(0xE1);
            out.extend_from_slice(&(self.sps.len() as u16).to_be_bytes());
            out.extend_from_slice(&self.sps);
            out.push(1);
            out.extend_from_slice(&(self.pps.len() as u16).to_be_bytes());
            out.extend_from_slice(&self.pps);
            return out;
        }
        vec![1, 0x4D, 0x40, 0x2A, 0xFF, 0xE1, 0, 0, 1, 0, 0]
    }

    fn drain_available(&mut self) -> Result<Vec<EncodedVideoPacket>, String> {
        let mut packets = Vec::new();
        let dur_90k = 90_000 / self.fps.max(1);
        let stream_info = unsafe { self.mft.GetOutputStreamInfo(0).ok() };
        let mft_provides = stream_info
            .map(|si| {
                let flags = si.dwFlags;
                (flags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32)) != 0
            })
            .unwrap_or(false);
        let buf_cap = stream_info
            .map(|si| si.cbSize as usize)
            .unwrap_or(0)
            .max(((self.width as usize * self.height as usize * 3) / 2).max(262_144));

        loop {
            unsafe {
                let sample = if mft_provides {
                    None
                } else {
                    Some(make_empty_sample(buf_cap)?)
                };
                let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: std::mem::ManuallyDrop::new(sample),
                    dwStatus: 0,
                    pEvents: std::mem::ManuallyDrop::new(None),
                }];
                let mut status: u32 = 0;
                let hr = self.mft.ProcessOutput(0, &mut out_buf, &mut status);
                let taken_sample = std::mem::ManuallyDrop::take(&mut out_buf[0].pSample);
                let _ = std::mem::ManuallyDrop::take(&mut out_buf[0].pEvents);
                match hr {
                    Ok(()) => {
                        if let Some(s) = taken_sample {
                            let pts_100ns = s.GetSampleTime().unwrap_or(0).max(0) as u64;
                            let dts_90k = (pts_100ns * 9) / 1000;
                            let clean = s.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
                            let raw = read_sample_bytes(&s)?;
                            let (avcc, is_idr) = self.annexb_to_avcc(&raw);
                            if !avcc.is_empty() {
                                packets.push(EncodedVideoPacket {
                                    dts_90k,
                                    duration_90k: dur_90k,
                                    keyframe: clean || is_idr,
                                    avcc_data: avcc,
                                });
                            }
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        if let Ok(new_type) = self.mft.GetOutputAvailableType(0, 0) {
                            let _ = self.mft.SetOutputType(0, &new_type, 0);
                        }
                        continue;
                    }
                    Err(e) => return Err(format!("ProcessOutput video: {e}")),
                }
            }
        }
        Ok(packets)
    }

    fn annexb_to_avcc(&mut self, annexb: &[u8]) -> (Vec<u8>, bool) {
        let nals = split_annexb_nals(annexb);
        let mut out = Vec::with_capacity(annexb.len() + 16);
        let mut is_idr = false;
        for nal in nals {
            if nal.is_empty() {
                continue;
            }
            if self.codec == 0 {
                let ntype = nal[0] & 0x1F;
                if ntype == 7 && self.sps.is_empty() {
                    self.sps = nal.to_vec();
                    continue;
                }
                if ntype == 8 && self.pps.is_empty() {
                    self.pps = nal.to_vec();
                    continue;
                }
                if ntype == 5 {
                    is_idr = true;
                }
            } else if self.codec == 1 {
                let ntype = (nal[0] >> 1) & 0x3F;
                if ntype == 19 || ntype == 20 {
                    is_idr = true;
                }
            }
            out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            out.extend_from_slice(nal);
        }
        if out.is_empty() && !annexb.is_empty() {
            out.extend_from_slice(&(annexb.len() as u32).to_be_bytes());
            out.extend_from_slice(annexb);
        }
        (out, is_idr)
    }
}

pub struct EncodedAudioPacket {
    pub dts_48k: u64,
    pub duration_48k: u32,
    pub data: Vec<u8>,
}

pub struct AacEncoder {
    mft: IMFTransform,
    samples_pushed: u64,
    samples_emitted: u64,
}

impl AacEncoder {
    pub fn open(bitrate_bps: u32) -> Result<Self, String> {
        ensure_mf()?;
        let mft = activate_mft(MFT_CATEGORY_AUDIO_ENCODER, MFMediaType_Audio, MFAudioFormat_AAC)?;
        unsafe {
            let in_type = MFCreateMediaType().map_err(|e| e.to_string())?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| e.to_string())?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(|e| e.to_string())?;
            in_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(|e| e.to_string())?;
            in_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000).map_err(|e| e.to_string())?;
            in_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(|e| e.to_string())?;
            mft.SetInputType(0, &in_type, 0).map_err(|e| format!("SetInputType aac: {e}"))?;

            let out_type = MFCreateMediaType().map_err(|e| e.to_string())?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| e.to_string())?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, (bitrate_bps / 8).clamp(12_000, 24_000)).map_err(|e| e.to_string())?;
            out_type.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0).map_err(|e| e.to_string())?;
            mft.SetOutputType(0, &out_type, 0).map_err(|e| format!("SetOutputType aac: {e}"))?;

            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
            let _ = mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        }
        Ok(Self {
            mft,
            samples_pushed: 0,
            samples_emitted: 0,
        })
    }

    pub fn encode_pcm_i16(&mut self, pcm_stereo: &[i16]) -> Result<Vec<EncodedAudioPacket>, String> {
        let frames = (pcm_stereo.len() / 2) as u64;
        let bytes = unsafe {
            std::slice::from_raw_parts(pcm_stereo.as_ptr() as *const u8, pcm_stereo.len() * 2)
        };
        let pts_100ns = ((self.samples_pushed * 10_000_000) / 48_000) as i64;
        let dur_100ns = ((frames * 10_000_000) / 48_000) as i64;
        self.samples_pushed += frames;

        unsafe {
            let sample = make_sample(bytes, pts_100ns, dur_100ns)?;
            self.mft
                .ProcessInput(0, &sample, 0)
                .map_err(|e| format!("ProcessInput aac: {e}"))?;
        }
        self.drain_available()
    }

    pub fn flush(&mut self) -> Result<Vec<EncodedAudioPacket>, String> {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        self.drain_available()
    }

    fn drain_available(&mut self) -> Result<Vec<EncodedAudioPacket>, String> {
        let mut out = Vec::new();
        loop {
            unsafe {
                let sample = make_empty_sample(16_384)?;
                let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: std::mem::ManuallyDrop::new(Some(sample)),
                    dwStatus: 0,
                    pEvents: std::mem::ManuallyDrop::new(None),
                }];
                let mut status: u32 = 0;
                let hr = self.mft.ProcessOutput(0, &mut out_buf, &mut status);
                let taken_sample = std::mem::ManuallyDrop::take(&mut out_buf[0].pSample);
                let _ = std::mem::ManuallyDrop::take(&mut out_buf[0].pEvents);
                match hr {
                    Ok(()) => {
                        if let Some(s) = taken_sample {
                            let raw = read_sample_bytes(&s)?;
                            if !raw.is_empty() {
                                let dts = self.samples_emitted;
                                self.samples_emitted += 1024;
                                out.push(EncodedAudioPacket {
                                    dts_48k: dts,
                                    duration_48k: 1024,
                                    data: raw,
                                });
                            }
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => continue,
                    Err(e) => return Err(format!("ProcessOutput aac: {e}")),
                }
            }
        }
        Ok(out)
    }
}

fn activate_mft(category: GUID, major: GUID, subtype: GUID) -> Result<IMFTransform, String> {
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: major,
        guidSubtype: subtype,
    };
    unsafe {
        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count: u32 = 0;
        MFTEnumEx(
            category,
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&out_info),
            &mut ptr,
            &mut count,
        )
        .map_err(|e| format!("MFTEnumEx failed: {e}"))?;
        if ptr.is_null() || count == 0 {
            return Err("no matching Media Foundation encoder found".to_string());
        }
        let slice = std::slice::from_raw_parts_mut(ptr, count as usize);
        let first = slice[0].take();
        for item in slice.iter_mut() {
            drop(item.take());
        }
        CoTaskMemFree(Some(ptr as *const _));
        let activate = first.ok_or_else(|| "empty MFT activate slot".to_string())?;
        activate
            .ActivateObject::<IMFTransform>()
            .map_err(|e| format!("ActivateObject failed: {e}"))
    }
}

unsafe fn make_sample(data: &[u8], pts_100ns: i64, dur_100ns: i64) -> Result<IMFSample, String> {
    unsafe {
        let sample = MFCreateSample().map_err(|e| e.to_string())?;
        let buf = MFCreateMemoryBuffer(data.len() as u32).map_err(|e| e.to_string())?;
        let mut ptr = std::ptr::null_mut();
        buf.Lock(&mut ptr, None, None).map_err(|e| e.to_string())?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        buf.Unlock().map_err(|e| e.to_string())?;
        buf.SetCurrentLength(data.len() as u32).map_err(|e| e.to_string())?;
        sample.AddBuffer(&buf).map_err(|e| e.to_string())?;
        sample.SetSampleTime(pts_100ns).map_err(|e| e.to_string())?;
        sample.SetSampleDuration(dur_100ns).map_err(|e| e.to_string())?;
        Ok(sample)
    }
}

unsafe fn make_empty_sample(cap: usize) -> Result<IMFSample, String> {
    unsafe {
        let sample = MFCreateSample().map_err(|e| e.to_string())?;
        let buf = MFCreateMemoryBuffer(cap as u32).map_err(|e| e.to_string())?;
        sample.AddBuffer(&buf).map_err(|e| e.to_string())?;
        Ok(sample)
    }
}

unsafe fn read_sample_bytes(sample: &IMFSample) -> Result<Vec<u8>, String> {
    unsafe {
        let buf = sample.ConvertToContiguousBuffer().map_err(|e| e.to_string())?;
        let mut ptr = std::ptr::null_mut();
        let mut len: u32 = 0;
        buf.Lock(&mut ptr, None, Some(&mut len)).map_err(|e| e.to_string())?;
        let vec = std::slice::from_raw_parts(ptr, len as usize).to_vec();
        buf.Unlock().map_err(|e| e.to_string())?;
        Ok(vec)
    }
}

pub fn split_annexb_nals(data: &[u8]) -> Vec<&[u8]> {
    let mut nals = Vec::new();
    let mut i = 0;
    let mut start: Option<usize> = None;
    while i + 2 < data.len() {
        let sc_len = if i + 3 < data.len() && data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 0 && data[i + 3] == 1 {
            4
        } else if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            3
        } else {
            0
        };
        if sc_len > 0 {
            if let Some(s) = start {
                if s < i {
                    nals.push(&data[s..i]);
                }
            }
            i += sc_len;
            start = Some(i);
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        if s < data.len() {
            nals.push(&data[s..]);
        }
    }
    nals
}
