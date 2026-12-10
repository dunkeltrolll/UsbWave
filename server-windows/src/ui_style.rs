use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

// UsbWave Mockup Palette
pub const BG_WINDOW: Color32 = Color32::from_rgb(14, 12, 21); // #0E0C15
pub const BG_CARD: Color32 = Color32::from_rgb(22, 20, 31); // #16141F
pub const BG_CONTROL: Color32 = Color32::from_rgb(30, 27, 46); // #1E1B2E
pub const BORDER_CARD: Color32 = Color32::from_rgb(37, 34, 54); // #252236
pub const BORDER_CONTROL: Color32 = Color32::from_rgb(52, 47, 74); // #342F4A

pub const ACCENT_PURPLE: Color32 = Color32::from_rgb(139, 92, 246); // #8B5CF6
pub const ACCENT_PURPLE_HOVER: Color32 = Color32::from_rgb(156, 114, 250);
pub const ACCENT_PURPLE_SOFT: Color32 = Color32::from_rgb(167, 139, 250); // #A78BFA

pub const GREEN_BTN: Color32 = Color32::from_rgb(39, 168, 87); // #27A857
pub const GREEN_DOT: Color32 = Color32::from_rgb(34, 197, 94); // #22C55E
pub const GREEN_BANNER_BG: Color32 = Color32::from_rgb(16, 43, 25); // #102B19
pub const GREEN_BANNER_BORDER: Color32 = Color32::from_rgb(34, 136, 72); // #228848

pub const RED_BTN: Color32 = Color32::from_rgb(214, 59, 67); // #D63B43
pub const RED_BANNER_BG: Color32 = Color32::from_rgb(56, 20, 24);
pub const RED_BANNER_BORDER: Color32 = Color32::from_rgb(140, 45, 52);
pub const RED_TEXT: Color32 = Color32::from_rgb(252, 165, 165);

pub const AMBER_BANNER_BG: Color32 = Color32::from_rgb(42, 33, 18); // #2A2112
pub const AMBER_BANNER_BORDER: Color32 = Color32::from_rgb(110, 83, 32); // #6E5320
pub const AMBER_TEXT: Color32 = Color32::from_rgb(245, 183, 59); // #F5B73B

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(243, 244, 246); // #F3F4F6
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 170); // #A1A1AA
pub const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 122); // #71717A

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepDotState {
    Idle,
    Active,
    Ok,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Success,
    Warning,
    Error,
}

pub fn setup_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.window_margin = egui::Margin::same(14.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.slider_width = 240.0;
    style.spacing.icon_width = 16.0;
    style.spacing.icon_spacing = 8.0;

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_WINDOW;
    visuals.panel_fill = BG_WINDOW;
    visuals.extreme_bg_color = BG_CONTROL;
    visuals.faint_bg_color = BG_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);

    visuals.selection.bg_fill = ACCENT_PURPLE;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_CARD);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_CONTROL);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 37, 64);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(42, 37, 64);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_PURPLE_SOFT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = ACCENT_PURPLE;
    visuals.widgets.active.weak_bg_fill = ACCENT_PURPLE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    style.visuals = visuals;
    ctx.set_style(style);
}

pub fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_CARD))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(13.0, 9.5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

pub fn banner(ui: &mut egui::Ui, kind: BannerKind, text: &str) {
    let (bg, border, fg) = match kind {
        BannerKind::Success => (GREEN_BANNER_BG, GREEN_BANNER_BORDER, TEXT_PRIMARY),
        BannerKind::Warning => (AMBER_BANNER_BG, AMBER_BANNER_BORDER, AMBER_TEXT),
        BannerKind::Error => (RED_BANNER_BG, RED_BANNER_BORDER, RED_TEXT),
    };

    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                let p = ui.painter();
                let c = rect.center();
                match kind {
                    BannerKind::Success => {
                        p.circle_filled(c, 8.5, GREEN_DOT);
                        draw_check(p, c, 4.2, BG_WINDOW);
                    }
                    BannerKind::Warning => {
                        p.circle_filled(c, 8.5, AMBER_TEXT);
                        p.line_segment(
                            [Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 0.8)],
                            Stroke::new(2.0, BG_WINDOW),
                        );
                        p.circle_filled(Pos2::new(c.x, c.y + 4.0), 1.2, BG_WINDOW);
                    }
                    BannerKind::Error => {
                        p.circle_filled(c, 8.5, RED_BTN);
                        draw_cross(p, c, 3.6, Color32::WHITE);
                    }
                }
                ui.add_space(2.0);
                ui.add(egui::Label::new(egui::RichText::new(text).color(fg).size(12.5)).wrap());
            });
        });
}

