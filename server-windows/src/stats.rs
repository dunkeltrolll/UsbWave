use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

pub struct SharedStats {
    pub client_connected: AtomicBool,
    pub streaming_active: AtomicBool,

    pub packets_per_sec: AtomicU32,
    pub total_packets_sent: AtomicU64,
    pub pc_drops: AtomicU64,
    pub pc_queue_packets: AtomicU32,
    pub capture_latency_us: AtomicU32,

    /// PC capture & send inter-arrival diagnostics
    pub pc_cap_max_gap_us: AtomicU32,
    pub pc_tx_ia_max_us: AtomicU32,
    pub pc_tx_ia_p99_us: AtomicU32,
    pub pc_tx_write_max_us: AtomicU32,
    pub pc_tx_ia_hist: [AtomicU32; 5],
    pub pc_spikes_over_30ms: AtomicU32,
    pub mmcss_active: AtomicBool,
    pub adb_poll_active: AtomicBool,
    pub gui_repaint_active: AtomicBool,

    /// Control state from GUI
    pub desired_target_ms: AtomicU32,
    pub target_version: AtomicU32,
    pub auto_adapt_enabled: AtomicBool,
    pub auto_adapt_version: AtomicU32,
    pub gain_pct: AtomicU32,
    pub silence_power_save: AtomicBool,
    pub capture_device_version: AtomicU32,
    pub capture_device_name: Mutex<Option<String>>,
    pub audio_level_pct: AtomicU32,
    pub in_silence_sleep: AtomicBool,

    /// Telemetry reported by Android client (STS3)
    pub phone_buffer_us: AtomicU32,
    pub phone_target_us: AtomicU32,
    pub phone_output_latency_us: AtomicU32,
    pub phone_underruns: AtomicU64,
    pub phone_drops: AtomicU64,
    pub phone_seq_lost: AtomicU64,
    pub phone_seq_ooo: AtomicU64,
    pub phone_ia_max_us: AtomicU32,
    pub phone_ia_p99_us: AtomicU32,
    pub phone_ia_hist: [AtomicU32; 5],
    pub phone_oboe_burst_frames: AtomicU32,
    pub phone_oboe_flags: AtomicU32,
}

impl SharedStats {
    pub fn new(initial_target_ms: u16, auto_adapt: bool) -> Self {
        Self {
            client_connected: AtomicBool::new(false),
            streaming_active: AtomicBool::new(false),
            packets_per_sec: AtomicU32::new(0),
            total_packets_sent: AtomicU64::new(0),
            pc_drops: AtomicU64::new(0),
            pc_queue_packets: AtomicU32::new(0),
            capture_latency_us: AtomicU32::new(3_000),
            pc_cap_max_gap_us: AtomicU32::new(0),
            pc_tx_ia_max_us: AtomicU32::new(0),
            pc_tx_ia_p99_us: AtomicU32::new(0),
            pc_tx_write_max_us: AtomicU32::new(0),
            pc_tx_ia_hist: [
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
            ],
            pc_spikes_over_30ms: AtomicU32::new(0),
            mmcss_active: AtomicBool::new(false),
            adb_poll_active: AtomicBool::new(false),
            gui_repaint_active: AtomicBool::new(false),
            desired_target_ms: AtomicU32::new(initial_target_ms as u32),
            target_version: AtomicU32::new(0),
            auto_adapt_enabled: AtomicBool::new(auto_adapt),
            auto_adapt_version: AtomicU32::new(0),
            gain_pct: AtomicU32::new(100),
            silence_power_save: AtomicBool::new(true),
            capture_device_version: AtomicU32::new(0),
            capture_device_name: Mutex::new(None),
            audio_level_pct: AtomicU32::new(0),
            in_silence_sleep: AtomicBool::new(false),
            phone_buffer_us: AtomicU32::new(0),
            phone_target_us: AtomicU32::new((initial_target_ms as u32) * 1000),
            phone_output_latency_us: AtomicU32::new(0),
            phone_underruns: AtomicU64::new(0),
            phone_drops: AtomicU64::new(0),
            phone_seq_lost: AtomicU64::new(0),
            phone_seq_ooo: AtomicU64::new(0),
            phone_ia_max_us: AtomicU32::new(0),
            phone_ia_p99_us: AtomicU32::new(0),
            phone_ia_hist: [
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
                AtomicU32::new(0),
            ],
            phone_oboe_burst_frames: AtomicU32::new(0),
            phone_oboe_flags: AtomicU32::new(0),
        }
    }

