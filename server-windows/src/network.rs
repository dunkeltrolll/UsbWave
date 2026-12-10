use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

use crate::diag_log;

use crate::protocol::{
    build_handshake, build_set_auto_adapt_packet, build_set_target_buffer_packet,
    build_udp_control, build_udp_hello, ClientStatusPacket, CONTROL_CMD_SET_AUTO_ADAPT,
    CONTROL_CMD_SET_TARGET_MS, PACKET_PAYLOAD_BYTES, STATUS_PACKET_BYTES,
};
use crate::ring_queue::PacketQueue;
use crate::stats::SharedStats;

pub struct NetworkServerHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl NetworkServerHandle {
    pub fn start(
        port: u16,
        queue: Arc<PacketQueue>,
        stats: Arc<SharedStats>,
    ) -> Result<Self, String> {
        let addr: SocketAddr = format!("127.0.0.1:{port}")
            .parse()
            .map_err(|e| format!("Porta inválida: {e}"))?;

        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))
            .map_err(|e| format!("Falha ao criar socket TCP: {e}"))?;
        let _ = socket.set_reuse_address(true);
        socket
            .bind(&addr.into())
            .map_err(|e| format!("Falha ao escutar em 127.0.0.1:{port}: {e}"))?;
        socket
            .listen(2)
            .map_err(|e| format!("Falha em listen(): {e}"))?;
        let listener: TcpListener = socket.into();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Falha em set_nonblocking: {e}"))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = stop_flag.clone();

        let join_handle = thread::Builder::new()
            .name("tcp-server".to_string())
            .spawn(move || {
                run_server_loop(listener, queue, stats, stop_clone);
            })
            .map_err(|e| format!("Falha ao iniciar thread TCP: {e}"))?;

        Ok(Self {
            stop_flag,
            join_handle: Some(join_handle),
        })
    }

    /// USB Tethering (RNDIS) mode: PC connects outbound TCP directly to phone's USB IP:port.
    pub fn start_tether_client(
        phone_ip: String,
        port: u16,
        queue: Arc<PacketQueue>,
        stats: Arc<SharedStats>,
    ) -> Result<Self, String> {
        let addr: SocketAddr = format!("{phone_ip}:{port}")
            .parse()
            .map_err(|e| format!("IP/porta inválido ({phone_ip}:{port}): {e}"))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = stop_flag.clone();

        let join_handle = thread::Builder::new()
            .name("tcp-tether-client".to_string())
            .spawn(move || {
                run_tether_client_loop(addr, queue, stats, stop_clone);
            })
            .map_err(|e| format!("Falha ao iniciar thread TCP tethering: {e}"))?;

        Ok(Self {
            stop_flag,
            join_handle: Some(join_handle),
        })
    }

    /// USB Tethering (RNDIS) UDP mode: sends unfragmented 5 ms / 2.5 ms datagrams directly to phone IP:port.
    pub fn start_tether_udp(
        phone_ip: String,
        port: u16,
        queue: Arc<PacketQueue>,
        stats: Arc<SharedStats>,
    ) -> Result<Self, String> {
        let addr: SocketAddr = format!("{phone_ip}:{port}")
            .parse()
            .map_err(|e| format!("IP/porta inválido ({phone_ip}:{port}): {e}"))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = stop_flag.clone();

        let join_handle = thread::Builder::new()
            .name("udp-tether-client".to_string())
            .spawn(move || {
                run_tether_udp_loop(addr, queue, stats, stop_clone);
            })
            .map_err(|e| format!("Falha ao iniciar thread UDP tethering: {e}"))?;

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

impl Drop for NetworkServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

struct PcInterArrival {
    ring: Vec<u32>,
    cursor: usize,
    max_us: u32,
    hist: [u32; 5],
}

impl PcInterArrival {
    fn new() -> Self {
        Self {
            ring: Vec::with_capacity(2000),
            cursor: 0,
            max_us: 0,
            hist: [0; 5],
        }
    }

    fn record(&mut self, delta_us: u32) {
        if delta_us > self.max_us {
            self.max_us = delta_us;
        }
        if self.ring.len() < 2000 {
            self.ring.push(delta_us);
        } else {
            self.ring[self.cursor] = delta_us;
            self.cursor = (self.cursor + 1) % 2000;
        }
        let bucket = if delta_us < 7_000 {
            0
        } else if delta_us < 15_000 {
            1
        } else if delta_us < 30_000 {
            2
        } else if delta_us < 60_000 {
            3
        } else {
            4
        };
        self.hist[bucket] += 1;
    }

    fn p99_us(&self) -> u32 {
        if self.ring.is_empty() {
            return 0;
        }
        let mut tmp = self.ring.clone();
        let idx = ((tmp.len() * 99) / 100).min(tmp.len() - 1);
        let (_, nth, _) = tmp.select_nth_unstable(idx);
        *nth
    }
}

fn append_diag_log(line: &str) {
    // Non-blocking async logger so disk I/O / Defender never stalls audio TX
    diag_log::log_diag(line.to_string());
}

fn configure_client_socket(stream: &TcpStream) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1000)));
    let sock_ref = socket2::SockRef::from(stream);
    let _ = sock_ref.set_send_buffer_size(256 * 1024);
}