pub fn status_dot(ui: &mut egui::Ui, state: StepDotState, label: &str, detail: &str) {
    ui.vertical_centered(|ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        let p = ui.painter();
        let c = rect.center();
        match state {
            StepDotState::Ok => {
                p.circle_filled(c, 8.5, GREEN_DOT);
                draw_check(p, c, 4.2, BG_WINDOW);
            }
            StepDotState::Active => {
                p.circle_filled(c, 8.5, AMBER_TEXT);
                p.circle_filled(c, 3.0, BG_WINDOW);
            }
            StepDotState::Error => {
                p.circle_filled(c, 8.5, RED_BTN);
                draw_cross(p, c, 3.6, Color32::WHITE);
            }
            StepDotState::Idle => {
                p.circle_filled(c, 8.5, Color32::from_rgb(55, 52, 74));
                p.circle_filled(c, 3.0, TEXT_MUTED);
            }
        }
        ui.add_space(3.0);
        let lbl_resp = ui.label(egui::RichText::new(label).size(11.5).color(TEXT_PRIMARY));
        if !detail.is_empty() {
            resp.on_hover_text(detail);
            lbl_resp.on_hover_text(detail);
        }
    });
}

pub fn stat_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("{label}:")).size(12.0).color(TEXT_SECONDARY));
        ui.label(egui::RichText::new(value).size(12.0).color(TEXT_PRIMARY));
    });
}

pub fn purple_checkbox(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
        if resp.clicked() {
            *checked = !*checked;
            changed = true;
        }
        let p = ui.painter();
        if *checked {
            p.rect_filled(rect, Rounding::same(4.0), ACCENT_PURPLE);
            draw_check(p, rect.center(), 4.0, Color32::WHITE);
        } else {
            p.rect_filled(rect, Rounding::same(4.0), BG_CONTROL);
            p.rect_stroke(
                rect,
                Rounding::same(4.0),
                Stroke::new(1.2, if resp.hovered() { ACCENT_PURPLE_SOFT } else { BORDER_CONTROL }),
            );
        }
        let lbl = ui.add(
            egui::Label::new(egui::RichText::new(text).size(12.5).color(TEXT_PRIMARY))
                .wrap()
                .sense(Sense::click()),
        );
        if lbl.clicked() {
            *checked = !*checked;
            changed = true;
        }
    });
    changed
}

pub fn purple_slider(ui: &mut egui::Ui, value: &mut u16, min: u16, max: u16, enabled: bool) -> bool {
    let desired_w = (ui.available_width() - 72.0).max(120.0);
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, 22.0), sense);
    let mut changed = false;

    if enabled && (resp.dragged() || resp.clicked()) && rect.width() > 0.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let new_val = (min as f32 + t * (max - min) as f32).round() as u16;
            if new_val != *value {
                *value = new_val;
                changed = true;
            }
        }
    }

    let t = ((*value as f32 - min as f32) / (max - min) as f32).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let track_h = 5.0;
    let full_track = Rect::from_min_max(
        Pos2::new(rect.left(), cy - track_h * 0.5),
        Pos2::new(rect.right(), cy + track_h * 0.5),
    );
    let knob_x = rect.left() + t * rect.width();
    let active_track = Rect::from_min_max(
        Pos2::new(rect.left(), cy - track_h * 0.5),
        Pos2::new(knob_x, cy + track_h * 0.5),
    );

    let active_col = if enabled {
        ACCENT_PURPLE
    } else {
        Color32::from_rgb(98, 72, 168)
    };
    let knob_col = if enabled {
        ACCENT_PURPLE_SOFT
    } else {
        Color32::from_rgb(125, 108, 178)
    };
    let p = ui.painter();
    p.rect_filled(full_track, Rounding::same(3.0), Color32::from_rgb(45, 42, 66));
    p.rect_filled(active_track, Rounding::same(3.0), active_col);
    p.circle_filled(Pos2::new(knob_x, cy), 7.5, knob_col);
    p.circle_stroke(
        Pos2::new(knob_x, cy),
        7.5,
        Stroke::new(1.5_f32, if enabled { Color32::WHITE } else { TEXT_SECONDARY }),
    );

    changed
}

