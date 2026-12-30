use std::collections::VecDeque;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WM_CLOSE,
};

use crate::i18n::{self, Key, Lang};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    ToggleConnect,
    Quit,
}

pub struct AppTray {
    tray: TrayIcon,
    icon_idle: Icon,
    icon_connected: Icon,
    status_item: MenuItem,
    open_item: MenuItem,
    toggle_item: MenuItem,
    log_item: MenuItem,
    quit_item: MenuItem,
    actions: Arc<Mutex<VecDeque<TrayAction>>>,
    hwnd: Arc<AtomicIsize>,
    pub hidden_to_tray: Arc<AtomicBool>,
    pub allow_exit: Arc<AtomicBool>,
    last_lang: Lang,
    last_connected: bool,
    last_wants_connected: bool,
}

fn load_tray_icons() -> Option<(Icon, Icon)> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let base = image::imageops::resize(&img, 32, 32, image::imageops::FilterType::Lanczos3);
    let icon_idle = Icon::from_rgba(base.clone().into_raw(), 32, 32).ok()?;

    // Draw a crisp green status dot with dark outline in the bottom-right corner
    let mut connected = base;
    let cx = 25.0_f32;
    let cy = 25.0_f32;
    for (x, y, px) in connected.enumerate_pixels_mut() {
        let dx = x as f32 - cx;
        let dy = y as f32 - cy;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist <= 4.6 {
            px.0 = [34, 197, 94, 255]; // #22C55E green
        } else if dist <= 6.2 {
            px.0 = [14, 12, 21, 255]; // dark outline for contrast
        }
    }
    let icon_connected = Icon::from_rgba(connected.into_raw(), 32, 32).ok()?;
    Some((icon_idle, icon_connected))
}

pub fn open_logs_folder() {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("UsbWave");
    let _ = std::fs::create_dir_all(&base);
    let flow_log = base.join("flow.log");
    let target = if flow_log.exists() { flow_log } else { base };
    let _ = Command::new("explorer.exe")
        .arg(target)
        .creation_flags(0x0800_0000)
        .spawn();
}

struct EnumCtx {
    pid: u32,
    found: isize,
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumCtx);
    let mut win_pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut win_pid);
    if win_pid == ctx.pid && IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
        ctx.found = hwnd as isize;
        return 0; // stop enumeration
    }
    1
}

fn find_own_main_hwnd() -> isize {
    let mut ctx = EnumCtx {
        pid: unsafe { GetCurrentProcessId() },
        found: 0,
    };
    unsafe {
        EnumWindows(Some(enum_windows_cb), &mut ctx as *mut EnumCtx as LPARAM);
    }
    ctx.found
}

