use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rubato::{FastFixedIn, PolynomialDegree, Resampler};
use wasapi::{DeviceCollection, Direction, SampleType, ShareMode};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
};

use crate::diag_log;
use crate::protocol::{
    PACKET_FRAMES, PACKET_HEADER_BYTES, PACKET_PAYLOAD_BYTES, PACKET_WIRE_BYTES, SAMPLE_RATE,
};
use crate::ring_queue::PacketQueue;
use crate::stats::SharedStats;

pub struct AudioCaptureHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<thread::JoinHandle<()>>,
}

/// Lists friendly names of all active Windows render (output) audio endpoints for WASAPI loopback.
pub fn list_render_devices() -> Vec<String> {
    let mut names = Vec::new();
    let _ = wasapi::initialize_mta();
    if let Ok(coll) = DeviceCollection::new(&Direction::Render) {
        if let Ok(count) = coll.get_nbr_devices() {
            for i in 0..count {
                if let Ok(dev) = coll.get_device_at_index(i) {
                    if let Ok(name) = dev.get_friendlyname() {
                        if !name.is_empty() && !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
            }
        }
    }
    names
}

fn open_capture_device(preferred_name: Option<&str>) -> Result<wasapi::Device, Box<dyn std::error::Error>> {
    if let Some(target) = preferred_name {
        if let Ok(coll) = DeviceCollection::new(&Direction::Render) {
            if let Ok(count) = coll.get_nbr_devices() {
                for i in 0..count {
                    if let Ok(dev) = coll.get_device_at_index(i) {
                        if let Ok(name) = dev.get_friendlyname() {
                            if name == target {
                                return Ok(dev);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(wasapi::get_default_device(&Direction::Render)?)
}

impl AudioCaptureHandle {
    pub fn start(queue: Arc<PacketQueue>, stats: Arc<SharedStats>) -> Result<Self, String> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = stop_flag.clone();

        let join_handle = thread::Builder::new()
            .name("wasapi-capture".to_string())
            .spawn(move || {
                capture_thread_main(queue, stats, stop_clone);
            })
            .map_err(|e| format!("Falha ao iniciar thread de áudio: {e}"))?;

        Ok(Self {
            stop_flag,
            join_handle: Some(join_handle),
        })
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for AudioCaptureHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

struct TimerPeriodGuard;
impl TimerPeriodGuard {
    fn new() -> Self {
        unsafe {
            timeBeginPeriod(1);
        }
        Self
    }
}
impl Drop for TimerPeriodGuard {
    fn drop(&mut self) {
        unsafe {
            timeEndPeriod(1);
        }
    }
}

struct MmcssGuard(HANDLE);
impl MmcssGuard {
    fn pro_audio() -> Self {
        let mut task_index: u32 = 0;
        let name: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
        let handle = unsafe { AvSetMmThreadCharacteristicsW(name.as_ptr(), &mut task_index) };
        Self(handle)
    }

    fn is_active(&self) -> bool {
        !self.0.is_null()
    }
}
impl Drop for MmcssGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                AvRevertMmThreadCharacteristics(self.0);
            }
        }
    }
}

fn capture_thread_main(
    queue: Arc<PacketQueue>,
    stats: Arc<SharedStats>,
    stop_flag: Arc<AtomicBool>,
) {
    let _timer_guard = TimerPeriodGuard::new();
    let mmcss_guard = MmcssGuard::pro_audio();
    let prio = diag_log::set_current_thread_time_critical();
    let mmcss_ok = mmcss_guard.is_active();
    stats.mmcss_active.store(mmcss_ok, Ordering::Relaxed);
    diag_log::log_diag(format!(
        "WASAPI_THREAD_INIT mmcss_pro_audio={mmcss_ok} win32_prio={prio}"
    ));

    if wasapi::initialize_mta().is_err() {
        diag_log::log_spike("WASAPI_ERR initialize_mta failed".to_string());
        return;
    }

    stats.streaming_active.store(true, Ordering::SeqCst);

    while !stop_flag.load(Ordering::Relaxed) {
        if let Err(err) = run_wasapi_session(&queue, &stats, &stop_flag) {
            if !stop_flag.load(Ordering::Relaxed) {
                diag_log::log_spike(format!(
                    "WASAPI_SESSION_RESTART err='{err}' adb_poll={} gui_repaint={}",
                    stats.adb_poll_active.load(Ordering::Relaxed),
                    stats.gui_repaint_active.load(Ordering::Relaxed),
                ));
                // Fast 20 ms retry instead of 300 ms stall on transient device/volume change
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    stats.streaming_active.store(false, Ordering::SeqCst);
    stats.mmcss_active.store(false, Ordering::Relaxed);
}

fn run_wasapi_session(
    queue: &Arc<PacketQueue>,
    stats: &Arc<SharedStats>,
    stop_flag: &Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let dev_ver = stats.capture_device_version.load(Ordering::Acquire);
    let preferred = stats
        .capture_device_name
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let follow_default = preferred.is_none();
    let device = open_capture_device(preferred.as_deref())?;
    let active_device_id = device.get_id().unwrap_or_default();
    let mut audio_client = device.get_iaudioclient()?;
    let mix_format = audio_client.get_mixformat()?;

    let mix_rate = mix_format.get_samplespersec();
    let mix_channels = mix_format.get_nchannels() as usize;
    let block_align = mix_format.get_blockalign() as usize;
    let sample_type = mix_format.get_subformat()?;
    let bits_per_sample = mix_format.get_bitspersample();

    let (def_period, min_period) = audio_client.get_periods()?;
    let active_period_hns = if min_period > 0 { min_period } else { def_period.max(100_000) };
    // Shared-mode internal ring capacity (2x default period) prevents WASAPI internal drops
    // while draining immediately at 1 ms cadence for minimum capture latency.
    let buffer_hns = (def_period.max(100_000)) * 2;
    let period_us = ((active_period_hns / 10).max(2_000).min(20_000)) as u32;
    stats.capture_latency_us.store(period_us, Ordering::Relaxed);

    // Event-driven shared loopback; wait_for_event(1) provides automatic 1 ms polling fallback
    audio_client.initialize_client(
        &mix_format,
        buffer_hns,
        &Direction::Capture,
        &ShareMode::Shared,
        false,
    )?;

    let event_handle = audio_client.set_get_eventhandle().ok();

    let capture_client = audio_client.get_audiocaptureclient()?;
    audio_client.start_stream()?;

    // Prepare optional low-latency resampler if Windows mix rate != 48000 Hz
    let resample_chunk_in: usize = 128;
    let mut resampler = if mix_rate != SAMPLE_RATE {
        let ratio = SAMPLE_RATE as f64 / mix_rate as f64;
        Some(FastFixedIn::<f32>::new(
            ratio,
            1.1,
            PolynomialDegree::Cubic,
            resample_chunk_in,
            2,
        )?)
    } else {
        None
    };

    let mut raw_buf: VecDeque<u8> = VecDeque::with_capacity(block_align * 2048);
    let mut rs_in_l: Vec<f32> = Vec::with_capacity(resample_chunk_in * 2);
    let mut rs_in_r: Vec<f32> = Vec::with_capacity(resample_chunk_in * 2);

    // Interleaved stereo f32 accumulator at 48 kHz (2 floats per frame)
    let mut out_stereo_f32: Vec<f32> = Vec::with_capacity(PACKET_FRAMES * 8);

    // Detect if event-driven loopback stops firing events while audio is present
    let mut last_packet_time = Instant::now();
    let mut last_device_check = Instant::now();
    let mut last_nonzero_audio = Instant::now();
    let mut last_keepalive_emit = Instant::now();
    let mut vu_smooth: f32 = 0.0;
    let mut seq_num: u32 = 0;
    let mut last_cap_emit: Option<Instant> = None;

    while !stop_flag.load(Ordering::Relaxed) {
        // Hot-swap if user changed capture device in GUI
        if stats.capture_device_version.load(Ordering::Acquire) != dev_ver {
            diag_log::log_flow_async("[AUDIO] Troca manual de dispositivo de captura — reiniciando WASAPI.".to_string());
            break;
        }
        // Hot-swap if Windows default output device changed (checked once per second, zero audio-path cost)
        if follow_default && last_device_check.elapsed() >= Duration::from_secs(1) {
            last_device_check = Instant::now();
            if let Ok(def) = wasapi::get_default_device(&Direction::Render) {
                if let Ok(def_id) = def.get_id() {
                    if !active_device_id.is_empty() && def_id != active_device_id {
                        diag_log::log_flow_async("[AUDIO] Dispositivo padrão do Windows mudou — hot-swap WASAPI.".to_string());
                        break;
                    }
                }
            }
        }

        if let Some(ref ev) = event_handle {
            // Short 1 ms timeout with timeBeginPeriod(1) for lowest capture latency
            let _ = ev.wait_for_event(1);
        } else {
            thread::sleep(Duration::from_millis(1));
        }

        // Drain all currently available WASAPI packets
        loop {
            let next_frames = match capture_client.get_next_nbr_frames()? {
                Some(n) if n > 0 => n,
                _ => break,
            };

            raw_buf.clear();
            let buffer_flags = capture_client.read_from_device_to_deque(&mut raw_buf)?;

            last_packet_time = Instant::now();

            // If we have no connected client, drain WASAPI without queuing work
            if !stats.client_connected.load(Ordering::Relaxed) {
                rs_in_l.clear();
                rs_in_r.clear();
                out_stereo_f32.clear();
                continue;
            }

            // If loopback delivered a huge burst (> 25 ms), skip old frames to keep latency low
            let max_burst_frames = (mix_rate as usize / 40).max(480);
            if next_frames as usize > max_burst_frames {
                raw_buf.clear();
                continue;
            }

            let raw_slice = raw_buf.make_contiguous();
            let is_silent = buffer_flags.silent;

            extract_stereo_f32(
                raw_slice,
                mix_channels,
                block_align,
                sample_type,
                bits_per_sample,
                is_silent,
                &mut rs_in_l,
                &mut rs_in_r,
            );

            if let Some(ref mut rs) = resampler {
                while rs_in_l.len() >= resample_chunk_in {
                    let chunk_l: Vec<f32> = rs_in_l.drain(..resample_chunk_in).collect();
                    let chunk_r: Vec<f32> = rs_in_r.drain(..resample_chunk_in).collect();
                    let waves_in = [chunk_l, chunk_r];
                    if let Ok(waves_out) = rs.process(&waves_in, None) {
                        let out_l = &waves_out[0];
                        let out_r = &waves_out[1];
                        let n = out_l.len().min(out_r.len());
                        for i in 0..n {
                            out_stereo_f32.push(out_l[i]);
                            out_stereo_f32.push(out_r[i]);
                        }
                    }
                }
            } else {
                let n = rs_in_l.len().min(rs_in_r.len());
                for i in 0..n {
                    out_stereo_f32.push(rs_in_l[i]);
                    out_stereo_f32.push(rs_in_r[i]);
                }
                rs_in_l.clear();
                rs_in_r.clear();
            }

            // Emit exact 2.5 ms packets: [u16 len][u32 seq][u64 pc_send_us (filled in network.rs)][PCM s16le]
            let samples_per_packet = PACKET_FRAMES * 2;
            let gain = (stats.gain_pct.load(Ordering::Relaxed).min(150) as f32) / 100.0;
            let power_save = stats.silence_power_save.load(Ordering::Relaxed);
            while out_stereo_f32.len() >= samples_per_packet {
                let mut peak: f32 = 0.0;
                for &s in &out_stereo_f32[..samples_per_packet] {
                    let a = s.abs();
                    if a > peak {
                        peak = a;
                    }
                }
                let scaled_peak = (peak * gain).min(1.0);
                // Smooth VU meter (fast attack, gentle decay)
                vu_smooth = if scaled_peak > vu_smooth {
                    scaled_peak
                } else {
                    vu_smooth * 0.88 + scaled_peak * 0.12
                };
                stats
                    .audio_level_pct
                    .store((vu_smooth * 100.0).round() as u32, Ordering::Relaxed);

                let audible = !is_silent && peak > 0.0003;
                if audible {
                    last_nonzero_audio = Instant::now();
                }
                let sleeping = power_save && last_nonzero_audio.elapsed() >= Duration::from_secs(3);
                stats.in_silence_sleep.store(sleeping, Ordering::Relaxed);

                if sleeping && last_keepalive_emit.elapsed() < Duration::from_millis(500) {
                    out_stereo_f32.drain(..samples_per_packet);
                    last_cap_emit = None;
                    continue;
                }
                if sleeping {
                    last_keepalive_emit = Instant::now();
                }

                let mut pkt = [0u8; PACKET_WIRE_BYTES];
                pkt[0..2].copy_from_slice(&(PACKET_PAYLOAD_BYTES as u16).to_le_bytes());
                pkt[2..6].copy_from_slice(&seq_num.to_le_bytes());
                seq_num = seq_num.wrapping_add(1);

                let pcm_offset = 2 + PACKET_HEADER_BYTES;
                for (i, &sample) in out_stereo_f32[..samples_per_packet].iter().enumerate() {
                    let g_sample = sample * gain;
                    // Gentle soft-clip only above 1.0 when gain > 100%
                    let clamped = if g_sample.abs() > 1.0 {
                        g_sample.tanh()
                    } else {
                        g_sample
                    };
                    let s16 = (clamped.clamp(-1.0, 1.0) * 32767.0) as i16;
                    let bytes = s16.to_le_bytes();
                    pkt[pcm_offset + i * 2] = bytes[0];
                    pkt[pcm_offset + i * 2 + 1] = bytes[1];
                }
                out_stereo_f32.drain(..samples_per_packet);

                let now = Instant::now();
                if let Some(prev) = last_cap_emit {
                    let gap_us = now.duration_since(prev).as_micros().min(u32::MAX as u128) as u32;
                    let cur_max = stats.pc_cap_max_gap_us.load(Ordering::Relaxed);
                    if gap_us > cur_max {
                        stats.pc_cap_max_gap_us.store(gap_us, Ordering::Relaxed);
                    }
                    if gap_us > 30_000 {
                        stats.pc_spikes_over_30ms.fetch_add(1, Ordering::Relaxed);
                        diag_log::log_spike(format!(
                            "CAP_SPIKE gap={:.1}ms silent={} mmcss={} adb_poll={} gui_repaint={}",
                            gap_us as f32 / 1000.0,
                            is_silent,
                            stats.mmcss_active.load(Ordering::Relaxed),
                            stats.adb_poll_active.load(Ordering::Relaxed),
                            stats.gui_repaint_active.load(Ordering::Relaxed),
                        ));
                    }
                }
                last_cap_emit = Some(now);

                let (dropped, qlen) = queue.push_drop_oldest(pkt);
                stats.pc_queue_packets.store(qlen as u32, Ordering::Relaxed);
                if dropped {
                    stats.pc_drops.fetch_add(1, Ordering::Relaxed);
                }
            }
        }

        // If Windows loopback delivers nothing during silence, keep buffers clean
        // so when audio resumes there is zero accumulated delay.
        if last_packet_time.elapsed() > Duration::from_millis(40) {
            rs_in_l.clear();
            rs_in_r.clear();
            out_stereo_f32.clear();
            stats.audio_level_pct.store(0, Ordering::Relaxed);
        }
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn extract_stereo_f32(
    raw: &[u8],
    channels: usize,
    block_align: usize,
    sample_type: SampleType,
    bits_per_sample: u16,
    is_silent: bool,
    out_l: &mut Vec<f32>,
    out_r: &mut Vec<f32>,
) {
    if block_align == 0 || channels == 0 {
        return;
    }
    let frame_count = raw.len() / block_align;
    if is_silent {
        out_l.resize(out_l.len() + frame_count, 0.0);
        out_r.resize(out_r.len() + frame_count, 0.0);
        return;
    }

    let bytes_per_sample = (bits_per_sample / 8) as usize;
    for f in 0..frame_count {
        let base = f * block_align;
        let l = read_sample_f32(raw, base, sample_type, bytes_per_sample);
        let r = if channels >= 2 {
            read_sample_f32(raw, base + bytes_per_sample, sample_type, bytes_per_sample)
        } else {
            l
        };
        out_l.push(l);
        out_r.push(r);
    }
}

#[inline]
fn read_sample_f32(
    raw: &[u8],
    offset: usize,
    sample_type: SampleType,
    bytes_per_sample: usize,
) -> f32 {
    if offset + bytes_per_sample > raw.len() {
        return 0.0;
    }
    match (sample_type, bytes_per_sample) {
        (SampleType::Float, 4) => f32::from_le_bytes([
            raw[offset],
            raw[offset + 1],
            raw[offset + 2],
            raw[offset + 3],
        ]),
        (SampleType::Int, 2) => {
            let v = i16::from_le_bytes([raw[offset], raw[offset + 1]]);
            v as f32 / 32768.0
        }
        (SampleType::Int, 3) => {
            let b0 = raw[offset] as i32;
            let b1 = (raw[offset + 1] as i32) << 8;
            let b2 = (raw[offset + 2] as i8 as i32) << 16;
            (b0 | b1 | b2) as f32 / 8_388_608.0
        }
        (SampleType::Int, 4) => {
            let v = i32::from_le_bytes([
                raw[offset],
                raw[offset + 1],
                raw[offset + 2],
                raw[offset + 3],
            ]);
            v as f32 / 2_147_483_648.0
        }
        _ => 0.0,
    }
}
