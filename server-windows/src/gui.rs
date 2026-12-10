use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rounding, Sense, Stroke, Vec2};

use crate::adb::{self, AdbDevice, AudioRouteInfo};
use crate::audio::AudioCaptureHandle;
use crate::config::{AppConfig, TransportMode};
use crate::diag_log;
use crate::net_adapter;
use crate::network::NetworkServerHandle;
use crate::protocol::{MAX_TARGET_BUFFER_MS, MIN_TARGET_BUFFER_MS};
use crate::ring_queue::PacketQueue;
use crate::stats::SharedStats;
use crate::ui_style::{
    self, BannerKind, StepDotState, ACCENT_PURPLE, BG_CARD, BG_CONTROL, BORDER_CARD,
    BORDER_CONTROL, GREEN_BTN, RED_BTN, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConnectionPhase {
    Idle,
    Preparing(String),
    WaitingForPhone,
    Streaming,
    Reconnecting,
    Error(String),
}

#[derive(Clone, Debug)]
struct StepStatuses {
    adapter: String,
    adapter_state: StepDotState,
    ip: String,
    ip_state: StepDotState,
    service: String,
    service_state: StepDotState,
    connection: String,
    connection_state: StepDotState,
}

impl Default for StepStatuses {
    fn default() -> Self {
        Self {
            adapter: "Aguardando".to_string(),
            adapter_state: StepDotState::Idle,
            ip: "--".to_string(),
            ip_state: StepDotState::Idle,
            service: "--".to_string(),
            service_state: StepDotState::Idle,
            connection: "Desconectado".to_string(),
            connection_state: StepDotState::Idle,
        }
    }
}

#[derive(Clone, Debug)]
struct PendingEngineStart {
    mode: TransportMode,
    tether_ip: Option<String>,
}

struct SharedUiState {
    adb_path: Option<PathBuf>,
    devices: Vec<AdbDevice>,
    audio_route: AudioRouteInfo,
    detected_tether_ip: Option<String>,
    phase: ConnectionPhase,
    active_serial: Option<String>,
    active_mode: TransportMode,
    active_ip: Option<String>,
    fallback_notice: Option<String>,
    user_wants_connected: bool,
    steps: StepStatuses,
    pending_engine: Option<PendingEngineStart>,
    app_enabled_adapter: Option<String>,
}

fn log_flow(msg: &str) {
    diag_log::log_flow_async(msg.to_string());
}

pub struct AudioShareApp {
    config: AppConfig,
    stats: Arc<SharedStats>,
    queue: Arc<PacketQueue>,
    ui_state: Arc<Mutex<SharedUiState>>,
    network_handle: Option<NetworkServerHandle>,
    audio_handle: Option<AudioCaptureHandle>,
    orchestrator_in_flight: Arc<Mutex<bool>>,
    device_was_absent: bool,
    avatar_tex: Option<egui::TextureHandle>,
    ia_bar_history: VecDeque<f32>,
    last_bar_sample: Instant,
    screenshot_path: Option<String>,
    screenshot_frame: u32,
    screenshot_requested: bool,
}

impl AudioShareApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        let stats = Arc::new(SharedStats::new(config.target_buffer_ms, config.auto_adapt));
        let queue = Arc::new(PacketQueue::new(12));
        let adb_path = adb::find_adb();
        let avatar_tex = ui_style::load_circular_avatar(&cc.egui_ctx);

        let ui_state = Arc::new(Mutex::new(SharedUiState {
            adb_path: adb_path.clone(),
            devices: Vec::new(),
            audio_route: AudioRouteInfo::default(),
            detected_tether_ip: None,
            phase: ConnectionPhase::Idle,
            active_serial: None,
            active_mode: config.transport_mode,
            active_ip: None,
            fallback_notice: None,
            user_wants_connected: false,
            steps: StepStatuses::default(),
            pending_engine: None,
            app_enabled_adapter: None,
        }));

        // Background poller on LOW-PRIORITY thread: ADB devices, audio route, and live USB Tethering IP
        let poll_state = ui_state.clone();
        let poll_stats = stats.clone();
        let ctx = cc.egui_ctx.clone();
        thread::Builder::new()
            .name("adb-poller".to_string())
            .spawn(move || {
                diag_log::set_current_thread_low_priority();
                let mut tick: u32 = 0;
                loop {
                    let streaming = poll_stats.client_connected.load(Ordering::Relaxed);
                    // While streaming, poll every 4s instead of 1.5s to minimize adb child-process overhead
                    let sleep_ms = if streaming { 4000 } else { 1500 };

                    let current_adb = {
                        let mut st = poll_state.lock().unwrap();
                        if st.adb_path.is_none() {
                            st.adb_path = adb::find_adb();
                        }
                        st.adb_path.clone()
                    };

                    if let Some(path) = current_adb {
                        poll_stats.adb_poll_active.store(true, Ordering::Relaxed);
                        if let Ok(devs) = adb::list_devices(&path) {
                            let ready_serial =
                                devs.iter().find(|d| d.is_ready()).map(|d| d.serial.clone());
                            // Only run heavier `dumpsys audio` every other tick while streaming (~8s)
                            let run_heavy = !streaming || (tick % 2 == 0);
                            let route = if run_heavy {
                                ready_serial
                                    .as_deref()
                                    .map(|s| adb::detect_audio_route(&path, s))
                            } else {
                                None
                            };
                            let tether_ip = ready_serial
                                .as_deref()
                                .and_then(|s| adb::detect_tether_ip(&path, s));

                            let mut st = poll_state.lock().unwrap();
                            st.devices = devs;
                            if let Some(r) = route {
                                st.audio_route = r;
                            }
                            st.detected_tether_ip = tether_ip;
                        }
                        poll_stats.adb_poll_active.store(false, Ordering::Relaxed);
                    }
                    tick = tick.wrapping_add(1);
                    ctx.request_repaint();
                    thread::sleep(Duration::from_millis(sleep_ms));
                }
            })
            .ok();

        let mut ia_bar_history = VecDeque::with_capacity(32);
        for _ in 0..30 {
            ia_bar_history.push_back(0.0);
        }

        Self {
            config,
            stats,
            queue,
            ui_state,
            network_handle: None,
            audio_handle: None,
            orchestrator_in_flight: Arc::new(Mutex::new(false)),
            device_was_absent: false,
            avatar_tex,
            ia_bar_history,
            last_bar_sample: Instant::now(),
            screenshot_path: std::env::var("USBWAVE_SCREENSHOT").ok(),
            screenshot_frame: 0,
            screenshot_requested: false,
        }
    }

    fn start_streaming_engines(
        &mut self,
        mode: TransportMode,
        tether_ip: Option<String>,
    ) -> Result<(), String> {
        if let Some(mut net) = self.network_handle.take() {
            net.stop();
        }
        self.queue.reopen();

        let net = match mode {
            TransportMode::AdbReverse => {
                NetworkServerHandle::start(self.config.port, self.queue.clone(), self.stats.clone())?
            }
            TransportMode::UsbTethering => {
                let ip = tether_ip.ok_or_else(|| "IP USB Tethering não detectado".to_string())?;
                NetworkServerHandle::start_tether_client(
                    ip,
                    self.config.port,
                    self.queue.clone(),
                    self.stats.clone(),
                )?
            }
            TransportMode::UsbTetheringUdp => {
                let ip = tether_ip.ok_or_else(|| "IP USB Tethering não detectado".to_string())?;
                NetworkServerHandle::start_tether_udp(
                    ip,
                    self.config.port,
                    self.queue.clone(),
                    self.stats.clone(),
                )?
            }
        };
        self.network_handle = Some(net);

        if self.audio_handle.is_none() {
            let aud = AudioCaptureHandle::start(self.queue.clone(), self.stats.clone())?;
            self.audio_handle = Some(aud);
        }
        Ok(())
    }

    fn stop_streaming_engines(&mut self) {
        self.queue.close();
        if let Some(mut aud) = self.audio_handle.take() {
            aud.stop();
        }
        if let Some(mut net) = self.network_handle.take() {
            net.stop();
        }
        self.stats.client_connected.store(false, Ordering::SeqCst);
        self.stats.reset_session();
    }

    fn restore_adapter_if_needed(&self) {
        let adapter = {
            let mut st = self.ui_state.lock().unwrap();
            st.app_enabled_adapter.take()
        };
        if let Some(name) = adapter {
            log_flow(&format!(
                "[CLEANUP] Desativando adaptador '{name}' ativado pelo app..."
            ));
            match net_adapter::disable_adapter(&name) {
                Ok(m) => log_flow(&format!("[CLEANUP] {m}")),
                Err(e) => log_flow(&format!("[CLEANUP] Aviso ao desativar '{name}': {e}")),
            }
        }
    }

    fn connect_device(&mut self, serial: String, preferred_mode: TransportMode) {
        let adb_path = {
            let st = self.ui_state.lock().unwrap();
            st.adb_path.clone()
        };
        let Some(adb_path) = adb_path else {
            let mut st = self.ui_state.lock().unwrap();
            st.phase = ConnectionPhase::Error("adb.exe não encontrado.".to_string());
            return;
        };

        self.config.last_device_serial = Some(serial.clone());
        self.config.save();
        self.device_was_absent = false;

        {
            let mut st = self.ui_state.lock().unwrap();
            st.user_wants_connected = true;
            st.active_serial = Some(serial.clone());
            st.active_mode = preferred_mode;
            st.active_ip = None;
            st.fallback_notice = None;
            st.pending_engine = None;
            st.phase = ConnectionPhase::Preparing("Iniciando fluxo automático...".to_string());
            st.steps = StepStatuses {
                adapter: "Verificando adaptador RNDIS/NCM...".to_string(),
                adapter_state: StepDotState::Active,
                ip: "Aguardando...".to_string(),
                ip_state: StepDotState::Idle,
                service: "Aguardando...".to_string(),
                service_state: StepDotState::Idle,
                connection: "Preparando...".to_string(),
                connection_state: StepDotState::Idle,
            };
        }

        self.spawn_auto_orchestrator(adb_path, serial, self.config.port, preferred_mode);
    }

    fn spawn_auto_orchestrator(
        &self,
        adb_path: PathBuf,
        serial: String,
        port: u16,
        preferred_mode: TransportMode,
    ) {
        {
            let mut in_flight = self.orchestrator_in_flight.lock().unwrap();
            if *in_flight {
                return;
            }
            *in_flight = true;
        }

        let ui_state = self.ui_state.clone();
        let in_flight_flag = self.orchestrator_in_flight.clone();

        thread::Builder::new()
            .name("auto-tether-orchestrator".to_string())
            .spawn(move || {
                diag_log::set_current_thread_low_priority();
                log_flow(&format!(
                    "=== AUTO CONNECT START (serial={serial} preferred={preferred_mode:?} port={port}) ==="
                ));

                let mut chosen_mode = preferred_mode;
                let mut resolved_ip: Option<String> = None;
                let mut fallback_msg: Option<String> = None;

                if preferred_mode == TransportMode::AdbReverse {
                    {
                        let mut st = ui_state.lock().unwrap();
                        st.steps.adapter = "Ignorado (modo ADB)".to_string();
                        st.steps.adapter_state = StepDotState::Ok;
                        st.steps.ip = "127.0.0.1 (adb reverse)".to_string();
                        st.steps.ip_state = StepDotState::Ok;
                    }
                    log_flow("[STEP 1] Modo ADB Reverse selecionado manualmente.");
                } else {
                    log_flow("[STEP 1] Procurando adaptador USB RNDIS/NCM no Windows...");
                    let mut adapter = net_adapter::find_usb_tether_adapter();

                    if let Some(ref a) = adapter {
                        log_flow(&format!(
                            "[STEP 1] Adaptador encontrado: '{}' ({}) Status={} GW={:?}",
                            a.name, a.description, a.status, a.gateway_ip
                        ));
                        if a.is_disabled() {
                            {
                                let mut st = ui_state.lock().unwrap();
                                st.steps.adapter = format!("Ativando '{}'...", a.name);
                                st.steps.adapter_state = StepDotState::Active;
                                st.phase = ConnectionPhase::Preparing(format!(
                                    "Ativando adaptador USB '{}'...",
                                    a.name
                                ));
                            }
                            match net_adapter::enable_adapter(&a.name) {
                                Ok(msg) => {
                                    log_flow(&format!("[STEP 1] Adaptador ativado: {msg}"));
                                    let mut st = ui_state.lock().unwrap();
                                    st.app_enabled_adapter = Some(a.name.clone());
                                    st.steps.adapter = format!("OK ({} ativado)", a.name);
                                    st.steps.adapter_state = StepDotState::Ok;
                                }
                                Err(err) => {
                                    log_flow(&format!("[STEP 1] Falha ao ativar adaptador: {err}"));
                                    let mut st = ui_state.lock().unwrap();
                                    st.steps.adapter = format!("Falha ao ativar ({})", a.name);
                                    st.steps.adapter_state = StepDotState::Error;
                                }
                            }
                            thread::sleep(Duration::from_secs(1));
                            adapter = net_adapter::find_usb_tether_adapter();
                        } else {
                            let mut st = ui_state.lock().unwrap();
                            st.steps.adapter = format!("OK ({} - {})", a.name, a.status);
                            st.steps.adapter_state = StepDotState::Ok;
                        }
                    } else {
                        log_flow("[STEP 1] Adaptador RNDIS/NCM não encontrado. Tentando ligar Ancoragem USB via ADB...");
                        {
                            let mut st = ui_state.lock().unwrap();
                            st.steps.adapter = "Tentando ligar Ancoragem USB via ADB...".to_string();
                            st.steps.adapter_state = StepDotState::Active;
                            st.phase = ConnectionPhase::Preparing(
                                "Tentando ativar Ancoragem USB via ADB...".to_string(),
                            );
                        }

                        let adb_attempts = adb::try_enable_usb_tethering_adb(&adb_path, &serial);
                        for (cmd, ok, out) in &adb_attempts {
                            log_flow(&format!(
                                "[STEP 2/ADB] `{cmd}` -> {} | saida: {}",
                                if *ok { "ACEITO" } else { "NEGADO" },
                                out.replace('\n', " ")
                            ));
                        }

                        let deadline = Instant::now() + Duration::from_secs(10);
                        {
                            let mut st = ui_state.lock().unwrap();
                            st.steps.adapter =
                                "Ative a Ancoragem USB no celular (aguardando 10s)...".to_string();
                            st.steps.adapter_state = StepDotState::Active;
                            st.phase = ConnectionPhase::Preparing(
                                "Ative a Ancoragem USB no celular...".to_string(),
                            );
                        }

                        while Instant::now() < deadline {
                            {
                                let st = ui_state.lock().unwrap();
                                if !st.user_wants_connected {
                                    *in_flight_flag.lock().unwrap() = false;
                                    return;
                                }
                            }
                            if let Some(a) = net_adapter::find_usb_tether_adapter() {
                                log_flow(&format!(
                                    "[STEP 1/POLL] Adaptador detectado: '{}' Status={} GW={:?}",
                                    a.name, a.status, a.gateway_ip
                                ));
                                if a.is_disabled() {
                                    if let Ok(m) = net_adapter::enable_adapter(&a.name) {
                                        log_flow(&format!("[STEP 1/POLL] {m}"));
                                        let mut st = ui_state.lock().unwrap();
                                        st.app_enabled_adapter = Some(a.name.clone());
                                    }
                                    thread::sleep(Duration::from_secs(1));
                                }
                                adapter = net_adapter::find_usb_tether_adapter().or(Some(a));
                                break;
                            }
                            if let Some(ip) = adb::detect_tether_ip(&adb_path, &serial) {
                                log_flow(&format!(
                                    "[STEP 1/POLL] IP rndis0/ncm0 detectado via ADB: {ip}"
                                ));
                                resolved_ip = Some(ip);
                                break;
                            }
                            thread::sleep(Duration::from_secs(1));
                        }
                    }

                    if resolved_ip.is_none() {
                        resolved_ip = adb::detect_tether_ip(&adb_path, &serial)
                            .or_else(|| adapter.as_ref().and_then(|a| a.gateway_ip.clone()));
                    }

                    if let Some(ref ip) = resolved_ip {
                        log_flow(&format!(
                            "[STEP 2] IP USB do celular obtido automaticamente: {ip}"
                        ));
                        let mut st = ui_state.lock().unwrap();
                        if let Some(ref a) = adapter {
                            st.steps.adapter = format!("OK ({} - {})", a.name, a.status);
                        } else {
                            st.steps.adapter = "OK (interface USB ativa)".to_string();
                        }
                        st.steps.adapter_state = StepDotState::Ok;
                        st.steps.ip = format!("OK ({ip})");
                        st.steps.ip_state = StepDotState::Ok;
                        st.active_ip = Some(ip.clone());
                    } else {
                        log_flow("[STEP 4/FALLBACK] Ancoragem USB indisponível após 10s -> fallback para ADB Reverse+TCP.");
                        chosen_mode = TransportMode::AdbReverse;
                        fallback_msg = Some(
                            "Ancoragem USB indisponível após 10 s — conectado via ADB Reverse+TCP."
                                .to_string(),
                        );
                        let mut st = ui_state.lock().unwrap();
                        st.steps.adapter = "Indisponível (fallback ADB)".to_string();
                        st.steps.adapter_state = StepDotState::Active;
                        st.steps.ip = "127.0.0.1 (adb reverse)".to_string();
                        st.steps.ip_state = StepDotState::Ok;
                        st.active_ip = Some("127.0.0.1".to_string());
                    }
                }

                let android_mode = match chosen_mode {
                    TransportMode::AdbReverse => 0,
                    TransportMode::UsbTethering => 1,
                    TransportMode::UsbTetheringUdp => 2,
                };
                let mode_label = match chosen_mode {
                    TransportMode::AdbReverse => "ADB Reverse+TCP",
                    TransportMode::UsbTethering => "Tethering+TCP",
                    TransportMode::UsbTetheringUdp => "Tethering+UDP",
                };

                let step3_res = (|| -> Result<(), String> {
                    if chosen_mode == TransportMode::AdbReverse {
                        log_flow(&format!("[STEP 3] Configurando adb reverse tcp:{port}..."));
                        adb::setup_reverse(&adb_path, &serial, port)?;
                    }
                    {
                        let mut st = ui_state.lock().unwrap();
                        st.steps.service = "Verificando APK / iniciando serviço...".to_string();
                        st.steps.service_state = StepDotState::Active;
                        st.phase = ConnectionPhase::Preparing(format!(
                            "Iniciando serviço Android ({mode_label})..."
                        ));
                    }
                    adb::install_apk_if_needed(&adb_path, &serial)?;
                    adb::start_android_client(&adb_path, &serial, port, android_mode)?;
                    log_flow(&format!(
                        "[STEP 3] Serviço Android iniciado em modo {mode_label} (mode={android_mode})."
                    ));
                    Ok(())
                })();

                {
                    let mut st = ui_state.lock().unwrap();
                    if st.user_wants_connected {
                        match step3_res {
                            Ok(()) => {
                                st.active_mode = chosen_mode;
                                st.active_ip = resolved_ip
                                    .clone()
                                    .or_else(|| Some("127.0.0.1".to_string()));
                                st.fallback_notice = fallback_msg;
                                st.steps.service = format!("OK ({mode_label})");
                                st.steps.service_state = StepDotState::Ok;
                                st.steps.connection = "Aguardando telemetria...".to_string();
                                st.steps.connection_state = StepDotState::Active;
                                st.phase = ConnectionPhase::WaitingForPhone;
                                st.pending_engine = Some(PendingEngineStart {
                                    mode: chosen_mode,
                                    tether_ip: resolved_ip,
                                });
                            }
                            Err(e) => {
                                log_flow(&format!("[ERROR] Falha na etapa 3: {e}"));
                                st.steps.service = format!("Erro: {e}");
                                st.steps.service_state = StepDotState::Error;
                                st.steps.connection = "Falha".to_string();
                                st.steps.connection_state = StepDotState::Error;
                                st.phase = ConnectionPhase::Error(e);
                            }
                        }
                    }
                }

                *in_flight_flag.lock().unwrap() = false;
            })
            .ok();
    }

    fn disconnect(&mut self) {
        let (adb_path, serial) = {
            let mut st = self.ui_state.lock().unwrap();
            st.user_wants_connected = false;
            st.phase = ConnectionPhase::Idle;
            st.fallback_notice = None;
            st.pending_engine = None;
            st.active_ip = None;
            st.steps = StepStatuses::default();
            (st.adb_path.clone(), st.active_serial.take())
        };

        self.stop_streaming_engines();
        self.restore_adapter_if_needed();

        if let (Some(adb_path), Some(serial)) = (adb_path, serial) {
            let port = self.config.port;
            thread::spawn(move || {
                adb::stop_android_client(&adb_path, &serial);
                adb::remove_reverse(&adb_path, &serial, port);
            });
        }
    }

    fn tick_state_machine(&mut self) {
        let pending = {
            let mut st = self.ui_state.lock().unwrap();
            st.pending_engine.take()
        };
        if let Some(p) = pending {
            log_flow(&format!(
                "[STEP 4] Iniciando engine PC ({:?}, ip={:?})...",
                p.mode, p.tether_ip
            ));
            if let Some(ref ip) = p.tether_ip {
                self.config.tether_ip = ip.clone();
                self.config.save();
            }
            if let Err(e) = self.start_streaming_engines(p.mode, p.tether_ip) {
                let mut st = self.ui_state.lock().unwrap();
                st.phase = ConnectionPhase::Error(e.clone());
                st.steps.connection = format!("Erro: {e}");
                st.steps.connection_state = StepDotState::Error;
            }
        }

        let client_connected = self.stats.client_connected.load(Ordering::Relaxed);
        let pps = self.stats.packets_per_sec.load(Ordering::Relaxed);

        // Sample live RX p99 / buffer into the rolling visual bar chart every 250 ms
        if self.last_bar_sample.elapsed() >= Duration::from_millis(250) {
            self.last_bar_sample = Instant::now();
            let sample_ms = if client_connected {
                let p99 = self.stats.phone_ia_p99_us.load(Ordering::Relaxed) as f32 / 1000.0;
                let buf = self.stats.phone_buffer_us.load(Ordering::Relaxed) as f32 / 1000.0;
                if p99 > 0.1 { p99 } else { buf }
            } else {
                0.0
            };
            if self.ia_bar_history.len() >= 30 {
                self.ia_bar_history.pop_front();
            }
            self.ia_bar_history.push_back(sample_ms);
        }

        let (
            adb_path,
            devices,
            user_wants_connected,
            active_serial,
            active_mode,
            active_ip,
            detected_tether_ip,
            phase,
            in_flight,
        ) = {
            let st = self.ui_state.lock().unwrap();
            let infl = *self.orchestrator_in_flight.lock().unwrap();
            (
                st.adb_path.clone(),
                st.devices.clone(),
                st.user_wants_connected,
                st.active_serial.clone(),
                st.active_mode,
                st.active_ip.clone(),
                st.detected_tether_ip.clone(),
                st.phase.clone(),
                infl,
            )
        };

        if !user_wants_connected && self.config.auto_connect {
            if let Some(ref last_serial) = self.config.last_device_serial {
                if devices.iter().any(|d| &d.serial == last_serial && d.is_ready()) {
                    let mode = self.config.transport_mode;
                    self.connect_device(last_serial.clone(), mode);
                    return;
                }
            }
        }

        if !user_wants_connected {
            return;
        }

        if let Some(ref serial) = active_serial {
            let device_ready = devices.iter().any(|d| &d.serial == serial && d.is_ready());
            if !device_ready {
                self.device_was_absent = true;
                if !matches!(phase, ConnectionPhase::Reconnecting) {
                    let mut st = self.ui_state.lock().unwrap();
                    st.phase = ConnectionPhase::Reconnecting;
                    st.steps.connection = "Cabo desconectado".to_string();
                    st.steps.connection_state = StepDotState::Active;
                }
                return;
            }

            if self.device_was_absent && !in_flight {
                self.device_was_absent = false;
                log_flow("[REPLUG] Cabo USB reconectado — reiniciando fluxo automático.");
                if let Some(path) = adb_path {
                    self.spawn_auto_orchestrator(
                        path,
                        serial.clone(),
                        self.config.port,
                        self.config.transport_mode,
                    );
                }
                return;
            }

            if !in_flight
                && active_mode != TransportMode::AdbReverse
                && detected_tether_ip.is_some()
                && active_ip.is_some()
                && detected_tether_ip != active_ip
            {
                let new_ip = detected_tether_ip.unwrap();
                log_flow(&format!(
                    "[IP_CHANGE] IP USB mudou de {:?} para {new_ip} — reconectando...",
                    active_ip
                ));
                if let Ok(()) = self.start_streaming_engines(active_mode, Some(new_ip.clone())) {
                    let mut st = self.ui_state.lock().unwrap();
                    st.active_ip = Some(new_ip.clone());
                    st.steps.ip = format!("OK ({new_ip})");
                    st.steps.ip_state = StepDotState::Ok;
                }
            }
        }

        if !in_flight && !matches!(phase, ConnectionPhase::Preparing(_)) {
            let mut st = self.ui_state.lock().unwrap();
            if client_connected {
                st.phase = ConnectionPhase::Streaming;
                st.steps.connection = format!("Transmitindo ({pps} pkt/s)");
                st.steps.connection_state = StepDotState::Ok;
            } else if matches!(st.phase, ConnectionPhase::Streaming) {
                st.phase = ConnectionPhase::WaitingForPhone;
                st.steps.connection = "Reconectando...".to_string();
                st.steps.connection_state = StepDotState::Active;
            }
        }
    }
}

