pub const DEFAULT_PORT: u16 = 50505;
pub const DEFAULT_TARGET_BUFFER_MS: u16 = 20;
pub const MIN_TARGET_BUFFER_MS: u16 = 6;
pub const MAX_TARGET_BUFFER_MS: u16 = 60;

pub const HANDSHAKE_MAGIC: [u8; 4] = *b"ASL2";
pub const STATUS_MAGIC: [u8; 4] = *b"STS4";

pub const CONTROL_PACKET_SENTINEL: u16 = 0xFFFF;
pub const CONTROL_CMD_SET_TARGET_MS: u8 = 0x01;
pub const CONTROL_CMD_SET_AUTO_ADAPT: u8 = 0x02;
pub const CONTROL_PACKET_BYTES: usize = 5;

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;
pub const BITS_PER_SAMPLE: u16 = 16;

/// 2.5 ms at 48 kHz = 120 frames (400 pkt/s)
pub const PACKET_FRAMES: usize = 120;
/// 120 frames * 2 channels * 2 bytes (s16le) = 480 bytes
pub const PACKET_PCM_BYTES: usize = PACKET_FRAMES * (CHANNELS as usize) * 2;
/// Per-packet diagnostic header: u32 seq (4B) + u64 pc_send_us (8B) = 12 bytes
pub const PACKET_HEADER_BYTES: usize = 12;
/// Payload length field value = 12 + 480 = 492 bytes
pub const PACKET_PAYLOAD_BYTES: usize = PACKET_HEADER_BYTES + PACKET_PCM_BYTES;
/// 2-byte length prefix + 492-byte payload = 494 bytes
pub const PACKET_WIRE_BYTES: usize = 2 + PACKET_PAYLOAD_BYTES;

pub const HANDSHAKE_BYTES: usize = 12;
pub const STATUS_PACKET_BYTES: usize = 84;

pub fn build_handshake() -> [u8; HANDSHAKE_BYTES] {
    let mut buf = [0u8; HANDSHAKE_BYTES];
    buf[0..4].copy_from_slice(&HANDSHAKE_MAGIC);
    buf[4..8].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf[8..10].copy_from_slice(&CHANNELS.to_le_bytes());
    buf[10..12].copy_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    buf
}

pub fn build_set_target_buffer_packet(target_ms: u16) -> [u8; CONTROL_PACKET_BYTES] {
    let clamped = target_ms.clamp(MIN_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS);
    let mut buf = [0u8; CONTROL_PACKET_BYTES];
    buf[0..2].copy_from_slice(&CONTROL_PACKET_SENTINEL.to_le_bytes());
    buf[2] = CONTROL_CMD_SET_TARGET_MS;
    buf[3..5].copy_from_slice(&clamped.to_le_bytes());
    buf
}

pub fn build_set_auto_adapt_packet(enabled: bool) -> [u8; CONTROL_PACKET_BYTES] {
    let mut buf = [0u8; CONTROL_PACKET_BYTES];
    buf[0..2].copy_from_slice(&CONTROL_PACKET_SENTINEL.to_le_bytes());
    buf[2] = CONTROL_CMD_SET_AUTO_ADAPT;
    let val: u16 = if enabled { 1 } else { 0 };
    buf[3..5].copy_from_slice(&val.to_le_bytes());
    buf
}

pub fn build_udp_hello(target_ms: u16, auto_adapt: bool) -> [u8; 16] {
    let mut buf = [0u8; 16];
    buf[0..4].copy_from_slice(b"ASH1");
    buf[4..8].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf[8..10].copy_from_slice(&CHANNELS.to_le_bytes());
    buf[10..12].copy_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    buf[12..14].copy_from_slice(&target_ms.clamp(MIN_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS).to_le_bytes());
    let flags: u16 = if auto_adapt { 1 } else { 0 };
    buf[14..16].copy_from_slice(&flags.to_le_bytes());
    buf
}

pub fn build_udp_control(cmd: u8, val: u16) -> [u8; 8] {
    let mut buf = [0u8; 8];
    buf[0..4].copy_from_slice(b"ASC1");
    buf[4] = cmd;
    buf[5] = 0;
    buf[6..8].copy_from_slice(&val.to_le_bytes());
    buf
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ClientStatusPacket {
    pub buffer_fill_us: u32,
    pub output_latency_us: u32,
    pub target_buffer_us: u32,
    pub underruns: u64,
    pub drops: u64,
    pub seq_lost: u64,
    pub seq_ooo: u64,
    pub ia_max_us: u32,
    pub ia_p99_us: u32,
    pub ia_hist: [u32; 5],
    pub oboe_burst_frames: u32,
    pub oboe_flags: u32,
}

impl ClientStatusPacket {
    pub fn parse(buf: &[u8; STATUS_PACKET_BYTES]) -> Option<Self> {
        if buf[0..4] != STATUS_MAGIC {
            return None;
        }
        let u32_at = |o: usize| u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
        let u64_at = |o: usize| {
            u64::from_le_bytes([
                buf[o],
                buf[o + 1],
                buf[o + 2],
                buf[o + 3],
                buf[o + 4],
                buf[o + 5],
                buf[o + 6],
                buf[o + 7],
            ])
        };
        Some(Self {
            buffer_fill_us: u32_at(4),
            output_latency_us: u32_at(8),
            target_buffer_us: u32_at(12),
            underruns: u64_at(16),
            drops: u64_at(24),
            seq_lost: u64_at(32),
            seq_ooo: u64_at(40),
            ia_max_us: u32_at(48),
            ia_p99_us: u32_at(52),
            ia_hist: [
                u32_at(56),
                u32_at(60),
                u32_at(64),
                u32_at(68),
                u32_at(72),
            ],
            oboe_burst_frames: u32_at(76),
            oboe_flags: u32_at(80),
        })
    }
}