fn show_window_win32(hwnd_raw: isize, activate: bool) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as HWND;
    unsafe {
        if activate {
            ShowWindow(hwnd, SW_RESTORE);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        } else {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

pub fn hide_window_win32(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        ShowWindow(hwnd_raw as HWND, SW_HIDE);
    }
}

impl AppTray {
    pub fn new(ctx: &egui::Context, lang: Lang) -> Option<Self> {
        let (icon_idle, icon_connected) = load_tray_icons()?;

        let status_text = i18n::t(lang, Key::TrayDisconnected);
        let status_item = MenuItem::new(status_text, false, None);
        let open_item = MenuItem::new(i18n::t(lang, Key::TrayOpen), true, None);
        let toggle_item = MenuItem::new(i18n::t(lang, Key::BtnConnect), true, None);
        let log_item = MenuItem::new(i18n::t(lang, Key::TrayOpenLog), true, None);
        let quit_item = MenuItem::new(i18n::t(lang, Key::TrayQuit), true, None);

        let menu = Menu::new();
        let _ = menu.append(&status_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&open_item);
        let _ = menu.append(&toggle_item);
        let _ = menu.append(&log_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(status_text)
            .with_icon(icon_idle.clone())
            .with_menu_on_left_click(false)
            .build()
            .ok()?;

        let actions = Arc::new(Mutex::new(VecDeque::new()));
        let hwnd = Arc::new(AtomicIsize::new(0));
        let hidden_to_tray = Arc::new(AtomicBool::new(false));
        let allow_exit = Arc::new(AtomicBool::new(false));

        let open_id = open_item.id().clone();
        let toggle_id = toggle_item.id().clone();
        let log_id = log_item.id().clone();
        let quit_id = quit_item.id().clone();

        let actions_menu = actions.clone();
        let hwnd_menu = hwnd.clone();
        let hidden_menu = hidden_to_tray.clone();
        let allow_exit_menu = allow_exit.clone();
        let ctx_menu = ctx.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let h = hwnd_menu.load(Ordering::SeqCst);
            if ev.id == open_id {
                hidden_menu.store(false, Ordering::SeqCst);
                if let Ok(mut q) = actions_menu.lock() {
                    q.push_back(TrayAction::Show);
                }
                show_window_win32(h, true);
                ctx_menu.request_repaint();
            } else if ev.id == toggle_id {
                if let Ok(mut q) = actions_menu.lock() {
                    q.push_back(TrayAction::ToggleConnect);
                }
                // Wake eframe's update() loop if hidden (gui.rs will re-hide if still hidden_to_tray)
                if hidden_menu.load(Ordering::SeqCst) {
                    show_window_win32(h, false);
                }
                ctx_menu.request_repaint();
            } else if ev.id == log_id {
                // Works immediately even while window is hidden in tray
                open_logs_folder();
            } else if ev.id == quit_id {
                allow_exit_menu.store(true, Ordering::SeqCst);
                hidden_menu.store(false, Ordering::SeqCst);
                if let Ok(mut q) = actions_menu.lock() {
                    q.push_back(TrayAction::Quit);
                }
                if h != 0 {
                    show_window_win32(h, false);
                    unsafe {
                        PostMessageW(h as HWND, WM_CLOSE, 0 as WPARAM, 0 as LPARAM);
                    }
                }
                ctx_menu.request_repaint();
            }
        }));

        let actions_icon = actions.clone();
        let hwnd_icon = hwnd.clone();
        let hidden_icon = hidden_to_tray.clone();
        let ctx_icon = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            let should_show = matches!(
                ev,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if should_show {
                hidden_icon.store(false, Ordering::SeqCst);
                if let Ok(mut q) = actions_icon.lock() {
                    q.push_back(TrayAction::Show);
                }
                show_window_win32(hwnd_icon.load(Ordering::SeqCst), true);
                ctx_icon.request_repaint();
            }
        }));

        Some(Self {
            tray,
            icon_idle,
            icon_connected,
            status_item,
            open_item,
            toggle_item,
            log_item,
            quit_item,
            actions,
            hwnd,
            hidden_to_tray,
            allow_exit,
            last_lang: lang,
            last_connected: false,
            last_wants_connected: false,
        })
    }

    /// Captures the main visible Win32 HWND once so the tray handler can show/hide/close directly.
    pub fn ensure_hwnd_captured(&self) {
        if self.hwnd.load(Ordering::Relaxed) == 0 {
            let h = find_own_main_hwnd();
            if h != 0 {
                self.hwnd.store(h, Ordering::SeqCst);
            }
        }
    }

    pub fn hide_to_tray(&self) {
        self.ensure_hwnd_captured();
        self.hidden_to_tray.store(true, Ordering::SeqCst);
        hide_window_win32(self.hwnd.load(Ordering::SeqCst));
    }

    pub fn rehide_if_hidden(&self) {
        if self.hidden_to_tray.load(Ordering::SeqCst) {
            hide_window_win32(self.hwnd.load(Ordering::SeqCst));
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden_to_tray.load(Ordering::SeqCst)
    }

    pub fn is_exit_allowed(&self) -> bool {
        self.allow_exit.load(Ordering::SeqCst)
    }

    pub fn allow_exit_now(&self) {
        self.allow_exit.store(true, Ordering::SeqCst);
    }

    pub fn sync(&mut self, lang: Lang, connected: bool, user_wants_connected: bool) {
        if lang == self.last_lang
            && connected == self.last_connected
            && user_wants_connected == self.last_wants_connected
        {
            return;
        }
        let prev_connected = self.last_connected;
        self.last_lang = lang;
        self.last_connected = connected;
        self.last_wants_connected = user_wants_connected;

        if connected != prev_connected {
            let _ = self.tray.set_icon(Some(if connected {
                self.icon_connected.clone()
            } else {
                self.icon_idle.clone()
            }));
        }

        let status = if connected {
            i18n::t(lang, Key::TrayConnected)
        } else {
            i18n::t(lang, Key::TrayDisconnected)
        };
        self.status_item.set_text(status);
        let _ = self.tray.set_tooltip(Some(status));

        self.open_item.set_text(i18n::t(lang, Key::TrayOpen));
        self.toggle_item.set_text(if user_wants_connected {
            i18n::t(lang, Key::BtnDisconnect)
        } else {
            i18n::t(lang, Key::BtnConnect)
        });
        self.log_item.set_text(i18n::t(lang, Key::TrayOpenLog));
        self.quit_item.set_text(i18n::t(lang, Key::TrayQuit));
    }

    pub fn drain_actions(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        if let Ok(mut q) = self.actions.lock() {
            while let Some(a) = q.pop_front() {
                out.push(a);
            }
        }
        out
    }
}
