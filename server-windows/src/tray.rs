use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::i18n::{self, Key, Lang};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    ToggleConnect,
    OpenLog,
    Quit,
}

pub struct AppTray {
    tray: TrayIcon,
    status_item: MenuItem,
    open_item: MenuItem,
    toggle_item: MenuItem,
    log_item: MenuItem,
    quit_item: MenuItem,
    actions: Arc<Mutex<VecDeque<TrayAction>>>,
    last_lang: Lang,
    last_connected: bool,
    last_wants_connected: bool,
}

fn load_tray_icon() -> Option<Icon> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let resized = image::imageops::resize(&img, 32, 32, image::imageops::FilterType::Lanczos3);
    Icon::from_rgba(resized.into_raw(), 32, 32).ok()
}

impl AppTray {
    pub fn new(ctx: &egui::Context, lang: Lang) -> Option<Self> {
        let icon = load_tray_icon()?;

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
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .ok()?;

        let actions = Arc::new(Mutex::new(VecDeque::new()));

        let open_id = open_item.id().clone();
        let toggle_id = toggle_item.id().clone();
        let log_id = log_item.id().clone();
        let quit_id = quit_item.id().clone();

        let actions_menu = actions.clone();
        let ctx_menu = ctx.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let action = if ev.id == open_id {
                Some(TrayAction::Show)
            } else if ev.id == toggle_id {
                Some(TrayAction::ToggleConnect)
            } else if ev.id == log_id {
                Some(TrayAction::OpenLog)
            } else if ev.id == quit_id {
                Some(TrayAction::Quit)
            } else {
                None
            };

            if let Some(act) = action {
                if let Ok(mut q) = actions_menu.lock() {
                    q.push_back(act);
                }
                if matches!(act, TrayAction::Show | TrayAction::Quit) {
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                ctx_menu.request_repaint();
            }
        }));

        let actions_icon = actions.clone();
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
                if let Ok(mut q) = actions_icon.lock() {
                    q.push_back(TrayAction::Show);
                }
                ctx_icon.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx_icon.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx_icon.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx_icon.request_repaint();
            }
        }));

        Some(Self {
            tray,
            status_item,
            open_item,
            toggle_item,
            log_item,
            quit_item,
            actions,
            last_lang: lang,
            last_connected: false,
            last_wants_connected: false,
        })
    }

    pub fn sync(&mut self, lang: Lang, connected: bool, user_wants_connected: bool) {
        if lang == self.last_lang
            && connected == self.last_connected
            && user_wants_connected == self.last_wants_connected
        {
            return;
        }
        self.last_lang = lang;
        self.last_connected = connected;
        self.last_wants_connected = user_wants_connected;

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