impl Drop for AudioShareApp {
    fn drop(&mut self) {
        self.stop_streaming_engines();
        self.restore_adapter_if_needed();
    }
}

impl eframe::App for AudioShareApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.stats.gui_repaint_active.store(true, Ordering::Relaxed);
        self.tick_state_machine();
        // Limit GUI repaint to ~30 fps when streaming and ~6 fps when idle
        let is_active = self.stats.client_connected.load(Ordering::Relaxed);
        ctx.request_repaint_after(Duration::from_millis(if is_active { 33 } else { 150 }));

        // Optional automated 1:1 OpenGL screenshot capture when USBWAVE_SCREENSHOT env var is set
        if let Some(ref path) = self.screenshot_path.clone() {
            self.screenshot_frame += 1;
            let connected_now = self.stats.client_connected.load(Ordering::Relaxed);
            if !self.screenshot_requested
                && (self.screenshot_frame >= 160 || (connected_now && self.screenshot_frame >= 60))
            {
                self.screenshot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Screenshot { image, .. } = ev {
                        let [w, h] = image.size;
                        let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                        if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                            let _ = buf.save(path);
                        }
                        self.screenshot_path = None;
                    }
                }
            });
        }

        let (
            adb_path,
            devices,
            audio_route,
            detected_tether_ip,
            phase,
            active_mode,
            active_ip,
            fallback_notice,
            user_wants_connected,
            steps,
        ) = {
            let st = self.ui_state.lock().unwrap();
            (
                st.adb_path.clone(),
                st.devices.clone(),
                st.audio_route.clone(),
                st.detected_tether_ip.clone(),
                st.phase.clone(),
                st.active_mode,
                st.active_ip.clone(),
                st.fallback_notice.clone(),
                st.user_wants_connected,
                st.steps.clone(),
            )
        };

        let ready_device = devices.iter().find(|d| d.is_ready()).cloned();
        let any_device = ready_device.clone().or_else(|| devices.first().cloned());
        let connected = self.stats.client_connected.load(Ordering::Relaxed);
        let device_short_name = any_device
            .as_ref()
            .map(|d| {
                if d.model.is_empty() {
                    d.serial.clone()
                } else {
                    d.model.replace('_', " ")
                }
            })
            .unwrap_or_else(|| "Nenhum dispositivo USB".to_string());

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(ui_style::BG_WINDOW)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 7.5);

                // 1. HEADER: [Wave Logo + UsbWave]  ...  [Circular 30px Avatar + dunkeltrolll]
                ui.horizontal(|ui| {
                    ui_style::draw_wave_logo(ui, 24.0);
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("UsbWave")
                            .size(21.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("dunkeltrolll")
                                .size(13.0)
                                .color(Color32::from_rgb(212, 212, 216)),
                        );
                        ui.add_space(4.0);
                        if let Some(ref tex) = self.avatar_tex {
                            ui.image((tex.id(), Vec2::splat(30.0)));
                        }
                    });
                });

                // 2. STATUS / ALERT BANNERS
                if adb_path.is_none() {
                    ui_style::banner(
                        ui,
                        BannerKind::Error,
                        "adb.exe não encontrado — adicione platform-tools ao PATH.",
                    );
                }

                if connected {
                    ui_style::banner(
                        ui,
                        BannerKind::Success,
                        &format!("Conectado com {device_short_name}"),
                    );
                } else if let ConnectionPhase::Error(ref err) = phase {
                    ui_style::banner(ui, BannerKind::Error, err);
                } else if let ConnectionPhase::Preparing(ref msg) = phase {
                    ui_style::banner(ui, BannerKind::Warning, msg);
                }

                if audio_route.is_bluetooth {
                    ui_style::banner(
                        ui,
                        BannerKind::Warning,
                        "Saída Bluetooth: adiciona 100-250 ms. Use alto-falante ou fone com fio.",
                    );
                }

                if let Some(ref notice) = fallback_notice {
                    ui_style::banner(ui, BannerKind::Warning, notice);
                    if let Some(ref tip) = detected_tether_ip {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Ancoragem USB detectada ({tip})"))
                                    .size(12.0)
                                    .color(ui_style::GREEN_DOT),
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Trocar para Tethering+UDP")
                                            .size(12.0)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_PURPLE)
                                    .rounding(Rounding::same(6.0)),
                                )
                                .clicked()
                            {
                                if let Some(ref dev) = ready_device {
                                    self.connect_device(
                                        dev.serial.clone(),
                                        TransportMode::UsbTetheringUdp,
                                    );
                                }
                            }
                        });
                    }
                }

                // 3. CARD 1 — DISPOSITIVO
                ui_style::card(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    ui.horizontal(|ui| {
                        ui_style::draw_phone_icon(ui);
                        ui.label(
                            egui::RichText::new("Dispositivo")
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                    });
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(&device_short_name)
                            .size(15.0)
                            .strong()
                            .color(if any_device.is_some() {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            }),
                    );

                    let mode_str = match active_mode {
                        TransportMode::UsbTetheringUdp => "Tethering+UDP",
                        TransportMode::UsbTethering => "Tethering+TCP",
                        TransportMode::AdbReverse => {
                            if fallback_notice.is_some() {
                                "ADB Reverse+TCP (fallback)"
                            } else {
                                "ADB Reverse+TCP"
                            }
                        }
                    };
                    let ip_display = active_ip
                        .as_deref()
                        .or(detected_tether_ip.as_deref())
                        .unwrap_or("--");
                    let burst = self.stats.phone_oboe_burst_frames.load(Ordering::Relaxed);
                    let oboe_flags = self.stats.phone_oboe_flags.load(Ordering::Relaxed);
                    let mmap_str = if (oboe_flags & 1) != 0 {
                        "MMAP Ativo"
                    } else {
                        "MMAP Inativo"
                    };
                    let route_line = if burst > 0 {
                        format!(
                            "Rota de áudio: {} · Oboe burst={} ({:.1} ms) · {}",
                            audio_route.label,
                            burst,
                            burst as f32 / 48.0,
                            mmap_str
                        )
                    } else {
                        format!("Rota de áudio: {} · Oboe: --", audio_route.label)
                    };

                    ui.label(
                        egui::RichText::new(format!("Modo: {mode_str}"))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                    ui.label(
                        egui::RichText::new(format!("IP: {ip_display}"))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                    ui.label(egui::RichText::new(route_line).size(12.0).color(TEXT_SECONDARY));
                });

                // 4. CARD 2 — ETAPAS DA CONEXÃO (4-column dots)
                ui_style::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui_style::draw_nodes_icon(ui);
                        ui.label(
                            egui::RichText::new("Etapas da conexão")
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                    });
                    ui.add_space(6.0);
                    ui.columns(4, |cols| {
                        ui_style::status_dot(
                            &mut cols[0],
                            steps.adapter_state,
                            "Adaptador",
                            &steps.adapter,
                        );
                        ui_style::status_dot(
                            &mut cols[1],
                            steps.ip_state,
                            "IP do celular",
                            &steps.ip,
                        );
                        ui_style::status_dot(
                            &mut cols[2],
                            steps.service_state,
                            "Serviço",
                            &steps.service,
                        );
                        ui_style::status_dot(
                            &mut cols[3],
                            steps.connection_state,
                            "Conexão",
                            &steps.connection,
                        );
                    });
                });

                // 5. SEGMENTED TRANSPORT TABS (Tethering UDP | Tethering TCP | ADB TCP)
                {
                    let total_w = ui.available_width();
                    let bar_h = 36.0;
                    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, bar_h), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(bar_rect, Rounding::same(9.0), BG_CARD);
                    p.rect_stroke(bar_rect, Rounding::same(9.0), Stroke::new(1.0_f32, BORDER_CARD));

                    let inner = bar_rect.shrink(3.0);
                    let seg_w = inner.width() / 3.0;
                    let modes = [
                        (TransportMode::UsbTetheringUdp, "Tethering UDP"),
                        (TransportMode::UsbTethering, "Tethering TCP"),
                        (TransportMode::AdbReverse, "ADB TCP"),
                    ];
                    for (i, (m, lbl)) in modes.iter().enumerate() {
                        let seg_rect = egui::Rect::from_min_max(
                            Pos2::new(inner.left() + i as f32 * seg_w, inner.top()),
                            Pos2::new(inner.left() + (i + 1) as f32 * seg_w, inner.bottom()),
                        );
                        let resp = ui.interact(
                            seg_rect,
                            ui.id().with(("seg_tab", i)),
                            if !user_wants_connected { Sense::click() } else { Sense::hover() },
                        );
                        let active = self.config.transport_mode == *m;
                        if active {
                            p.rect_filled(seg_rect, Rounding::same(7.0), ACCENT_PURPLE);
                        } else if resp.hovered() && !user_wants_connected {
                            p.rect_filled(seg_rect, Rounding::same(7.0), BG_CONTROL);
                        }
                        p.text(
                            seg_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            *lbl,
                            egui::FontId::proportional(12.5),
                            if active { Color32::WHITE } else { TEXT_SECONDARY },
                        );
                        if resp.clicked() && !user_wants_connected {
                            self.config.transport_mode = *m;
                            self.config.save();
                        }
                    }
                }

                // 6. PRIMARY CONNECT / DISCONNECT BUTTON
                let btn_w = ui.available_width();
                let btn_h = 40.0;
                if user_wants_connected {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
                    let fill = if resp.hovered() {
                        Color32::from_rgb(228, 72, 80)
                    } else {
                        RED_BTN
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, Rounding::same(8.0), fill);
                    let cx = rect.center().x;
                    let cy = rect.center().y;
                    let sq = egui::Rect::from_center_size(
                        Pos2::new(cx - 50.0, cy),
                        Vec2::splat(10.0),
                    );
                    p.rect_filled(sq, Rounding::same(1.5), Color32::WHITE);
                    p.text(
                        Pos2::new(cx + 8.0, cy),
                        egui::Align2::CENTER_CENTER,
                        "Desconectar",
                        egui::FontId::proportional(15.0),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        self.disconnect();
                    }
                } else {
                    let can_connect = adb_path.is_some() && ready_device.is_some();
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(btn_w, btn_h),
                        if can_connect {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let fill = if !can_connect {
                        Color32::from_rgb(45, 52, 48)
                    } else if resp.hovered() {
                        Color32::from_rgb(46, 186, 98)
                    } else {
                        GREEN_BTN
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, Rounding::same(8.0), fill);
                    let cx = rect.center().x;
                    let cy = rect.center().y;
                    let fg = if can_connect {
                        Color32::WHITE
                    } else {
                        TEXT_MUTED
                    };
                    // Play triangle
                    let tri = vec![
                        Pos2::new(cx - 44.0, cy - 5.5),
                        Pos2::new(cx - 44.0, cy + 5.5),
                        Pos2::new(cx - 34.0, cy),
                    ];
                    p.add(egui::Shape::convex_polygon(tri, fg, Stroke::NONE));
                    p.text(
                        Pos2::new(cx + 6.0, cy),
                        egui::Align2::CENTER_CENTER,
                        "Conectar",
                        egui::FontId::proportional(15.0),
                        fg,
                    );
                    if can_connect && resp.clicked() {
                        if let Some(dev) = ready_device {
                            let pref = self.config.transport_mode;
                            self.connect_device(dev.serial, pref);
                        }
                    }
                }

                // 7. AUTO-CONNECT CHECKBOX
                let mut auto = self.config.auto_connect;
                if ui_style::purple_checkbox(
                    ui,
                    &mut auto,
                    "Conectar automaticamente ao último dispositivo usado",
                ) {
                    self.config.auto_connect = auto;
                    self.config.save();
                }

                // 8. CARD 3 — ALVO DO BUFFER
                ui_style::card(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    let phone_target_ms =
                        self.stats.phone_target_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let adaptive_on = self.config.auto_adapt;

                    // When adaptive is ON, reflect the real active target on the phone (read-only)
                    let mut display_target: u16 = if adaptive_on {
                        if connected && phone_target_ms >= 6.0 {
                            (phone_target_ms.round() as u16)
                                .clamp(MIN_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS)
                        } else {
                            self.config.target_buffer_ms
                        }
                    } else {
                        self.config.target_buffer_ms
                    };

                    ui.horizontal(|ui| {
                        ui_style::draw_sliders_icon(ui);
                        ui.label(
                            egui::RichText::new("Alvo do buffer")
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let val_text = if adaptive_on {
                                if connected {
                                    format!("Adaptativo: {:.0} ms", phone_target_ms)
                                } else {
                                    "Adaptativo (auto)".to_string()
                                }
                            } else {
                                format!("Manual: {} ms", display_target)
                            };
                            ui.label(
                                egui::RichText::new(val_text)
                                    .size(12.0)
                                    .color(if adaptive_on && connected {
                                        ACCENT_PURPLE
                                    } else {
                                        TEXT_SECONDARY
                                    }),
                            );
                        });
                    });

                    let mut changed = false;
                    ui.horizontal(|ui| {
                        if ui_style::purple_slider(
                            ui,
                            &mut display_target,
                            MIN_TARGET_BUFFER_MS,
                            MAX_TARGET_BUFFER_MS,
                            !adaptive_on,
                        ) {
                            changed = true;
                        }
                        ui.add_space(6.0);
                        ui.add_enabled_ui(!adaptive_on, |ui| {
                            let minus = egui::Button::new(
                                egui::RichText::new("−").size(15.0).color(TEXT_PRIMARY),
                            )
                            .fill(BG_CONTROL)
                            .stroke(Stroke::new(1.0_f32, BORDER_CONTROL))
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::splat(26.0));
                            if ui.add(minus).clicked() && display_target > MIN_TARGET_BUFFER_MS {
                                display_target = (display_target - 2).max(MIN_TARGET_BUFFER_MS);
                                changed = true;
                            }
                            let plus = egui::Button::new(
                                egui::RichText::new("+").size(15.0).color(TEXT_PRIMARY),
                            )
                            .fill(BG_CONTROL)
                            .stroke(Stroke::new(1.0_f32, BORDER_CONTROL))
                            .rounding(Rounding::same(6.0))
                            .min_size(Vec2::splat(26.0));
                            if ui.add(plus).clicked() && display_target < MAX_TARGET_BUFFER_MS {
                                display_target = (display_target + 2).min(MAX_TARGET_BUFFER_MS);
                                changed = true;
                            }
                        });
                    });

                    // 6 ms ... 60 ms range captions aligned to slider width
                    let slider_w = (ui.available_width() - 72.0).max(120.0);
                    let (cap_rect, _) =
                        ui.allocate_exact_size(Vec2::new(slider_w, 13.0), Sense::hover());
                    let cp = ui.painter();
                    cp.text(
                        Pos2::new(cap_rect.left(), cap_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        "6 ms",
                        egui::FontId::proportional(11.0),
                        TEXT_MUTED,
                    );
                    cp.text(
                        Pos2::new(cap_rect.right(), cap_rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        "60 ms",
                        egui::FontId::proportional(11.0),
                        TEXT_MUTED,
                    );

                    if changed && !adaptive_on {
                        self.config.target_buffer_ms = display_target;
                        self.config.save();
                        self.stats.set_desired_target_ms(display_target);
                    }

                    let mut adapt = self.config.auto_adapt;
                    if ui_style::purple_checkbox(ui, &mut adapt, "Alvo adaptativo (p99 + burst)") {
                        self.config.auto_adapt = adapt;
                        if !adapt && connected && phone_target_ms >= 6.0 {
                            // Seed manual slider from current active phone target
                            self.config.target_buffer_ms = (phone_target_ms.round() as u16)
                                .clamp(MIN_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS);
                            self.stats.set_desired_target_ms(self.config.target_buffer_ms);
                        }
                        self.config.save();
                        self.stats.set_auto_adapt(adapt);
                    }
                });

                // 9. CARD 4 — ESTATÍSTICAS AO VIVO
                ui_style::card(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    ui.horizontal(|ui| {
                        ui_style::draw_bars_icon(ui);
                        ui.label(
                            egui::RichText::new("Estatísticas ao vivo")
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                    });

                    let pps = self.stats.packets_per_sec.load(Ordering::Relaxed);
                    let phone_buf_ms =
                        self.stats.phone_buffer_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let underruns = self.stats.phone_underruns.load(Ordering::Relaxed);
                    let phone_drops = self.stats.phone_drops.load(Ordering::Relaxed);
                    let pc_drops = self.stats.pc_drops.load(Ordering::Relaxed);
                    let seq_lost = self.stats.phone_seq_lost.load(Ordering::Relaxed);
                    let seq_ooo = self.stats.phone_seq_ooo.load(Ordering::Relaxed);
                    let e2e_ms = if connected {
                        self.stats.estimated_e2e_latency_ms()
                    } else {
                        0.0
                    };

                    ui.add_space(2.0);
                    let stats_top = ui.cursor().top();
                    ui.columns(2, |cols| {
                        // Left: Hero latency metric + short breakdown
                        cols[0].vertical_centered(|ui| {
                            ui.add_space(4.0);
                            let big_text = if connected {
                                format!("~{:.0} ms", e2e_ms)
                            } else {
                                "-- ms".to_string()
                            };
                            let big_color = if connected {
                                ACCENT_PURPLE
                            } else {
                                TEXT_PRIMARY
                            };
                            ui.label(
                                egui::RichText::new(big_text)
                                    .size(32.0)
                                    .strong()
                                    .color(big_color),
                            );
                            ui.label(
                                egui::RichText::new("Latência estimada")
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                            let cap_ms =
                                self.stats.capture_latency_us.load(Ordering::Relaxed) as f32 / 1000.0;
                            let out_ms =
                                self.stats.phone_output_latency_us.load(Ordering::Relaxed) as f32 / 1000.0;
                            let brk = if connected {
                                format!("Cap ~{cap_ms:.0} + Buf {phone_buf_ms:.0} + Oboe {out_ms:.0} ms")
                            } else {
                                "Cap + Buf + Oboe (estimativa)".to_string()
                            };
                            ui.label(egui::RichText::new(brk).size(10.0).color(TEXT_MUTED));
                        });

                        // Right: Stat rows
                        cols[1].spacing_mut().item_spacing = Vec2::new(4.0, 2.5);
                        ui_style::stat_row(
                            &mut cols[1],
                            "Pacotes/s",
                            &if connected {
                                format!("{pps}")
                            } else {
                                "--".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            "Buffer do celular",
                            &if connected {
                                format!("{phone_buf_ms:.1} ms")
                            } else {
                                "-- ms".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            "Underruns",
                            &if connected {
                                format!("{underruns}")
                            } else {
                                "--".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            "Descartes",
                            &if connected {
                                format!("{pc_drops} / {phone_drops}")
                            } else {
                                "--".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            "Perdidos",
                            &if connected {
                                format!("{seq_lost} (ooo: {seq_ooo})")
                            } else {
                                "--".to_string()
                            },
                        );
                    });
                    // Subtle vertical divider between hero latency and stat rows
                    let stats_bottom = ui.cursor().top() - 4.0;
                    let div_x = ui.min_rect().center().x - 4.0;
                    ui.painter().line_segment(
                        [Pos2::new(div_x, stats_top + 4.0), Pos2::new(div_x, stats_bottom)],
                        Stroke::new(1.0_f32, BORDER_CARD),
                    );

                    ui.add_space(4.0);
                    let rx_p99 = self.stats.phone_ia_p99_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let rx_max = self.stats.phone_ia_max_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let tx_p99 = self.stats.pc_tx_ia_p99_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let tx_max = self.stats.pc_tx_ia_max_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let rx_h = [
                        self.stats.phone_ia_hist[0].load(Ordering::Relaxed),
                        self.stats.phone_ia_hist[1].load(Ordering::Relaxed),
                        self.stats.phone_ia_hist[2].load(Ordering::Relaxed),
                        self.stats.phone_ia_hist[3].load(Ordering::Relaxed),
                        self.stats.phone_ia_hist[4].load(Ordering::Relaxed),
                    ];
                    let tx_h = [
                        self.stats.pc_tx_ia_hist[0].load(Ordering::Relaxed),
                        self.stats.pc_tx_ia_hist[1].load(Ordering::Relaxed),
                        self.stats.pc_tx_ia_hist[2].load(Ordering::Relaxed),
                        self.stats.pc_tx_ia_hist[3].load(Ordering::Relaxed),
                        self.stats.pc_tx_ia_hist[4].load(Ordering::Relaxed),
                    ];

                    ui_style::bucket_histogram(
                        ui,
                        "RX Celular (ms, escala log)",
                        rx_p99,
                        rx_max,
                        rx_h,
                        ACCENT_PURPLE,
                        connected,
                    );
                    ui.add_space(2.0);
                    ui_style::bucket_histogram(
                        ui,
                        "TX PC (ms, escala log)",
                        tx_p99,
                        tx_max,
                        tx_h,
                        Color32::from_rgb(99, 102, 241),
                        connected,
                    );
                });

                // 10. FOOTER: "UsbWave v1.0 · Feito por dunkeltrolll" ... "GitHub"
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("UsbWave v1.0 · Feito por dunkeltrolll")
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let link = ui.add(
                            egui::Label::new(
                                egui::RichText::new("GitHub")
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            )
                            .sense(Sense::click()),
                        );
                        if link.clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(
                                "https://github.com/dunkeltrolll/UsbWave",
                            ));
                        }
                    });
                });
            });
        self.stats.gui_repaint_active.store(false, Ordering::Relaxed);
    }
}