fn run_tether_udp_loop(
    addr: SocketAddr,
    queue: Arc<PacketQueue>,
    stats: Arc<SharedStats>,
    stop_flag: Arc<AtomicBool>,
) {
    let prio = diag_log::set_current_thread_high_priority();
    diag_log::log_diag(format!("UDP_TX_THREAD_INIT win32_prio={prio}"));

    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return;
    };
    if sock.connect(addr).is_err() {
        return;
    }
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = sock.set_write_timeout(Some(Duration::from_millis(200)));

    let sock_ref = socket2::SockRef::from(&sock);
    let _ = sock_ref.set_send_buffer_size(256 * 1024);

    // Spawn telemetry reader thread for 76-byte STS3 UDP datagrams from Android
    let alive = Arc::new(AtomicBool::new(true));
    let last_rx_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let session_start = Instant::now();
    let reader = sock.try_clone().ok().map(|rx_sock| {
        let alive_c = alive.clone();
        let stop_c = stop_flag.clone();
        let st = stats.clone();
        let rx_ts = last_rx_ms.clone();
        thread::Builder::new()
            .name("udp-telemetry-rx".to_string())
            .spawn(move || {
                let mut buf = [0u8; STATUS_PACKET_BYTES];
                while alive_c.load(Ordering::Relaxed) && !stop_c.load(Ordering::Relaxed) {
                    if let Ok(n) = rx_sock.recv(&mut buf) {
                        if n == STATUS_PACKET_BYTES {
                            if let Some(pkt) = ClientStatusPacket::parse(&buf) {
                                rx_ts.store(
                                    session_start.elapsed().as_millis() as u64,
                                    Ordering::Relaxed,
                                );
                                st.client_connected.store(true, Ordering::SeqCst);
                                st.phone_buffer_us
                                    .store(pkt.buffer_fill_us, Ordering::Relaxed);
                                st.phone_output_latency_us
                                    .store(pkt.output_latency_us, Ordering::Relaxed);
                                st.phone_target_us
                                    .store(pkt.target_buffer_us, Ordering::Relaxed);
                                st.phone_underruns.store(pkt.underruns, Ordering::Relaxed);
                                st.phone_drops.store(pkt.drops, Ordering::Relaxed);
                                st.phone_seq_lost.store(pkt.seq_lost, Ordering::Relaxed);
                                st.phone_seq_ooo.store(pkt.seq_ooo, Ordering::Relaxed);
                                st.phone_ia_max_us.store(pkt.ia_max_us, Ordering::Relaxed);
                                st.phone_ia_p99_us.store(pkt.ia_p99_us, Ordering::Relaxed);
                                for i in 0..5 {
                                    st.phone_ia_hist[i]
                                        .store(pkt.ia_hist[i], Ordering::Relaxed);
                                }
                                st.phone_oboe_burst_frames
                                    .store(pkt.oboe_burst_frames, Ordering::Relaxed);
                                st.phone_oboe_flags
                                    .store(pkt.oboe_flags, Ordering::Relaxed);
                            }
                        }
                    }
                }
            })
            .ok()
    });

    queue.clear();
    stats.reset_session();

    let mut last_target_version = stats.target_version.load(Ordering::Acquire);
    let mut last_auto_version = stats.auto_adapt_version.load(Ordering::Acquire);
    let init_target = stats.desired_target_ms.load(Ordering::Relaxed) as u16;
    let init_auto = stats.auto_adapt_enabled.load(Ordering::Relaxed);
    let _ = sock.send(&build_udp_hello(init_target, init_auto));

    let mut last_hello = Instant::now();
    let mut pps_window_start = Instant::now();
    let mut diag_log_start = Instant::now();
    let mut pps_count: u32 = 0;
    let mut last_send_instant: Option<Instant> = None;
    let mut pc_ia = PcInterArrival::new();
    let mut max_write_us: u32 = 0;
    let mut dgram = [0u8; 4 + PACKET_PAYLOAD_BYTES];
    dgram[0..4].copy_from_slice(b"ASA1");

    append_diag_log(&format!(
        "=== UDP SESSION START (target={}ms auto_adapt={}) ===",
        init_target, init_auto
    ));

    while !stop_flag.load(Ordering::Relaxed) {
        // Re-send HELLO every 1s if not yet receiving telemetry (auto-reconnect)
        let last_rx = last_rx_ms.load(Ordering::Relaxed);
        let now_ms = session_start.elapsed().as_millis() as u64;
        if (last_rx == 0 || now_ms.saturating_sub(last_rx) > 2500)
            && last_hello.elapsed() >= Duration::from_millis(800)
        {
            if last_rx > 0 && now_ms.saturating_sub(last_rx) > 2500 {
                stats.client_connected.store(false, Ordering::SeqCst);
            }
            let t = stats.desired_target_ms.load(Ordering::Relaxed) as u16;
            let a = stats.auto_adapt_enabled.load(Ordering::Relaxed);
            let _ = sock.send(&build_udp_hello(t, a));
            last_hello = Instant::now();
        }

        let cur_ver = stats.target_version.load(Ordering::Acquire);
        if cur_ver != last_target_version {
            last_target_version = cur_ver;
            let t = stats.desired_target_ms.load(Ordering::Relaxed) as u16;
            let _ = sock.send(&build_udp_control(CONTROL_CMD_SET_TARGET_MS, t));
        }
        let cur_auto = stats.auto_adapt_version.load(Ordering::Acquire);
        if cur_auto != last_auto_version {
            last_auto_version = cur_auto;
            let a = if stats.auto_adapt_enabled.load(Ordering::Relaxed) { 1 } else { 0 };
            let _ = sock.send(&build_udp_control(CONTROL_CMD_SET_AUTO_ADAPT, a));
        }

        if let Some((pkt, remaining)) = queue.pop_timeout(Duration::from_millis(25)) {
            stats
                .pc_queue_packets
                .store(remaining as u32, Ordering::Relaxed);

            let send_now = Instant::now();
            let send_us = send_now.duration_since(session_start).as_micros() as u64;
            // pkt = [u16 len][u32 seq][u64 ts_placeholder][PCM...]
            dgram[4..8].copy_from_slice(&pkt[2..6]);
            dgram[8..16].copy_from_slice(&send_us.to_le_bytes());
            dgram[16..].copy_from_slice(&pkt[14..]);

            if let Some(prev) = last_send_instant {
                let delta_us = send_now.duration_since(prev).as_micros().min(u32::MAX as u128) as u32;
                pc_ia.record(delta_us);
                if delta_us > 30_000 {
                    stats.pc_spikes_over_30ms.fetch_add(1, Ordering::Relaxed);
                    diag_log::log_spike(format!(
                        "TX_SPIKE gap={:.1}ms qlen={} capMax={:.1}ms mmcss={} adb_poll={} gui_repaint={}",
                        delta_us as f32 / 1000.0,
                        remaining,
                        stats.pc_cap_max_gap_us.load(Ordering::Relaxed) as f32 / 1000.0,
                        stats.mmcss_active.load(Ordering::Relaxed),
                        stats.adb_poll_active.load(Ordering::Relaxed),
                        stats.gui_repaint_active.load(Ordering::Relaxed),
                    ));
                }
            }
            last_send_instant = Some(send_now);

            let _ = sock.send(&dgram);
            let write_us = send_now.elapsed().as_micros().min(u32::MAX as u128) as u32;
            if write_us > max_write_us {
                max_write_us = write_us;
                stats.pc_tx_write_max_us.store(max_write_us, Ordering::Relaxed);
            }
            pps_count += 1;
            stats.total_packets_sent.fetch_add(1, Ordering::Relaxed);
        }

        if pps_window_start.elapsed() >= Duration::from_secs(1) {
            stats.packets_per_sec.store(pps_count, Ordering::Relaxed);
            stats.pc_tx_ia_max_us.store(pc_ia.max_us, Ordering::Relaxed);
            stats
                .pc_tx_ia_p99_us
                .store(pc_ia.p99_us(), Ordering::Relaxed);
            for i in 0..5 {
                stats.pc_tx_ia_hist[i].store(pc_ia.hist[i], Ordering::Relaxed);
            }
            pps_count = 0;
            pps_window_start = Instant::now();
        }

        if diag_log_start.elapsed() >= Duration::from_secs(10) {
            let cap_max = stats.pc_cap_max_gap_us.load(Ordering::Relaxed) as f32 / 1000.0;
            let pc_drops = stats.pc_drops.load(Ordering::Relaxed);
            append_diag_log(&format!(
                "PC_UDP_DIAG t={:.0}s pcDrops={} capMax={:.1}ms writeMax={:.1}ms txIA[max={:.1}ms p99={:.1}ms hist(<7:{} 7-15:{} 15-30:{} 30-60:{} >60:{})]",
                session_start.elapsed().as_secs_f32(),
                pc_drops,
                cap_max,
                max_write_us as f32 / 1000.0,
                pc_ia.max_us as f32 / 1000.0,
                pc_ia.p99_us() as f32 / 1000.0,
                pc_ia.hist[0], pc_ia.hist[1], pc_ia.hist[2], pc_ia.hist[3], pc_ia.hist[4]
            ));
            diag_log_start = Instant::now();
        }
    }

    alive.store(false, Ordering::SeqCst);
    if let Some(Some(h)) = reader {
        let _ = h.join();
    }
    stats.client_connected.store(false, Ordering::SeqCst);
    stats.packets_per_sec.store(0, Ordering::Relaxed);
}