    pub fn set_desired_target_ms(&self, ms: u16) {
        self.desired_target_ms.store(ms as u32, Ordering::Relaxed);
        self.target_version.fetch_add(1, Ordering::Release);
    }

    pub fn set_auto_adapt(&self, enabled: bool) {
        self.auto_adapt_enabled.store(enabled, Ordering::Relaxed);
        self.auto_adapt_version.fetch_add(1, Ordering::Release);
    }

    pub fn set_capture_device(&self, name: Option<String>) {
        if let Ok(mut guard) = self.capture_device_name.lock() {
            *guard = name;
        }
        self.capture_device_version.fetch_add(1, Ordering::Release);
    }

    pub fn reset_session(&self) {
        self.packets_per_sec.store(0, Ordering::Relaxed);
        self.total_packets_sent.store(0, Ordering::Relaxed);
        self.pc_drops.store(0, Ordering::Relaxed);
        self.pc_queue_packets.store(0, Ordering::Relaxed);
        self.pc_cap_max_gap_us.store(0, Ordering::Relaxed);
        self.pc_tx_ia_max_us.store(0, Ordering::Relaxed);
        self.pc_tx_ia_p99_us.store(0, Ordering::Relaxed);
        self.pc_tx_write_max_us.store(0, Ordering::Relaxed);
        for h in &self.pc_tx_ia_hist {
            h.store(0, Ordering::Relaxed);
        }
        self.pc_spikes_over_30ms.store(0, Ordering::Relaxed);
        self.phone_buffer_us.store(0, Ordering::Relaxed);
        self.phone_target_us.store(
            self.desired_target_ms.load(Ordering::Relaxed) * 1000,
            Ordering::Relaxed,
        );
        self.phone_output_latency_us.store(0, Ordering::Relaxed);
        self.phone_underruns.store(0, Ordering::Relaxed);
        self.phone_drops.store(0, Ordering::Relaxed);
        self.phone_seq_lost.store(0, Ordering::Relaxed);
        self.phone_seq_ooo.store(0, Ordering::Relaxed);
        self.phone_ia_max_us.store(0, Ordering::Relaxed);
        self.phone_ia_p99_us.store(0, Ordering::Relaxed);
        for h in &self.phone_ia_hist {
            h.store(0, Ordering::Relaxed);
        }
        self.phone_oboe_burst_frames.store(0, Ordering::Relaxed);
        self.phone_oboe_flags.store(0, Ordering::Relaxed);
        self.audio_level_pct.store(0, Ordering::Relaxed);
        self.in_silence_sleep.store(false, Ordering::Relaxed);
    }

    pub fn estimated_e2e_latency_ms(&self) -> f32 {
        let capture_ms = self.capture_latency_us.load(Ordering::Relaxed) as f32 / 1000.0;
        let pc_queue_ms = self.pc_queue_packets.load(Ordering::Relaxed) as f32 * 2.5;
        let usb_tcp_ms = 1.0_f32;
        let phone_buf_ms = self.phone_buffer_us.load(Ordering::Relaxed) as f32 / 1000.0;
        let phone_out_ms = self.phone_output_latency_us.load(Ordering::Relaxed) as f32 / 1000.0;
        capture_ms + pc_queue_ms + usb_tcp_ms + phone_buf_ms + phone_out_ms
    }
}