fn format_compact_count(n: u32) -> String {
    if n >= 100_000 {
        format!("{}k", n / 1000)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f32 / 1000.0)
    } else {
        format!("{n}")
    }
}

/// Draws a 5-bucket proportional histogram (<7, 7-15, 15-30, 30-60, >60 ms)
/// using logarithmic scaling so small non-zero buckets remain clearly visible.
pub fn bucket_histogram(
    ui: &mut egui::Ui,
    title: &str,
    p99_ms: f32,
    max_ms: f32,
    buckets: [u32; 5],
    bar_color: Color32,
    connected: bool,
) {
    let labels = ["<7", "7-15", "15-30", "30-60", ">60"];
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).size(11.0).strong().color(TEXT_SECONDARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let meta = if connected {
                format!("p99 {p99_ms:.1}ms · max {max_ms:.1}ms")
            } else {
                "p99 -- · max --".to_string()
            };
            ui.label(egui::RichText::new(meta).size(10.5).color(TEXT_MUTED));
        });
    });

    let w = ui.available_width();
    let h = 44.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();

    let max_log = buckets
        .iter()
        .map(|&v| (1.0_f32 + v as f32).ln())
        .fold(1.0_f32, f32::max);

    let gap = 5.0;
    let col_w = ((w - gap * 4.0) / 5.0).max(16.0);
    let bar_top_limit = rect.top() + 12.0;
    let bar_bottom = rect.bottom() - 13.0;
    let max_bar_h = (bar_bottom - bar_top_limit).max(8.0);

    for i in 0..5 {
        let x0 = rect.left() + i as f32 * (col_w + gap);
        let cx = x0 + col_w * 0.5;
        let val = if connected { buckets[i] } else { 0 };
        let norm = if val > 0 {
            ((1.0_f32 + val as f32).ln() / max_log).clamp(0.18, 1.0)
        } else {
            0.08
        };
        let bh = norm * max_bar_h;
        let bar_rect = Rect::from_min_max(
            Pos2::new(x0, bar_bottom - bh),
            Pos2::new(x0 + col_w, bar_bottom),
        );
        let fill = if !connected || val == 0 {
            Color32::from_rgb(38, 35, 56)
        } else if i >= 3 {
            AMBER_TEXT
        } else {
            bar_color
        };
        p.rect_filled(
            bar_rect,
            Rounding { nw: 3.0, ne: 3.0, sw: 0.0, se: 0.0 },
            fill,
        );
        if connected {
            p.text(
                Pos2::new(cx, bar_bottom - bh - 6.0),
                egui::Align2::CENTER_CENTER,
                format_compact_count(val),
                egui::FontId::proportional(9.5),
                if val > 0 { TEXT_PRIMARY } else { TEXT_MUTED },
            );
        }
        p.text(
            Pos2::new(cx, rect.bottom() - 5.5),
            egui::Align2::CENTER_CENTER,
            labels[i],
            egui::FontId::proportional(9.5),
            TEXT_MUTED,
        );
    }
}

// --- Crisp Vector Icons ---

pub fn draw_wave_logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(size * 1.25, size), Sense::hover());
    let p = ui.painter();
    let w = rect.width();
    let h = rect.height();
    let l = rect.left();
    let t = rect.top();
    let pts = [
        Pos2::new(l + w * 0.02, t + h * 0.52),
        Pos2::new(l + w * 0.22, t + h * 0.52),
        Pos2::new(l + w * 0.36, t + h * 0.12),
        Pos2::new(l + w * 0.54, t + h * 0.88),
        Pos2::new(l + w * 0.70, t + h * 0.30),
        Pos2::new(l + w * 0.82, t + h * 0.52),
        Pos2::new(l + w * 0.98, t + h * 0.52),
    ];
    for pair in pts.windows(2) {
        p.line_segment([pair[0], pair[1]], Stroke::new(2.6, ACCENT_PURPLE));
    }
}