fn run_tether_client_loop(
    addr: SocketAddr,
    queue: Arc<PacketQueue>,
    stats: Arc<SharedStats>,
    stop_flag: Arc<AtomicBool>,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        match TcpStream::connect_timeout(&addr, Duration::from_millis(800)) {
            Ok(stream) => {
                handle_client(stream, &queue, &stats, &stop_flag);
            }
            Err(_) => {
                for _ in 0..10 {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    stats.client_connected.store(false, Ordering::SeqCst);
}

fn run_server_loop(
    listener: TcpListener,
    queue: Arc<PacketQueue>,
    stats: Arc<SharedStats>,
    stop_flag: Arc<AtomicBool>,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                handle_client(stream, &queue, &stats, &stop_flag);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
    stats.client_connected.store(false, Ordering::SeqCst);
}

fn handle_client(
    mut stream: TcpStream,
    queue: &Arc<PacketQueue>,
    stats: &Arc<SharedStats>,
    stop_flag: &Arc<AtomicBool>,
) {
    let prio = diag_log::set_current_thread_high_priority();
    diag_log::log_diag(format!("TCP_TX_THREAD_INIT win32_prio={prio}"));
    configure_client_socket(&stream);

    // Send 12-byte handshake ("ASL2")
    let handshake = build_handshake();
    if stream.write_all(&handshake).is_err() {
        return;
    }

    // Send initial target buffer & auto-adapt mode right after handshake
    let mut last_target_version = stats.target_version.load(Ordering::Acquire);
    let init_target = stats.desired_target_ms.load(Ordering::Relaxed) as u16;
    if stream
        .write_all(&build_set_target_buffer_packet(init_target))
        .is_err()
    {
        return;
    }
    let mut last_auto_version = stats.auto_adapt_version.load(Ordering::Acquire);
    let init_auto = stats.auto_adapt_enabled.load(Ordering::Relaxed);
    if stream
        .write_all(&build_set_auto_adapt_packet(init_auto))
        .is_err()
    {
        return;
    }

    queue.clear();
    stats.reset_session();
    stats.client_connected.store(true, Ordering::SeqCst);

    // Spawn telemetry reader thread for 76-byte STS3 packets from Android
    let client_alive = Arc::new(AtomicBool::new(true));
    let reader_handle = stream.try_clone().ok().map(|mut rx_stream| {
        let alive = client_alive.clone();
        let stop = stop_flag.clone();
        let st = stats.clone();
        thread::Builder::new()
            .name("tcp-telemetry-rx".to_string())
            .spawn(move || {
                let mut buf = [0u8; STATUS_PACKET_BYTES];
                while alive.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                    match rx_stream.read_exact(&mut buf) {
                        Ok(()) => {
                            if let Some(pkt) = ClientStatusPacket::parse(&buf) {
                                st.phone_buffer_us
                                    .store(pkt.buffer_fill_us, Ordering::Relaxed);
                                st.phone_output_latency_us
                                    .store(pkt.output_latency_us, Ordering::Relaxed);
                                st.phone_target_us
                                    .store(pkt.target_buffer_us, Ordering::Relaxed);
                                st.phone_underruns.store(pkt.underruns, Ordering::Relaxed);
                                st.phone_drops.store(pkt.drops, Ordering::Relaxed);
                                st.phone_seq_lost.store(pkt.seq_lost, Ordering::Relaxed);
                                st.phone_seq_ooo.store(pkt.seq_ooo, Ordering::Relaxed);
                                st.phone_ia_max_us.store(pkt.ia_max_us, Ordering::Relaxed);
                                st.phone_ia_p99_us.store(pkt.ia_p99_us, Ordering::Relaxed);
                                for i in 0..5 {
                                    st.phone_ia_hist[i]
                                        .store(pkt.ia_hist[i], Ordering::Relaxed);
                                }
                                st.phone_oboe_burst_frames
                                    .store(pkt.oboe_burst_frames, Ordering::Relaxed);
                                st.phone_oboe_flags
                                    .store(pkt.oboe_flags, Ordering::Relaxed);
                            }
                        }
                        Err(ref e)
                            if e.kind() == std::io::ErrorKind::TimedOut
                                || e.kind() == std::io::ErrorKind::WouldBlock =>
                        {
                            continue;
                        }
                        Err(_) => {
                            alive.store(false, Ordering::SeqCst);
                            break;
                        }
                    }
                }
            })
            .ok()
    });

    let session_start = Instant::now();
    let mut pps_window_start = Instant::now();
    let mut diag_log_start = Instant::now();
    let mut pps_count: u32 = 0;
    let mut last_send_instant: Option<Instant> = None;
    let mut pc_ia = PcInterArrival::new();
    let mut max_write_us: u32 = 0;

    append_diag_log(&format!(
        "=== SESSION START (target={}ms auto_adapt={}) ===",
        init_target, init_auto
    ));

    while !stop_flag.load(Ordering::Relaxed) && client_alive.load(Ordering::Relaxed) {
        let cur_ver = stats.target_version.load(Ordering::Acquire);
        if cur_ver != last_target_version {
            last_target_version = cur_ver;
            let target_ms = stats.desired_target_ms.load(Ordering::Relaxed) as u16;
            if stream
                .write_all(&build_set_target_buffer_packet(target_ms))
                .is_err()
            {
                break;
            }
        }
        let cur_auto_ver = stats.auto_adapt_version.load(Ordering::Acquire);
        if cur_auto_ver != last_auto_version {
            last_auto_version = cur_auto_ver;
            let auto_en = stats.auto_adapt_enabled.load(Ordering::Relaxed);
            if stream
                .write_all(&build_set_auto_adapt_packet(auto_en))
                .is_err()
            {
                break;
            }
        }

        if let Some((mut pkt, remaining)) = queue.pop_timeout(Duration::from_millis(25)) {
            stats
                .pc_queue_packets
                .store(remaining as u32, Ordering::Relaxed);

            let send_now = Instant::now();
            let send_us = send_now.duration_since(session_start).as_micros() as u64;
            // Stamp pc_send_us at bytes [6..14] (after [u16 len][u32 seq])
            pkt[6..14].copy_from_slice(&send_us.to_le_bytes());

            if let Some(prev) = last_send_instant {
                let delta_us = send_now.duration_since(prev).as_micros().min(u32::MAX as u128) as u32;
                pc_ia.record(delta_us);
                if delta_us > 30_000 {
                    stats.pc_spikes_over_30ms.fetch_add(1, Ordering::Relaxed);
                    diag_log::log_spike(format!(
                        "TX_SPIKE gap={:.1}ms qlen={} capMax={:.1}ms mmcss={} adb_poll={} gui_repaint={}",
                        delta_us as f32 / 1000.0,
                        remaining,
                        stats.pc_cap_max_gap_us.load(Ordering::Relaxed) as f32 / 1000.0,
                        stats.mmcss_active.load(Ordering::Relaxed),
                        stats.adb_poll_active.load(Ordering::Relaxed),
                        stats.gui_repaint_active.load(Ordering::Relaxed),
                    ));
                }
            }
            last_send_instant = Some(send_now);

            let w_res = stream.write_all(&pkt);
            let write_us = send_now.elapsed().as_micros().min(u32::MAX as u128) as u32;
            if write_us > max_write_us {
                max_write_us = write_us;
                stats.pc_tx_write_max_us.store(max_write_us, Ordering::Relaxed);
            }
            if w_res.is_err() {
                break;
            }
            pps_count += 1;
            stats.total_packets_sent.fetch_add(1, Ordering::Relaxed);
        }

        if pps_window_start.elapsed() >= Duration::from_secs(1) {
            stats.packets_per_sec.store(pps_count, Ordering::Relaxed);
            stats.pc_tx_ia_max_us.store(pc_ia.max_us, Ordering::Relaxed);
            stats
                .pc_tx_ia_p99_us
                .store(pc_ia.p99_us(), Ordering::Relaxed);
            for i in 0..5 {
                stats.pc_tx_ia_hist[i].store(pc_ia.hist[i], Ordering::Relaxed);
            }
            pps_count = 0;
            pps_window_start = Instant::now();
        }

        if diag_log_start.elapsed() >= Duration::from_secs(10) {
            let cap_max = stats.pc_cap_max_gap_us.load(Ordering::Relaxed) as f32 / 1000.0;
            let pc_drops = stats.pc_drops.load(Ordering::Relaxed);
            append_diag_log(&format!(
                "PC_DIAG t={:.0}s pcDrops={} capMax={:.1}ms writeMax={:.1}ms txIA[max={:.1}ms p99={:.1}ms hist(<7:{} 7-15:{} 15-30:{} 30-60:{} >60:{})]",
                session_start.elapsed().as_secs_f32(),
                pc_drops,
                cap_max,
                max_write_us as f32 / 1000.0,
                pc_ia.max_us as f32 / 1000.0,
                pc_ia.p99_us() as f32 / 1000.0,
                pc_ia.hist[0], pc_ia.hist[1], pc_ia.hist[2], pc_ia.hist[3], pc_ia.hist[4]
            ));
            diag_log_start = Instant::now();
        }
    }

    let cap_max = stats.pc_cap_max_gap_us.load(Ordering::Relaxed) as f32 / 1000.0;
    let pc_drops = stats.pc_drops.load(Ordering::Relaxed);
    append_diag_log(&format!(
        "PC_FINAL t={:.0}s pcDrops={} capMax={:.1}ms writeMax={:.1}ms txIA[max={:.1}ms p99={:.1}ms hist(<7:{} 7-15:{} 15-30:{} 30-60:{} >60:{})]",
        session_start.elapsed().as_secs_f32(),
        pc_drops,
        cap_max,
        max_write_us as f32 / 1000.0,
        pc_ia.max_us as f32 / 1000.0,
        pc_ia.p99_us() as f32 / 1000.0,
        pc_ia.hist[0], pc_ia.hist[1], pc_ia.hist[2], pc_ia.hist[3], pc_ia.hist[4]
    ));

    client_alive.store(false, Ordering::SeqCst);
    let _ = stream.shutdown(std::net::Shutdown::Both);
    if let Some(Some(h)) = reader_handle {
        let _ = h.join();
    }
    stats.client_connected.store(false, Ordering::SeqCst);
    stats.packets_per_sec.store(0, Ordering::Relaxed);
    stats.pc_queue_packets.store(0, Ordering::Relaxed);
}
