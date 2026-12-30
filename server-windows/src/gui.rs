use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rounding, Sense, Stroke, Vec2};

use crate::adb::{self, AdbDevice, AudioRouteInfo, AudioRouteKind};
use crate::audio::{self, AudioCaptureHandle};
use crate::autostart;
use crate::config::{AppConfig, TransportMode};
use crate::diag_log;
use crate::fonts;
use crate::guide_scene::{self, GuideAnimState, GuideState};
use crate::i18n::{self, Key, Lang};
use crate::net_adapter;
use crate::network::NetworkServerHandle;
use crate::protocol::{MAX_TARGET_BUFFER_MS, MIN_TARGET_BUFFER_MS};
use crate::ring_queue::PacketQueue;
use crate::stats::SharedStats;
use crate::tray::{AppTray, TrayAction};
use crate::ui_style::{
    self, BannerKind, StepDotState, ACCENT_PURPLE, ACCENT_PURPLE_HOVER, BG_CARD, BG_CONTROL,
    BORDER_CARD, BORDER_CONTROL, GREEN_BTN, RED_BTN, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::update_check::{self, UpdateInfo};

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

impl StepStatuses {
    fn idle(lang: Lang) -> Self {
        Self {
            adapter: i18n::t(lang, Key::StatusWaiting).to_string(),
            adapter_state: StepDotState::Idle,
            ip: "--".to_string(),
            ip_state: StepDotState::Idle,
            service: "--".to_string(),
            service_state: StepDotState::Idle,
            connection: i18n::t(lang, Key::StatusDisconnected).to_string(),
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
    lang: Lang,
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

fn route_display_label(lang: Lang, route: &AudioRouteInfo) -> String {
    match route.kind {
        AudioRouteKind::Speaker => i18n::t(lang, Key::RouteSpeaker).to_string(),
        AudioRouteKind::Wired => i18n::t(lang, Key::RouteWired).to_string(),
        AudioRouteKind::UsbHeadset => i18n::t(lang, Key::RouteUsbHeadset).to_string(),
        AudioRouteKind::Bluetooth => i18n::t(lang, Key::RouteBluetooth).to_string(),
        AudioRouteKind::Unknown => {
            if route.raw_label.is_empty() {
                i18n::t(lang, Key::RouteUnknown).to_string()
            } else {
                route.raw_label.clone()
            }
        }
    }
}

pub struct AudioShareApp {
    config: AppConfig,
    lang: Lang,
    font_warning: Option<String>,
    stats: Arc<SharedStats>,
    queue: Arc<PacketQueue>,
    ui_state: Arc<Mutex<SharedUiState>>,
    recheck_signal: Arc<(Mutex<bool>, Condvar)>,
    network_handle: Option<NetworkServerHandle>,
    audio_handle: Option<AudioCaptureHandle>,
    orchestrator_in_flight: Arc<Mutex<bool>>,
    device_was_absent: bool,
    guide_skipped: bool,
    guide_force_open: bool,
    guide_anim: GuideAnimState,
    tray: Option<AppTray>,
    start_with_windows: bool,
    render_devices: Vec<String>,
    update_available: Arc<Mutex<Option<UpdateInfo>>>,
    avatar_tex: Option<egui::TextureHandle>,
    ia_bar_history: VecDeque<f32>,
    last_bar_sample: Instant,
    screenshot_path: Option<String>,
    shot_state_override: Option<String>,
    screenshot_frame: u32,
    screenshot_requested: bool,
}

impl AudioShareApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_minimized: bool) -> Self {
        let mut config = AppConfig::load();

        // Determine initial language: QA override -> saved config -> Windows locale -> English
        let shot_lang = std::env::var("USBWAVE_SHOT_LANG")
            .ok()
            .and_then(|s| Lang::from_code(&s));
        let initial_lang = if let Some(l) = shot_lang {
            l
        } else if let Some(saved) = config.language {
            saved
        } else {
            let detected = Lang::detect_windows_locale();
            config.language = Some(detected);
            config.save();
            detected
        };

        let (lang, font_warning) = match fonts::apply_fonts_for_lang(&cc.egui_ctx, initial_lang) {
            Ok(()) => (initial_lang, None),
            Err(missing) => {
                let _ = fonts::apply_fonts_for_lang(&cc.egui_ctx, Lang::En);
                (
                    Lang::En,
                    Some(format!(
                        "{} ({missing})",
                        i18n::t(Lang::En, Key::BannerFontFallback)
                    )),
                )
            }
        };

        let stats = Arc::new(SharedStats::new(config.target_buffer_ms, config.auto_adapt));
        stats
            .gain_pct
            .store(config.gain_pct as u32, Ordering::Relaxed);
        stats
            .silence_power_save
            .store(config.silence_power_save, Ordering::Relaxed);
        stats.set_capture_device(config.capture_device.clone());
        let queue = Arc::new(PacketQueue::new(12));
        let adb_path = adb::find_adb();
        let avatar_tex = ui_style::load_circular_avatar(&cc.egui_ctx);

        let ui_state = Arc::new(Mutex::new(SharedUiState {
            lang,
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
            steps: StepStatuses::idle(lang),
            pending_engine: None,
            app_enabled_adapter: None,
        }));

        let recheck_signal = Arc::new((Mutex::new(false), Condvar::new()));

        // Background poller on LOW-PRIORITY thread: ADB devices, audio route, and live USB Tethering IP
        // Runs every 2 s when idle/guide, every 4 s when streaming, and wakes immediately on "Verificar novamente".
        let poll_state = ui_state.clone();
        let poll_stats = stats.clone();
        let poll_signal = recheck_signal.clone();
        let ctx = cc.egui_ctx.clone();
        thread::Builder::new()
            .name("adb-poller".to_string())
            .spawn(move || {
                diag_log::set_current_thread_low_priority();
                let mut tick: u32 = 0;
                loop {
                    let streaming = poll_stats.client_connected.load(Ordering::Relaxed);
                    let sleep_ms = if streaming { 4000 } else { 2000 };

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
                            } else if ready_serial.is_none() {
                                st.audio_route = AudioRouteInfo::default();
                            }
                            st.detected_tether_ip = tether_ip;
                        }
                        poll_stats.adb_poll_active.store(false, Ordering::Relaxed);
                    }
                    tick = tick.wrapping_add(1);
                    ctx.request_repaint();

                    let (lock, cvar) = &*poll_signal;
                    let mut triggered = lock.lock().unwrap();
                    if !*triggered {
                        let res = cvar
                            .wait_timeout(triggered, Duration::from_millis(sleep_ms))
                            .unwrap();
                        triggered = res.0;
                    }
                    *triggered = false;
                }
            })
            .ok();

        let mut ia_bar_history = VecDeque::with_capacity(32);
        for _ in 0..30 {
            ia_bar_history.push_back(0.0);
        }

        let tray = if std::env::var("USBWAVE_SCREENSHOT").is_ok() {
            None
        } else {
            let t = AppTray::new(&cc.egui_ctx, lang);
            if start_minimized {
                if let Some(ref tr) = t {
                    tr.hidden_to_tray.store(true, Ordering::SeqCst);
                }
            }
            t
        };

        let start_with_windows = autostart::is_enabled();
        let render_devices = audio::list_render_devices();
        let update_available = Arc::new(Mutex::new(None));
        if config.check_updates && std::env::var("USBWAVE_SCREENSHOT").is_err() {
            update_check::spawn_check(update_available.clone());
        }

        Self {
            config,
            lang,
            font_warning,
            stats,
            queue,
            ui_state,
            recheck_signal,
            network_handle: None,
            audio_handle: None,
            orchestrator_in_flight: Arc::new(Mutex::new(false)),
            device_was_absent: false,
            guide_skipped: false,
            guide_force_open: false,
            guide_anim: GuideAnimState::new(GuideState::NoDevice),
            tray,
            start_with_windows,
            render_devices,
            update_available,
            avatar_tex,
            ia_bar_history,
            last_bar_sample: Instant::now(),
            screenshot_path: std::env::var("USBWAVE_SCREENSHOT").ok(),
            shot_state_override: std::env::var("USBWAVE_SHOT_STATE").ok(),
            screenshot_frame: 0,
            screenshot_requested: false,
        }
    }

    fn set_language(&mut self, ctx: &egui::Context, new_lang: Lang) {
        match fonts::apply_fonts_for_lang(ctx, new_lang) {
            Ok(()) => {
                self.lang = new_lang;
                self.font_warning = None;
                self.config.language = Some(new_lang);
                self.config.save();
            }
            Err(missing) => {
                let _ = fonts::apply_fonts_for_lang(ctx, Lang::En);
                self.lang = Lang::En;
                self.font_warning = Some(format!(
                    "{} ({missing})",
                    i18n::t(Lang::En, Key::BannerFontFallback)
                ));
                self.config.language = Some(Lang::En);
                self.config.save();
            }
        }
        let mut st = self.ui_state.lock().unwrap();
        st.lang = self.lang;
        if !st.user_wants_connected {
            st.steps = StepStatuses::idle(self.lang);
        }
    }

    fn trigger_immediate_recheck(&self) {
        let (lock, cvar) = &*self.recheck_signal;
        if let Ok(mut guard) = lock.lock() {
            *guard = true;
            cvar.notify_one();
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
                let ip = tether_ip.ok_or_else(|| "USB Tethering IP not detected".to_string())?;
                NetworkServerHandle::start_tether_client(
                    ip,
                    self.config.port,
                    self.queue.clone(),
                    self.stats.clone(),
                )?
            }
            TransportMode::UsbTetheringUdp => {
                let ip = tether_ip.ok_or_else(|| "USB Tethering IP not detected".to_string())?;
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
        let lang = self.lang;
        let adb_path = {
            let st = self.ui_state.lock().unwrap();
            st.adb_path.clone()
        };
        let Some(adb_path) = adb_path else {
            let mut st = self.ui_state.lock().unwrap();
            st.phase = ConnectionPhase::Error(i18n::t(lang, Key::BannerAdbMissing).to_string());
            return;
        };

        self.config.last_device_serial = Some(serial.clone());
        self.config.save();
        self.device_was_absent = false;
        self.guide_force_open = false;

        {
            let mut st = self.ui_state.lock().unwrap();
            st.user_wants_connected = true;
            st.active_serial = Some(serial.clone());
            st.active_mode = preferred_mode;
            st.active_ip = None;
            st.fallback_notice = None;
            st.pending_engine = None;
            st.phase = ConnectionPhase::Preparing(i18n::t(lang, Key::StatusPreparing).to_string());
            st.steps = StepStatuses {
                adapter: i18n::t(lang, Key::StatusCheckingAdapter).to_string(),
                adapter_state: StepDotState::Active,
                ip: i18n::t(lang, Key::StatusWaiting).to_string(),
                ip_state: StepDotState::Idle,
                service: i18n::t(lang, Key::StatusWaiting).to_string(),
                service_state: StepDotState::Idle,
                connection: i18n::t(lang, Key::StatusPreparing).to_string(),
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
                let lang = ui_state.lock().unwrap().lang;
                log_flow(&format!(
                    "=== AUTO CONNECT START (serial={serial} preferred={preferred_mode:?} port={port}) ==="
                ));

                let mut chosen_mode = preferred_mode;
                let mut resolved_ip: Option<String> = None;
                let mut fallback_msg: Option<String> = None;

                if preferred_mode == TransportMode::AdbReverse {
                    {
                        let mut st = ui_state.lock().unwrap();
                        st.steps.adapter = i18n::t(lang, Key::StatusAdapterIgnored).to_string();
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
                                st.steps.adapter =
                                    format!("{} ({})", i18n::t(lang, Key::StatusEnablingAdapter), a.name);
                                st.steps.adapter_state = StepDotState::Active;
                                st.phase = ConnectionPhase::Preparing(format!(
                                    "{} ({})",
                                    i18n::t(lang, Key::StatusEnablingAdapter),
                                    a.name
                                ));
                            }
                            match net_adapter::enable_adapter(&a.name) {
                                Ok(msg) => {
                                    log_flow(&format!("[STEP 1] Adaptador ativado: {msg}"));
                                    let mut st = ui_state.lock().unwrap();
                                    st.app_enabled_adapter = Some(a.name.clone());
                                    st.steps.adapter = format!("OK ({})", a.name);
                                    st.steps.adapter_state = StepDotState::Ok;
                                }
                                Err(err) => {
                                    log_flow(&format!("[STEP 1] Falha ao ativar adaptador: {err}"));
                                    let mut st = ui_state.lock().unwrap();
                                    st.steps.adapter = format!("Error ({})", a.name);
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
                            st.steps.adapter = i18n::t(lang, Key::StatusTryAdbTether).to_string();
                            st.steps.adapter_state = StepDotState::Active;
                            st.phase = ConnectionPhase::Preparing(
                                i18n::t(lang, Key::StatusTryAdbTether).to_string(),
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
                                i18n::t(lang, Key::StatusEnableTetherPhone).to_string();
                            st.steps.adapter_state = StepDotState::Active;
                            st.phase = ConnectionPhase::Preparing(
                                i18n::t(lang, Key::StatusEnableTetherPhone).to_string(),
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
                            st.steps.adapter = "OK (USB)".to_string();
                        }
                        st.steps.adapter_state = StepDotState::Ok;
                        st.steps.ip = format!("OK ({ip})");
                        st.steps.ip_state = StepDotState::Ok;
                        st.active_ip = Some(ip.clone());
                    } else {
                        log_flow("[STEP 4/FALLBACK] Ancoragem USB indisponível após 10s -> fallback para ADB Reverse+TCP.");
                        chosen_mode = TransportMode::AdbReverse;
                        fallback_msg = Some(i18n::t(lang, Key::BannerFallbackNotice).to_string());
                        let mut st = ui_state.lock().unwrap();
                        st.steps.adapter =
                            i18n::t(lang, Key::StatusAdapterUnavailable).to_string();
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
                    // If USB mode just toggled RNDIS, wait briefly for ADB to re-enumerate
                    for _ in 0..8 {
                        if let Ok(devs) = adb::list_devices(&adb_path) {
                            if devs.iter().any(|d| d.serial == serial && d.is_ready()) {
                                break;
                            }
                        }
                        thread::sleep(Duration::from_millis(400));
                    }
                    if chosen_mode == TransportMode::AdbReverse {
                        log_flow(&format!("[STEP 3] Configurando adb reverse tcp:{port}..."));
                        adb::setup_reverse(&adb_path, &serial, port)?;
                    }
                    {
                        let mut st = ui_state.lock().unwrap();
                        st.steps.service = i18n::t(lang, Key::StatusStartingService).to_string();
                        st.steps.service_state = StepDotState::Active;
                        st.phase = ConnectionPhase::Preparing(format!(
                            "{} ({mode_label})",
                            i18n::t(lang, Key::StatusStartingService)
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
                                st.steps.connection =
                                    i18n::t(lang, Key::StatusWaitingTelemetry).to_string();
                                st.steps.connection_state = StepDotState::Active;
                                st.phase = ConnectionPhase::WaitingForPhone;
                                st.pending_engine = Some(PendingEngineStart {
                                    mode: chosen_mode,
                                    tether_ip: resolved_ip,
                                });
                            }
                            Err(e) => {
                                log_flow(&format!("[ERROR] Falha na etapa 3: {e}"));
                                st.steps.service = format!("Error: {e}");
                                st.steps.service_state = StepDotState::Error;
                                st.steps.connection = "Error".to_string();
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
        let lang = self.lang;
        let (adb_path, serial) = {
            let mut st = self.ui_state.lock().unwrap();
            st.user_wants_connected = false;
            st.phase = ConnectionPhase::Idle;
            st.fallback_notice = None;
            st.pending_engine = None;
            st.active_ip = None;
            st.steps = StepStatuses::idle(lang);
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
        let lang = self.lang;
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
                st.steps.connection = format!("Error: {e}");
                st.steps.connection_state = StepDotState::Error;
            }
        }

        let client_connected = self.stats.client_connected.load(Ordering::Relaxed);
        let pps = self.stats.packets_per_sec.load(Ordering::Relaxed);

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

        if !user_wants_connected && self.config.auto_connect && self.shot_state_override.is_none() {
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
                    st.steps.connection = i18n::t(lang, Key::StatusCableUnplugged).to_string();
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
                st.steps.connection =
                    format!("{} ({pps} pkt/s)", i18n::t(lang, Key::StatusStreaming));
                st.steps.connection_state = StepDotState::Ok;
            } else if matches!(st.phase, ConnectionPhase::Streaming) {
                st.phase = ConnectionPhase::WaitingForPhone;
                st.steps.connection = i18n::t(lang, Key::StatusReconnecting).to_string();
                st.steps.connection_state = StepDotState::Active;
            }
        }
    }

    fn handle_tray_actions(&mut self, ctx: &egui::Context) {
        let actions = match self.tray {
            Some(ref t) => t.drain_actions(),
            None => return,
        };
        if actions.is_empty() {
            return;
        }
        for act in actions {
            match act {
                TrayAction::Show => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::ToggleConnect => {
                    let (wants, ready_serial) = {
                        let st = self.ui_state.lock().unwrap();
                        let ready = st
                            .devices
                            .iter()
                            .find(|d| d.is_ready())
                            .map(|d| d.serial.clone());
                        (st.user_wants_connected, ready)
                    };
                    if wants {
                        self.disconnect();
                        if let Some(ref t) = self.tray {
                            t.rehide_if_hidden();
                        }
                    } else if let Some(serial) = ready_serial {
                        let pref = self.config.transport_mode;
                        self.connect_device(serial, pref);
                        if let Some(ref t) = self.tray {
                            t.rehide_if_hidden();
                        }
                    } else {
                        if let Some(ref t) = self.tray {
                            t.hidden_to_tray.store(false, Ordering::SeqCst);
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
                TrayAction::Quit => {
                    if let Some(ref t) = self.tray {
                        t.allow_exit_now();
                    }
                    self.disconnect();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn render_header(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, showing_guide: bool) {
        let lang = self.lang;
        let lang_popup_id = ui.make_persistent_id("lang_selector_popup");

        ui.horizontal(|ui| {
            ui_style::draw_wave_logo(ui, 24.0);
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("UsbWave")
                    .size(20.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // 1. Globe language switcher (top-right corner)
                let globe_resp = ui_style::draw_globe_button(
                    ui,
                    i18n::t(lang, Key::TooltipChangeLang),
                );
                if globe_resp.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(lang_popup_id));
                }

                // 2. Guide (?) button to reopen or close guide
                let help_resp = ui_style::draw_help_button(
                    ui,
                    i18n::t(lang, Key::TooltipOpenGuide),
                );
                if help_resp.clicked() {
                    if showing_guide {
                        self.guide_force_open = false;
                        self.guide_skipped = true;
                    } else {
                        self.guide_force_open = true;
                        self.guide_skipped = false;
                    }
                }

                ui.add_space(4.0);

                // 3. Profile name + circular avatar
                ui.label(
                    egui::RichText::new("dunkeltrolll")
                        .size(12.5)
                        .color(Color32::from_rgb(212, 212, 216)),
                );
                ui.add_space(2.0);
                if let Some(ref tex) = self.avatar_tex {
                    ui.image((tex.id(), Vec2::splat(30.0)));
                }

                // Language dropdown popup anchored below the Globe button
                let mut picked: Option<Lang> = None;
                egui::popup_below_widget(
                    ui,
                    lang_popup_id,
                    &globe_resp,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(172.0);
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                        for candidate in Lang::ALL {
                            let selected = candidate == self.lang;
                            let text = egui::RichText::new(candidate.native_name())
                                .size(12.5)
                                .color(if selected { Color32::WHITE } else { TEXT_PRIMARY });
                            let btn = egui::Button::new(text)
                                .fill(if selected { ACCENT_PURPLE } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(6.0))
                                .min_size(Vec2::new(164.0, 26.0));
                            if ui.add(btn).clicked() {
                                picked = Some(candidate);
                            }
                        }
                    },
                );
                if let Some(chosen) = picked {
                    self.set_language(ctx, chosen);
                }
            });
        });
    }

    fn render_footer(&self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(i18n::t(lang, Key::FooterText))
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
    }

    fn render_guide_view(
        &mut self,
        ui: &mut egui::Ui,
        guide_state: GuideState,
        adb_missing: bool,
        ready_device: Option<AdbDevice>,
    ) {
        let lang = self.lang;

        if adb_missing {
            ui_style::banner(ui, BannerKind::Error, i18n::t(lang, Key::BannerAdbMissing));
        }

        if let Some(ref warn) = self.font_warning {
            ui_style::banner(ui, BannerKind::Warning, warn);
        }

        // Scrollable body so even verbose languages (DE, RU, JA) never clip at 480 px
        let footer_reserve = 30.0;
        let max_scroll_h = (ui.available_height() - footer_reserve).max(200.0);
        egui::ScrollArea::vertical()
            .max_height(max_scroll_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);

                // 1. Vector connection scene (Monitor with UsbWave wave <-> Thin USB cable <-> Phone)
                guide_scene::draw_connection_scene(ui, guide_state, &self.guide_anim);

                ui.add_space(6.0);

                // 2. Horizontal 4-node stepper with wrapped localized labels
                guide_scene::draw_horizontal_stepper(ui, lang, guide_state, &self.guide_anim);

                ui.add_space(12.0);

                // 3. Single active step detail panel (title, instruction, purple (i) + "Por quê:")
                guide_scene::draw_step_detail_panel(ui, lang, guide_state, &self.guide_anim);

                ui.add_space(14.0);

                // 4. Stacked action area for narrow 480 px window:
                //    - Ready + !auto_connect => full-width purple "Conectar" button
                //    - Not ready => full-width purple "Verificar novamente" button
                let show_connect_btn = guide_state == GuideState::Ready
                    && (!self.config.auto_connect || self.shot_state_override.is_some());

                if show_connect_btn {
                    let btn_w = ui.available_width();
                    let btn_h = 42.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
                    let fill = if resp.hovered() {
                        ACCENT_PURPLE_HOVER
                    } else {
                        ACCENT_PURPLE
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, Rounding::same(9.0), fill);
                    p.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        i18n::t(lang, Key::BtnConnect),
                        egui::FontId::proportional(14.5),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        if let Some(dev) = ready_device {
                            let pref = self.config.transport_mode;
                            self.connect_device(dev.serial, pref);
                        } else {
                            self.guide_skipped = true;
                            self.guide_force_open = false;
                        }
                    }
                } else if guide_state != GuideState::Ready {
                    let btn_w = ui.available_width();
                    let btn_h = 42.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
                    let fill = if resp.hovered() {
                        ACCENT_PURPLE_HOVER
                    } else {
                        ACCENT_PURPLE
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, Rounding::same(9.0), fill);
                    p.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        i18n::t(lang, Key::BtnRecheck),
                        egui::FontId::proportional(14.5),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        self.trigger_immediate_recheck();
                    }
                }

                ui.add_space(10.0);

                // Auto-connect checkbox (existing config option)
                let mut auto = if self.shot_state_override.as_deref() == Some("ready") {
                    false
                } else {
                    self.config.auto_connect
                };
                if ui_style::purple_checkbox(
                    ui,
                    &mut auto,
                    i18n::t(lang, Key::CheckAutoConnect),
                ) {
                    self.config.auto_connect = auto;
                    self.config.save();
                }

                ui.add_space(6.0);

                // Centered "Pular guia" link
                ui.vertical_centered(|ui| {
                    let skip = ui.add(
                        egui::Label::new(
                            egui::RichText::new(i18n::t(lang, Key::LinkSkipGuide))
                                .size(12.0)
                                .color(TEXT_SECONDARY)
                                .underline(),
                        )
                        .sense(Sense::click()),
                    );
                    if skip.clicked() {
                        self.guide_skipped = true;
                        self.guide_force_open = false;
                    }
                });
            });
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
        if let Some(ref tray) = self.tray {
            tray.ensure_hwnd_captured();
        }
        self.handle_tray_actions(ctx);
        self.tick_state_machine();

        // Intercept window close (X) -> hide to system tray via Win32 ShowWindow(SW_HIDE)
        let exit_allowed = self.tray.as_ref().map(|t| t.is_exit_allowed()).unwrap_or(true);
        if ctx.input(|i| i.viewport().close_requested()) && !exit_allowed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Some(ref tray) = self.tray {
                tray.hide_to_tray();
            }
        }

        // Sync system tray tooltip & menu labels (only updates Win32 menu when state/lang changes)
        if let Some(ref mut tray) = self.tray {
            let conn = self.stats.client_connected.load(Ordering::Relaxed);
            let wants = self.ui_state.lock().unwrap().user_wants_connected;
            tray.sync(self.lang, conn, wants);
        }

        // While hidden in system tray, skip UI drawing completely to save 100% GPU/CPU
        let is_hidden = self.tray.as_ref().map(|t| t.is_hidden()).unwrap_or(false);
        if is_hidden && !exit_allowed {
            self.stats.gui_repaint_active.store(false, Ordering::Relaxed);
            return;
        }

        // Optional automated 1:1 OpenGL screenshot capture when USBWAVE_SCREENSHOT env var is set
        if let Some(ref path) = self.screenshot_path.clone() {
            self.screenshot_frame += 1;
            let connected_now = self.stats.client_connected.load(Ordering::Relaxed);
            let ready_for_shot = if self.shot_state_override.is_some() {
                self.screenshot_frame >= 18
            } else {
                self.screenshot_frame >= 160 || (connected_now && self.screenshot_frame >= 60)
            };
            if !self.screenshot_requested && ready_for_shot {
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
                        if self.shot_state_override.is_some() {
                            if let Some(ref t) = self.tray {
                                t.allow_exit_now();
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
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

        // Determine live onboarding state (with optional QA override for screenshots)
        let guide_state = if let Some(ref ov) = self.shot_state_override {
            match ov.as_str() {
                "no_device" => GuideState::NoDevice,
                "unauthorized" => GuideState::Unauthorized,
                "no_tether" => GuideState::NoTethering,
                "bluetooth" => GuideState::Bluetooth,
                "ready" => GuideState::Ready,
                "main" => GuideState::Ready,
                _ => GuideState::NoDevice,
            }
        } else if ready_device.is_none() {
            if any_device.is_some() {
                GuideState::Unauthorized
            } else {
                GuideState::NoDevice
            }
        } else if detected_tether_ip.is_none() {
            GuideState::NoTethering
        } else if audio_route.is_bluetooth {
            GuideState::Bluetooth
        } else {
            GuideState::Ready
        };

        self.guide_anim.update_state(guide_state);

        // If auto-connect is enabled and everything is ready, connect automatically
        if guide_state == GuideState::Ready
            && self.config.auto_connect
            && !user_wants_connected
            && !connected
            && self.shot_state_override.is_none()
        {
            if let Some(ref dev) = ready_device {
                let pref = self.config.transport_mode;
                self.connect_device(dev.serial.clone(), pref);
            }
        }

        let showing_guide = if let Some(ref ov) = self.shot_state_override {
            ov != "main"
        } else if self.guide_force_open {
            true
        } else {
            !user_wants_connected && !connected && !self.guide_skipped
        };

        // Strict performance repaint policy:
        // - Guide screen + focused + active animation => ~30 fps (33 ms)
        // - Main screen during streaming => minimal repaint (~8 fps / 120 ms), zero animations
        // - Idle / unfocused => 250 ms
        let focused = ctx.input(|i| i.focused);
        let repaint_ms = if showing_guide
            && self.guide_anim.needs_continuous_repaint(guide_state, focused)
        {
            33
        } else if connected {
            120
        } else {
            250
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        let lang = self.lang;
        let device_short_name = any_device
            .as_ref()
            .map(|d| {
                if d.model.is_empty() {
                    d.serial.clone()
                } else {
                    d.model.replace('_', " ")
                }
            })
            .unwrap_or_else(|| i18n::t(lang, Key::NoUsbDevice).to_string());

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(ui_style::BG_WINDOW)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 7.5);

                // 1. HEADER: [Wave Logo + UsbWave] ... [Avatar + dunkeltrolll + ? + Globe]
                self.render_header(ctx, ui, showing_guide);

                if showing_guide {
                    self.render_guide_view(ui, guide_state, adb_path.is_none(), ready_device);
                    self.render_footer(ctx, ui);
                    return;
                }

                // 2. STATUS / ALERT BANNERS
                if let Some(upd) = self.update_available.lock().ok().and_then(|g| g.clone()) {
                    egui::Frame::none()
                        .fill(Color32::from_rgb(28, 22, 48))
                        .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} {}",
                                        i18n::t(lang, Key::BannerUpdateAvailable),
                                        upd.latest_tag
                                    ))
                                    .size(12.0)
                                    .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let link = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new("GitHub")
                                                .size(12.0)
                                                .strong()
                                                .color(ui_style::ACCENT_PURPLE_SOFT)
                                                .underline(),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if link.clicked() {
                                        ctx.open_url(egui::OpenUrl::new_tab(&upd.release_url));
                                    }
                                });
                            });
                        });
                }

                if adb_path.is_none() {
                    ui_style::banner(ui, BannerKind::Error, i18n::t(lang, Key::BannerAdbMissing));
                }

                if let Some(ref warn) = self.font_warning {
                    ui_style::banner(ui, BannerKind::Warning, warn);
                }

                if connected {
                    ui_style::banner(
                        ui,
                        BannerKind::Success,
                        &format!(
                            "{} {device_short_name}",
                            i18n::t(lang, Key::BannerConnectedWith)
                        ),
                    );
                } else if let ConnectionPhase::Error(ref err) = phase {
                    ui_style::banner(ui, BannerKind::Error, err);
                } else if let ConnectionPhase::Preparing(ref msg) = phase {
                    ui_style::banner(ui, BannerKind::Warning, msg);
                }

                if audio_route.is_bluetooth {
                    ui_style::banner(ui, BannerKind::Warning, i18n::t(lang, Key::BannerBtWarning));
                }

                if let Some(ref notice) = fallback_notice {
                    ui_style::banner(ui, BannerKind::Warning, notice);
                    if let Some(ref tip) = detected_tether_ip {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({tip})",
                                    i18n::t(lang, Key::BannerTetherDetected)
                                ))
                                .size(12.0)
                                .color(ui_style::GREEN_DOT),
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(i18n::t(lang, Key::BtnSwitchTetherUdp))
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

                // Scrollable main content so all controls fit cleanly on any screen height
                let footer_reserve = 28.0;
                let max_main_h = (ui.available_height() - footer_reserve).max(200.0);
                egui::ScrollArea::vertical()
                    .id_salt("main_scroll")
                    .max_height(max_main_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 7.0);

                // 3. CARD 1 — DEVICE
                ui_style::card(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    ui.horizontal(|ui| {
                        ui_style::draw_phone_icon(ui);
                        ui.label(
                            egui::RichText::new(i18n::t(lang, Key::CardDevice))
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
                                i18n::t(lang, Key::ModeAdbFallback)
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
                        i18n::t(lang, Key::MmapActive)
                    } else {
                        i18n::t(lang, Key::MmapInactive)
                    };
                    let route_lbl = route_display_label(lang, &audio_route);
                    let route_line = if burst > 0 {
                        format!(
                            "{}: {} · Oboe burst={} ({:.1} ms) · {}",
                            i18n::t(lang, Key::LabelAudioRoute),
                            route_lbl,
                            burst,
                            burst as f32 / 48.0,
                            mmap_str
                        )
                    } else {
                        format!(
                            "{}: {} · Oboe: --",
                            i18n::t(lang, Key::LabelAudioRoute),
                            route_lbl
                        )
                    };

                    ui.label(
                        egui::RichText::new(format!("{}: {mode_str}", i18n::t(lang, Key::LabelMode)))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                    ui.label(
                        egui::RichText::new(format!("{}: {ip_display}", i18n::t(lang, Key::LabelIp)))
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(route_line).size(12.0).color(TEXT_SECONDARY),
                        )
                        .wrap(),
                    );
                });

                // 4. CARD 2 — CONNECTION STEPS (4-column dots)
                ui_style::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui_style::draw_nodes_icon(ui);
                        ui.label(
                            egui::RichText::new(i18n::t(lang, Key::CardSteps))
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
                            i18n::t(lang, Key::StepAdapter),
                            &steps.adapter,
                        );
                        ui_style::status_dot(
                            &mut cols[1],
                            steps.ip_state,
                            i18n::t(lang, Key::StepPhoneIp),
                            &steps.ip,
                        );
                        ui_style::status_dot(
                            &mut cols[2],
                            steps.service_state,
                            i18n::t(lang, Key::StepService),
                            &steps.service,
                        );
                        ui_style::status_dot(
                            &mut cols[3],
                            steps.connection_state,
                            i18n::t(lang, Key::StepConnection),
                            &steps.connection,
                        );
                    });
                });

                // 5. SEGMENTED TRANSPORT TABS
                {
                    let total_w = ui.available_width();
                    let bar_h = 36.0;
                    let (bar_rect, _) =
                        ui.allocate_exact_size(Vec2::new(total_w, bar_h), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(bar_rect, Rounding::same(9.0), BG_CARD);
                    p.rect_stroke(bar_rect, Rounding::same(9.0), Stroke::new(1.0_f32, BORDER_CARD));

                    let inner = bar_rect.shrink(3.0);
                    let seg_w = inner.width() / 3.0;
                    let modes = [
                        (TransportMode::UsbTetheringUdp, i18n::t(lang, Key::TabTetherUdp)),
                        (TransportMode::UsbTethering, i18n::t(lang, Key::TabTetherTcp)),
                        (TransportMode::AdbReverse, i18n::t(lang, Key::TabAdbTcp)),
                    ];
                    for (i, (m, lbl)) in modes.iter().enumerate() {
                        let seg_rect = egui::Rect::from_min_max(
                            Pos2::new(inner.left() + i as f32 * seg_w, inner.top()),
                            Pos2::new(inner.left() + (i + 1) as f32 * seg_w, inner.bottom()),
                        );
                        let resp = ui.interact(
                            seg_rect,
                            ui.id().with(("seg_tab", i)),
                            if !user_wants_connected {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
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
                            egui::FontId::proportional(12.0),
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
                    let label = i18n::t(lang, Key::BtnDisconnect);
                    let galley = p.layout_no_wrap(
                        label.to_string(),
                        egui::FontId::proportional(15.0),
                        Color32::WHITE,
                    );
                    let text_w = galley.size().x;
                    let sq = egui::Rect::from_center_size(
                        Pos2::new(cx - text_w * 0.5 - 12.0, cy),
                        Vec2::splat(10.0),
                    );
                    p.rect_filled(sq, Rounding::same(1.5), Color32::WHITE);
                    p.galley(
                        Pos2::new(cx - text_w * 0.5 + 6.0, cy - galley.size().y * 0.5),
                        galley,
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
                    let label = i18n::t(lang, Key::BtnConnect);
                    let galley =
                        p.layout_no_wrap(label.to_string(), egui::FontId::proportional(15.0), fg);
                    let text_w = galley.size().x;
                    let tri_x = cx - text_w * 0.5 - 14.0;
                    let tri = vec![
                        Pos2::new(tri_x, cy - 5.5),
                        Pos2::new(tri_x, cy + 5.5),
                        Pos2::new(tri_x + 10.0, cy),
                    ];
                    p.add(egui::Shape::convex_polygon(tri, fg, Stroke::NONE));
                    p.galley(
                        Pos2::new(cx - text_w * 0.5 + 6.0, cy - galley.size().y * 0.5),
                        galley,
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
                if ui_style::purple_checkbox(ui, &mut auto, i18n::t(lang, Key::CheckAutoConnect)) {
                    self.config.auto_connect = auto;
                    self.config.save();
                }

                // 8. CARD 3 — BUFFER TARGET
                ui_style::card(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    let phone_target_ms =
                        self.stats.phone_target_us.load(Ordering::Relaxed) as f32 / 1000.0;
                    let adaptive_on = self.config.auto_adapt;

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
                            egui::RichText::new(i18n::t(lang, Key::CardBufferTarget))
                                .size(13.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let val_text = if adaptive_on {
                                if connected {
                                    format!(
                                        "{}: {:.0} ms",
                                        i18n::t(lang, Key::TargetAdaptiveActive),
                                        phone_target_ms
                                    )
                                } else {
                                    i18n::t(lang, Key::TargetAdaptiveAuto).to_string()
                                }
                            } else {
                                format!(
                                    "{}: {} ms",
                                    i18n::t(lang, Key::TargetManual),
                                    display_target
                                )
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
                    if ui_style::purple_checkbox(
                        ui,
                        &mut adapt,
                        i18n::t(lang, Key::CheckAdaptiveTarget),
                    ) {
                        self.config.auto_adapt = adapt;
                        if !adapt && connected && phone_target_ms >= 6.0 {
                            self.config.target_buffer_ms = (phone_target_ms.round() as u16)
                                .clamp(MIN_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS);
                            self.stats.set_desired_target_ms(self.config.target_buffer_ms);
                        }
                        self.config.save();
                        self.stats.set_auto_adapt(adapt);
                    }

                    ui.add_space(4.0);

                    // Windows capture device selector (hot-swaps WASAPI loopback on change)
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{}:", i18n::t(lang, Key::LabelCaptureDevice)))
                                .size(11.8)
                                .color(TEXT_SECONDARY),
                        );
                        let selected_lbl = self
                            .config
                            .capture_device
                            .as_deref()
                            .unwrap_or_else(|| i18n::t(lang, Key::CaptureDeviceDefault));
                        let combo = egui::ComboBox::from_id_salt("capture_dev_combo")
                            .width((ui.available_width() - 8.0).max(140.0))
                            .selected_text(egui::RichText::new(selected_lbl).size(11.8));
                        let resp = combo.show_ui(ui, |ui| {
                            let def_lbl = i18n::t(lang, Key::CaptureDeviceDefault);
                            if ui
                                .selectable_label(self.config.capture_device.is_none(), def_lbl)
                                .clicked()
                            {
                                self.config.capture_device = None;
                                self.config.save();
                                self.stats.set_capture_device(None);
                            }
                            for dev_name in &self.render_devices {
                                let is_sel =
                                    self.config.capture_device.as_deref() == Some(dev_name.as_str());
                                if ui.selectable_label(is_sel, dev_name).clicked() {
                                    self.config.capture_device = Some(dev_name.clone());
                                    self.config.save();
                                    self.stats.set_capture_device(Some(dev_name.clone()));
                                }
                            }
                        });
                        if resp.response.clicked() {
                            self.render_devices = audio::list_render_devices();
                        }
                    });

                    // Stream gain slider (0%..=150%) + subtle VU meter bar
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{}: {}%",
                                i18n::t(lang, Key::LabelGain),
                                self.config.gain_pct
                            ))
                            .size(11.8)
                            .color(TEXT_SECONDARY),
                        );
                        let mut g = self.config.gain_pct;
                        if ui_style::purple_slider(ui, &mut g, 0, 150, true) {
                            self.config.gain_pct = g;
                            self.config.save();
                            self.stats.gain_pct.store(g as u32, Ordering::Relaxed);
                        }
                    });

                    let vu_pct = if connected {
                        self.stats.audio_level_pct.load(Ordering::Relaxed)
                    } else {
                        0
                    };
                    let in_silence = connected && self.stats.in_silence_sleep.load(Ordering::Relaxed);
                    ui_style::vu_meter_bar(
                        ui,
                        vu_pct,
                        in_silence,
                        i18n::t(lang, Key::SignalSilence),
                    );
                    if in_silence {
                        ui.label(
                            egui::RichText::new(i18n::t(lang, Key::SignalSilence))
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    }

                    let mut silence_save = self.config.silence_power_save;
                    if ui_style::purple_checkbox(
                        ui,
                        &mut silence_save,
                        i18n::t(lang, Key::CheckSilenceSave),
                    ) {
                        self.config.silence_power_save = silence_save;
                        self.config.save();
                        self.stats
                            .silence_power_save
                            .store(silence_save, Ordering::Relaxed);
                    }

                    let mut start_win = self.start_with_windows;
                    if ui_style::purple_checkbox(
                        ui,
                        &mut start_win,
                        i18n::t(lang, Key::CheckStartWindows),
                    ) {
                        if autostart::set_enabled(start_win) {
                            self.start_with_windows = start_win;
                        }
                    }
                });

                // 9. CARD 4 — LIVE STATS
                ui_style::card(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    ui.horizontal(|ui| {
                        ui_style::draw_bars_icon(ui);
                        ui.label(
                            egui::RichText::new(i18n::t(lang, Key::CardLiveStats))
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
                                egui::RichText::new(i18n::t(lang, Key::LabelEstLatency))
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                            let cap_ms =
                                self.stats.capture_latency_us.load(Ordering::Relaxed) as f32
                                    / 1000.0;
                            let out_ms =
                                self.stats.phone_output_latency_us.load(Ordering::Relaxed) as f32
                                    / 1000.0;
                            let brk = if connected {
                                format!(
                                    "Cap ~{cap_ms:.0} + Buf {phone_buf_ms:.0} + Oboe {out_ms:.0} ms"
                                )
                            } else {
                                i18n::t(lang, Key::LatencyBreakdownIdle).to_string()
                            };
                            ui.label(egui::RichText::new(brk).size(10.0).color(TEXT_MUTED));
                        });

                        cols[1].spacing_mut().item_spacing = Vec2::new(4.0, 2.5);
                        ui_style::stat_row(
                            &mut cols[1],
                            i18n::t(lang, Key::StatPacketsPerSec),
                            &if connected {
                                format!("{pps}")
                            } else {
                                "--".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            i18n::t(lang, Key::StatPhoneBuffer),
                            &if connected {
                                format!("{phone_buf_ms:.1} ms")
                            } else {
                                "-- ms".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            i18n::t(lang, Key::StatUnderruns),
                            &if connected {
                                format!("{underruns}")
                            } else {
                                "--".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            i18n::t(lang, Key::StatDrops),
                            &if connected {
                                format!("{pc_drops} / {phone_drops}")
                            } else {
                                "--".to_string()
                            },
                        );
                        ui_style::stat_row(
                            &mut cols[1],
                            i18n::t(lang, Key::StatLost),
                            &if connected {
                                format!("{seq_lost} (ooo: {seq_ooo})")
                            } else {
                                "--".to_string()
                            },
                        );
                    });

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
                        i18n::t(lang, Key::HistRxTitle),
                        rx_p99,
                        rx_max,
                        rx_h,
                        ACCENT_PURPLE,
                        connected,
                    );
                    ui.add_space(2.0);
                    ui_style::bucket_histogram(
                        ui,
                        i18n::t(lang, Key::HistTxTitle),
                        tx_p99,
                        tx_max,
                        tx_h,
                        Color32::from_rgb(99, 102, 241),
                        connected,
                    );
                });
                }); // end main_scroll

                // 10. FOOTER
                self.render_footer(ctx, ui);
            });
        self.stats.gui_repaint_active.store(false, Ordering::Relaxed);
    }
}