pub fn draw_phone_icon(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 16.0), Sense::hover());
    let p = ui.painter();
    let r = rect.shrink2(Vec2::new(2.0, 1.0));
    p.rect_stroke(r, Rounding::same(2.5), Stroke::new(1.4, TEXT_SECONDARY));
    p.circle_filled(Pos2::new(r.center().x, r.bottom() - 2.5), 1.0, TEXT_SECONDARY);
}

pub fn draw_nodes_icon(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
    let p = ui.painter();
    let top = Pos2::new(rect.center().x, rect.top() + 3.5);
    let bl = Pos2::new(rect.left() + 3.5, rect.bottom() - 3.5);
    let br = Pos2::new(rect.right() - 3.5, rect.bottom() - 3.5);
    p.line_segment([top, bl], Stroke::new(1.3, ACCENT_PURPLE));
    p.line_segment([top, br], Stroke::new(1.3, ACCENT_PURPLE));
    p.line_segment([bl, br], Stroke::new(1.3, ACCENT_PURPLE));
    p.circle_filled(top, 2.5, ACCENT_PURPLE);
    p.circle_filled(bl, 2.5, ACCENT_PURPLE);
    p.circle_filled(br, 2.5, ACCENT_PURPLE);
}

pub fn draw_sliders_icon(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
    let p = ui.painter();
    for (i, kx) in [0.35_f32, 0.72, 0.45].iter().enumerate() {
        let y = rect.top() + 3.5 + i as f32 * 4.5;
        p.line_segment(
            [Pos2::new(rect.left() + 1.5, y), Pos2::new(rect.right() - 1.5, y)],
            Stroke::new(1.4, ACCENT_PURPLE),
        );
        p.circle_filled(Pos2::new(rect.left() + rect.width() * kx, y), 2.0, ACCENT_PURPLE_SOFT);
    }
}

pub fn draw_bars_icon(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
    let p = ui.painter();
    let heights = [0.45_f32, 0.90, 0.65];
    for (i, hf) in heights.iter().enumerate() {
        let x = rect.left() + 1.5 + i as f32 * 4.8;
        let bh = rect.height() * hf;
        let r = Rect::from_min_max(
            Pos2::new(x, rect.bottom() - bh),
            Pos2::new(x + 3.2, rect.bottom() - 1.0),
        );
        p.rect_filled(r, Rounding::same(1.0), ACCENT_PURPLE);
    }
}

fn draw_check(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let p1 = Pos2::new(c.x - s * 0.85, c.y + s * 0.05);
    let p2 = Pos2::new(c.x - s * 0.15, c.y + s * 0.75);
    let p3 = Pos2::new(c.x + s * 0.95, c.y - s * 0.65);
    p.line_segment([p1, p2], Stroke::new(1.8, color));
    p.line_segment([p2, p3], Stroke::new(1.8, color));
}

fn draw_cross(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    p.line_segment(
        [Pos2::new(c.x - s, c.y - s), Pos2::new(c.x + s, c.y + s)],
        Stroke::new(1.8, color),
    );
    p.line_segment(
        [Pos2::new(c.x + s, c.y - s), Pos2::new(c.x - s, c.y + s)],
        Stroke::new(1.8, color),
    );
}

// --- Onboarding / Guide & Header Utility Icons ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideStepStatus {
    Done,
    Current,
    Pending,
}

/// Large USB trident icon inside soft concentric purple circles (Welcome screen hero).
pub fn draw_usb_hero_icon(ui: &mut egui::Ui, accent: Color32) {
    let size = 94.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();

    // Outer subtle ring + inner soft circle
    let ring_col = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 58);
    let inner_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
    p.circle_stroke(c, 45.0, Stroke::new(1.4, ring_col));
    p.circle_filled(c, 32.0, inner_fill);

    // Crisp USB trident vector
    let stroke = Stroke::new(2.4, accent);
    let bottom = Pos2::new(c.x, c.y + 13.0);
    let top = Pos2::new(c.x, c.y - 11.5);
    // Main shaft
    p.line_segment([bottom, top], stroke);
    // Base circle
    p.circle_filled(bottom, 3.6, accent);
    // Top arrowhead
    let arrow = vec![
        Pos2::new(c.x, c.y - 16.5),
        Pos2::new(c.x - 4.0, c.y - 10.5),
        Pos2::new(c.x + 4.0, c.y - 10.5),
    ];
    p.add(egui::Shape::convex_polygon(arrow, accent, Stroke::NONE));

    // Left branch (ends with circle)
    let left_fork = Pos2::new(c.x, c.y + 4.5);
    let left_mid = Pos2::new(c.x - 9.5, c.y - 1.5);
    let left_tip = Pos2::new(c.x - 9.5, c.y - 6.0);
    p.line_segment([left_fork, left_mid], stroke);
    p.line_segment([left_mid, left_tip], stroke);
    p.circle_filled(left_tip, 2.8, accent);

    // Right branch (ends with square)
    let right_fork = Pos2::new(c.x, c.y + 1.5);
    let right_mid = Pos2::new(c.x + 9.5, c.y - 4.0);
    let right_tip = Pos2::new(c.x + 9.5, c.y - 7.5);
    p.line_segment([right_fork, right_mid], stroke);
    p.line_segment([right_mid, right_tip], stroke);
    p.rect_filled(
        Rect::from_center_size(right_tip, Vec2::splat(5.0)),
        Rounding::same(1.0),
        accent,
    );
}

/// Top-right header Globe button for switching language.
pub fn draw_globe_button(ui: &mut egui::Ui, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let p = ui.painter();
    let c = rect.center();
    if resp.hovered() {
        p.circle_filled(c, 13.5, BG_CONTROL);
    }
    let col = if resp.hovered() { TEXT_PRIMARY } else { TEXT_SECONDARY };
    let r = 8.5;
    p.circle_stroke(c, r, Stroke::new(1.35, col));
    // Equator
    p.line_segment(
        [Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)],
        Stroke::new(1.1, col),
    );
    // Vertical meridian
    p.line_segment(
        [Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)],
        Stroke::new(1.1, col),
    );
    // Subtle curved side meridians approximated by 2-segment arcs
    for sign in [-1.0_f32, 1.0_f32] {
        let top = Pos2::new(c.x, c.y - r);
        let mid = Pos2::new(c.x + sign * r * 0.52, c.y);
        let bot = Pos2::new(c.x, c.y + r);
        p.line_segment([top, mid], Stroke::new(1.05, col));
        p.line_segment([mid, bot], Stroke::new(1.05, col));
    }
    resp.on_hover_text(tooltip)
}

/// Top-right header Guide (?) button to reopen the onboarding guide.
pub fn draw_help_button(ui: &mut egui::Ui, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let p = ui.painter();
    let c = rect.center();
    if resp.hovered() {
        p.circle_filled(c, 13.5, BG_CONTROL);
    }
    let col = if resp.hovered() { TEXT_PRIMARY } else { TEXT_SECONDARY };
    p.circle_stroke(c, 8.5, Stroke::new(1.35, col));
    p.text(
        Pos2::new(c.x, c.y + 0.3),
        egui::Align2::CENTER_CENTER,
        "?",
        egui::FontId::proportional(11.5),
        col,
    );
    resp.on_hover_text(tooltip)
}

/// Renders one numbered step in the Welcome/Guide screen.
/// - `Done`: green check circle, collapsed to a single compact row.
/// - `Current`: purple-highlighted card, expanded with instruction + "Why:" line.
/// - `Pending`: subtle card, shows circle + title + wrapped instruction + muted "Why:" line.
pub fn guide_step_card(
    ui: &mut egui::Ui,
    number: u8,
    status: GuideStepStatus,
    title: &str,
    desc: &str,
    why_prefix: &str,
    why: &str,
) {
    let (fill, border, pad_y) = match status {
        GuideStepStatus::Current => (
            Color32::from_rgb(28, 23, 45),
            Stroke::new(1.2, ACCENT_PURPLE),
            9.0,
        ),
        GuideStepStatus::Done => (
            Color32::from_rgb(18, 24, 24),
            Stroke::new(1.0, Color32::from_rgb(30, 62, 44)),
            6.5,
        ),
        GuideStepStatus::Pending => (BG_CARD, Stroke::new(1.0, BORDER_CARD), 7.5),
    };

    egui::Frame::none()
        .fill(fill)
        .stroke(border)
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(12.0, pad_y))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                // Left circle badge
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                let p = ui.painter();
                let c = rect.center();
                match status {
                    GuideStepStatus::Done => {
                        p.circle_filled(c, 11.0, GREEN_DOT);
                        draw_check(p, c, 4.8, BG_WINDOW);
                    }
                    GuideStepStatus::Current => {
                        p.circle_filled(c, 11.0, ACCENT_PURPLE);
                        p.text(
                            c,
                            egui::Align2::CENTER_CENTER,
                            format!("{number}"),
                            egui::FontId::proportional(12.5),
                            Color32::WHITE,
                        );
                    }
                    GuideStepStatus::Pending => {
                        p.circle_filled(
                            c,
                            11.0,
                            Color32::from_rgba_unmultiplied(139, 92, 246, 36),
                        );
                        p.circle_stroke(
                            c,
                            11.0,
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(139, 92, 246, 95)),
                        );
                        p.text(
                            c,
                            egui::Align2::CENTER_CENTER,
                            format!("{number}"),
                            egui::FontId::proportional(12.0),
                            ACCENT_PURPLE_SOFT,
                        );
                    }
                }

                ui.add_space(4.0);

                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);

                    let title_col = match status {
                        GuideStepStatus::Done => Color32::from_rgb(166, 224, 186),
                        GuideStepStatus::Current => TEXT_PRIMARY,
                        GuideStepStatus::Pending => Color32::from_rgb(212, 212, 220),
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(title).size(13.0).strong().color(title_col),
                        )
                        .wrap(),
                    );

                    if status != GuideStepStatus::Done {
                        let desc_col = if status == GuideStepStatus::Current {
                            Color32::from_rgb(206, 206, 218)
                        } else {
                            TEXT_SECONDARY
                        };
                        ui.add(
                            egui::Label::new(egui::RichText::new(desc).size(11.8).color(desc_col))
                                .wrap(),
                        );

                        let why_col = if status == GuideStepStatus::Current {
                            ACCENT_PURPLE_SOFT
                        } else {
                            TEXT_MUTED
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!("{why_prefix} {why}"))
                                    .size(11.2)
                                    .italics()
                                    .color(why_col),
                            )
                            .wrap(),
                        );
                    }
                });
            });
        });
}

// --- Asset Loaders (embedded at compile time) ---

pub fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

pub fn load_circular_avatar(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/avatar.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let x0 = (w - side) / 2;
    let y0 = (h - side) / 2;
    let cropped = image::imageops::crop_imm(&img, x0, y0, side, side).to_image();
    let mut resized =
        image::imageops::resize(&cropped, 64, 64, image::imageops::FilterType::Lanczos3);

    // Apply smooth anti-aliased circular alpha mask + subtle purple border ring
    let center = 31.5_f32;
    let outer_r = 31.5_f32;
    let border_r = 29.5_f32;
    for (x, y, px) in resized.enumerate_pixels_mut() {
        let dx = x as f32 - center;
        let dy = y as f32 - center;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist > outer_r {
            px.0[3] = 0;
        } else if dist > border_r {
            let alpha = ((outer_r - dist) * 255.0).clamp(0.0, 255.0) as u8;
            px.0 = [ACCENT_PURPLE.r(), ACCENT_PURPLE.g(), ACCENT_PURPLE.b(), alpha];
        }
    }

    let color_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], resized.as_raw());
    Some(ctx.load_texture("user_avatar", color_img, egui::TextureOptions::LINEAR))
}
