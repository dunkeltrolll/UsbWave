use std::f32::consts::TAU;
use std::time::Instant;

use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
};

use crate::i18n::{self, Key, Lang};
use crate::ui_style::{
    ACCENT_PURPLE, ACCENT_PURPLE_SOFT, AMBER_TEXT, BG_CARD, BG_WINDOW, BORDER_CARD, GREEN_DOT,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideState {
    NoDevice,
    Unauthorized,
    NoTethering,
    Bluetooth,
    Ready,
}

impl GuideState {
    pub fn step_index(self) -> usize {
        match self {
            GuideState::NoDevice => 0,
            GuideState::Unauthorized => 1,
            GuideState::NoTethering => 2,
            GuideState::Bluetooth => 3,
            GuideState::Ready => 4,
        }
    }
}

/// Checks Windows "Show animations in Windows" accessibility setting (SPI_GETCLIENTAREAANIMATION).
pub fn windows_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut enabled as *mut i32 as *mut _,
            0,
        )
    };
    if ok != 0 {
        enabled != 0
    } else {
        true
    }
}

pub struct GuideAnimState {
    pub animations_enabled: bool,
    prev_state: GuideState,
    state_changed_at: Instant,
    loop_origin: Instant,
    shot_time_override_sec: Option<f32>,
}

impl GuideAnimState {
    pub fn new(initial: GuideState) -> Self {
        let shot_time_override_sec = std::env::var("USBWAVE_SHOT_T_MS")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .map(|ms| (ms / 1000.0).max(0.0));
        let now = Instant::now();
        Self {
            animations_enabled: windows_animations_enabled(),
            prev_state: initial,
            state_changed_at: now,
            loop_origin: now,
            shot_time_override_sec,
        }
    }

    pub fn update_state(&mut self, current: GuideState) {
        if current != self.prev_state {
            self.prev_state = current;
            self.state_changed_at = Instant::now();
        }
    }

    /// Seconds elapsed since the last state transition.
    pub fn since_change(&self) -> f32 {
        if let Some(t) = self.shot_time_override_sec {
            return t;
        }
        if !self.animations_enabled {
            return 10.0;
        }
        self.state_changed_at.elapsed().as_secs_f32()
    }

    /// Continuous loop clock in seconds (frozen at a clean pose if animations are disabled).
    pub fn loop_time(&self) -> f32 {
        if let Some(t) = self.shot_time_override_sec {
            return t;
        }
        if !self.animations_enabled {
            return 0.0;
        }
        self.loop_origin.elapsed().as_secs_f32()
    }

    /// Whether the guide currently needs ~30 fps animation repaints.
    pub fn needs_continuous_repaint(&self, state: GuideState, focused: bool) -> bool {
        if !self.animations_enabled || !focused {
            return false;
        }
        let in_transition = self.since_change() < 0.45;
        let has_loop = matches!(state, GuideState::NoDevice | GuideState::Ready);
        in_transition || has_loop
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let r = (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8;
    let g = (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8;
    let bl = (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8;
    let al = (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(r, g, bl, al)
}

fn with_alpha(c: Color32, alpha_factor: f32) -> Color32 {
    let a = ((c.a() as f32) * alpha_factor.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Draws a circular arc approximated with crisp line segments.
fn draw_arc(
    p: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    stroke: Stroke,
) {
    let steps = 14;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let a = start_rad + (end_rad - start_rad) * f;
        pts.push(Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius));
    }
    p.add(egui::Shape::line(pts, stroke));
}

/// Draws an animated checkmark with progress `prog` in `0.0..=1.0` (250 ms draw-in).
fn draw_animated_check(p: &egui::Painter, c: Pos2, s: f32, color: Color32, prog: f32) {
    let prog = prog.clamp(0.0, 1.0);
    if prog <= 0.01 {
        return;
    }
    let p1 = Pos2::new(c.x - s * 0.85, c.y + s * 0.05);
    let p2 = Pos2::new(c.x - s * 0.15, c.y + s * 0.72);
    let p3 = Pos2::new(c.x + s * 0.92, c.y - s * 0.65);

    if prog <= 0.42 {
        let f = prog / 0.42;
        let mid = Pos2::new(p1.x + (p2.x - p1.x) * f, p1.y + (p2.y - p1.y) * f);
        p.line_segment([p1, mid], Stroke::new(2.0_f32, color));
    } else {
        let f = (prog - 0.42) / 0.58;
        let mid = Pos2::new(p2.x + (p3.x - p2.x) * f, p2.y + (p3.y - p2.y) * f);
        p.line_segment([p1, p2], Stroke::new(2.0_f32, color));
        p.line_segment([p2, mid], Stroke::new(2.0_f32, color));
    }
}

/// Draws the vector connection scene:
/// Left: desktop monitor with UsbWave wave logo (never Windows logo).
/// Middle: thin USB cable with plug connector + animated state effects.
/// Right: Android smartphone with live state icon.
pub fn draw_connection_scene(ui: &mut egui::Ui, state: GuideState, anim: &GuideAnimState) {
    let w = ui.available_width();
    let h = 140.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();

    let t_change = anim.since_change();
    let t_loop = anim.loop_time();
    let cy = rect.center().y - 4.0;

    // --- 1. MONITOR (Left) ---
    let mon_w = 110.0_f32;
    let mon_h = 74.0_f32;
    let mon_left = rect.left() + 18.0;
    let mon_rect = Rect::from_min_size(
        Pos2::new(mon_left, cy - mon_h * 0.5 - 4.0),
        Vec2::new(mon_w, mon_h),
    );
    let bezel_col = Color32::from_rgb(76, 72, 102);
    let screen_bg = Color32::from_rgb(24, 22, 36);
    p.rect_filled(mon_rect, Rounding::same(7.0), screen_bg);
    p.rect_stroke(mon_rect, Rounding::same(7.0), Stroke::new(1.8_f32, bezel_col));

    // Monitor stand neck + base
    let stand_col = Color32::from_rgb(66, 62, 88);
    let neck_rect = Rect::from_min_max(
        Pos2::new(mon_rect.center().x - 8.0, mon_rect.bottom()),
        Pos2::new(mon_rect.center().x + 8.0, mon_rect.bottom() + 10.0),
    );
    p.rect_filled(neck_rect, Rounding::same(1.0), stand_col);
    let base_rect = Rect::from_min_max(
        Pos2::new(mon_rect.center().x - 24.0, mon_rect.bottom() + 9.0),
        Pos2::new(mon_rect.center().x + 24.0, mon_rect.bottom() + 13.0),
    );
    p.rect_filled(base_rect, Rounding::same(2.0), bezel_col);

    // UsbWave wave symbol inside the monitor screen (NOT the Windows logo)
    let wave_col = if state == GuideState::Ready {
        let f = ease_out_cubic(t_change / 0.40);
        lerp_color(ACCENT_PURPLE, GREEN_DOT, f)
    } else if state == GuideState::NoDevice {
        Color32::from_rgb(122, 106, 178)
    } else {
        ACCENT_PURPLE
    };
    let wc = mon_rect.center();
    let ww = 48.0_f32;
    let wh = 28.0_f32;
    let wl = wc.x - ww * 0.5;
    let wt = wc.y - wh * 0.5;
    let wave_pts = [
        Pos2::new(wl, wt + wh * 0.52),
        Pos2::new(wl + ww * 0.20, wt + wh * 0.52),
        Pos2::new(wl + ww * 0.35, wt + wh * 0.08),
        Pos2::new(wl + ww * 0.53, wt + wh * 0.92),
        Pos2::new(wl + ww * 0.70, wt + wh * 0.26),
        Pos2::new(wl + ww * 0.82, wt + wh * 0.52),
        Pos2::new(wl + ww, wt + wh * 0.52),
    ];
    if state == GuideState::Ready {
        for pair in wave_pts.windows(2) {
            p.line_segment([pair[0], pair[1]], Stroke::new(5.0_f32, with_alpha(wave_col, 0.20)));
        }
    }
    for pair in wave_pts.windows(2) {
        p.line_segment([pair[0], pair[1]], Stroke::new(2.4_f32, wave_col));
    }

    // --- 2. PHONE (Right) ---
    let phone_w = 56.0_f32;
    let phone_h = 98.0_f32;
    let phone_right = rect.right() - 34.0;
    let phone_rect = Rect::from_min_size(
        Pos2::new(phone_right - phone_w, cy - phone_h * 0.5 + 2.0),
        Vec2::new(phone_w, phone_h),
    );
    let phone_border = match state {
        GuideState::Ready => {
            let f = ease_out_cubic(t_change / 0.40);
            lerp_color(Color32::from_rgb(92, 86, 122), Color32::from_rgb(66, 145, 96), f)
        }
        _ => Color32::from_rgb(88, 84, 112),
    };
    p.rect_filled(phone_rect, Rounding::same(9.0), BG_CARD);
    p.rect_stroke(phone_rect, Rounding::same(9.0), Stroke::new(1.8_f32, phone_border));
    // Speaker notch at top of phone
    p.line_segment(
        [
            Pos2::new(phone_rect.center().x - 8.0, phone_rect.top() + 7.0),
            Pos2::new(phone_rect.center().x + 8.0, phone_rect.top() + 7.0),
        ],
        Stroke::new(2.0_f32, Color32::from_rgb(64, 60, 84)),
    );

    // --- 3. THIN USB CABLE (Middle, inspired by Image 4) ---
    let cable_y = cy + 2.0;
    let cable_start_x = mon_rect.right() + 6.0;
    let plug_body_w = 18.0_f32;
    let plug_tip_w = 8.0_f32;
    let plug_right_x = phone_rect.left() - 6.0;
    let plug_body_left = plug_right_x - plug_tip_w - plug_body_w;
    let cable_end_x = plug_body_left - 2.0;

    match state {
        GuideState::NoDevice => {
            // Animated slow-marching thin dashed gray cable
            let dash_len = 8.0_f32;
            let gap_len = 6.0_f32;
            let stride = dash_len + gap_len;
            let offset = if anim.animations_enabled {
                (t_loop * 14.0) % stride
            } else {
                0.0
            };
            let cable_col = Color32::from_rgb(84, 80, 108);
            let mut x = cable_start_x - stride + offset;
            while x < cable_end_x {
                let seg_a = x.max(cable_start_x);
                let seg_b = (x + dash_len).min(cable_end_x);
                if seg_b > seg_a {
                    p.line_segment(
                        [Pos2::new(seg_a, cable_y), Pos2::new(seg_b, cable_y)],
                        Stroke::new(2.0_f32, cable_col),
                    );
                }
                x += stride;
            }
            // Muted gray USB plug
            draw_usb_plug(p, plug_body_left, cable_y, Color32::from_rgb(88, 84, 112), false);
        }
        GuideState::Unauthorized | GuideState::NoTethering | GuideState::Bluetooth => {
            // Solid thin purple cable + left boot + purple USB plug
            p.line_segment(
                [Pos2::new(cable_start_x, cable_y), Pos2::new(cable_end_x, cable_y)],
                Stroke::new(2.2_f32, ACCENT_PURPLE),
            );
            draw_usb_plug(p, plug_body_left, cable_y, ACCENT_PURPLE, false);
        }
        GuideState::Ready => {
            // Smooth 400 ms fade from purple to sleek glowing green thin cable
            let f = ease_out_cubic(t_change / 0.40);
            let cable_col = lerp_color(ACCENT_PURPLE, GREEN_DOT, f);

            // Refined, subtle thin-cable glow (clean, not bulky)
            p.line_segment(
                [Pos2::new(cable_start_x, cable_y), Pos2::new(cable_end_x, cable_y)],
                Stroke::new(5.5_f32, with_alpha(cable_col, 0.14 * f)),
            );
            p.line_segment(
                [Pos2::new(cable_start_x, cable_y), Pos2::new(cable_end_x, cable_y)],
                Stroke::new(2.2_f32, cable_col),
            );
            draw_usb_plug(p, plug_body_left, cable_y, cable_col, f > 0.3);

            // Smooth luminous data pulse gliding along the thin cable (1.2 s loop)
            let span = (cable_end_x - cable_start_x).max(20.0);
            let phase = (t_loop / 1.2).fract();
            let head_x = cable_start_x + phase * span;
            let tail_len = 44.0_f32;
            let mint = Color32::from_rgb(134, 239, 172); // bright mint highlight
            for s in 0..8 {
                let frac0 = s as f32 / 8.0;
                let frac1 = (s + 1) as f32 / 8.0;
                let x0 = (head_x - tail_len * (1.0 - frac0)).clamp(cable_start_x, cable_end_x);
                let x1 = (head_x - tail_len * (1.0 - frac1)).clamp(cable_start_x, cable_end_x);
                if x1 > x0 {
                    let env = (phase * 5.0).min(1.0) * ((1.0 - phase) * 5.0).min(1.0);
                    let a = frac1 * frac1 * 0.90 * env * f.max(0.3);
                    p.line_segment(
                        [Pos2::new(x0, cable_y), Pos2::new(x1, cable_y)],
                        Stroke::new(2.8_f32, with_alpha(mint, a)),
                    );
                }
            }
            // Crisp soft head dot on the pulse
            let env = (phase * 5.0).min(1.0) * ((1.0 - phase) * 5.0).min(1.0);
            if env > 0.05 {
                let hx = head_x.clamp(cable_start_x + 2.0, cable_end_x - 2.0);
                p.circle_filled(Pos2::new(hx, cable_y), 4.5, with_alpha(mint, 0.28 * env * f));
                p.circle_filled(Pos2::new(hx, cable_y), 2.1, with_alpha(Color32::WHITE, 0.85 * env * f));
            }

            // Concentric green sound arcs radiating cleanly from the monitor side
            let mon_arc_origin = Pos2::new(mon_rect.right() - 2.0, cable_y);
            for i in 0..2 {
                let r_arc = 11.0 + i as f32 * 6.5;
                let wave_pulse = 0.45 + 0.55 * (((t_loop / 1.2) - i as f32 * 0.22) * TAU).sin().max(0.0);
                draw_arc(
                    p,
                    mon_arc_origin,
                    r_arc,
                    -0.62,
                    0.62,
                    Stroke::new(1.7_f32, with_alpha(GREEN_DOT, 0.78 * wave_pulse * f)),
                );
            }
        }
    }

    // --- 4. PHONE CONTENT & SIDE EFFECTS ---
    let pc = phone_rect.center();
    let right_side = Pos2::new(phone_rect.right() + 5.0, pc.y);

    match state {
        GuideState::NoDevice => {
            // Pulsing "?" (1.6 s period)
            let pulse = if anim.animations_enabled {
                0.5 + 0.5 * (t_loop * TAU / 1.6).sin()
            } else {
                0.8
            };
            let q_col = with_alpha(Color32::from_rgb(185, 182, 204), 0.45 + 0.55 * pulse);
            let q_size = 28.0 + 1.8 * pulse;
            p.text(
                Pos2::new(pc.x, pc.y + 1.0),
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(q_size),
                q_col,
            );
            // Subtle muted arcs on right of phone
            let arc_col = with_alpha(Color32::from_rgb(110, 106, 134), 0.35 + 0.25 * pulse);
            draw_arc(p, Pos2::new(right_side.x - 4.0, pc.y), 11.0, -0.65, 0.65, Stroke::new(1.5_f32, arc_col));
            draw_arc(p, Pos2::new(right_side.x - 4.0, pc.y), 17.0, -0.58, 0.58, Stroke::new(1.3_f32, with_alpha(arc_col, 0.55)));
        }
        GuideState::Unauthorized => {
            // Amber padlock inside phone
            let lock_body = Rect::from_center_size(Pos2::new(pc.x, pc.y + 6.0), Vec2::new(22.0, 17.0));
            p.rect_filled(lock_body, Rounding::same(3.5), AMBER_TEXT);
            // Shackle arch
            draw_arc(
                p,
                Pos2::new(pc.x, pc.y - 2.5),
                6.5,
                std::f32::consts::PI,
                TAU,
                Stroke::new(2.4_f32, AMBER_TEXT),
            );
            p.line_segment(
                [Pos2::new(pc.x - 6.5, pc.y - 2.5), Pos2::new(pc.x - 6.5, pc.y + 1.0)],
                Stroke::new(2.4_f32, AMBER_TEXT),
            );
            p.line_segment(
                [Pos2::new(pc.x + 6.5, pc.y - 2.5), Pos2::new(pc.x + 6.5, pc.y + 1.0)],
                Stroke::new(2.4_f32, AMBER_TEXT),
            );
            // Keyhole dot
            p.circle_filled(Pos2::new(pc.x, pc.y + 5.5), 2.1, BG_CARD);
            p.line_segment(
                [Pos2::new(pc.x, pc.y + 6.5), Pos2::new(pc.x, pc.y + 10.5)],
                Stroke::new(1.8_f32, BG_CARD),
            );
            // 3 crisp amber alert rays to the right of phone
            let rx = right_side.x + 3.0;
            p.line_segment([Pos2::new(rx, pc.y - 8.0), Pos2::new(rx + 8.0, pc.y - 12.0)], Stroke::new(2.0_f32, AMBER_TEXT));
            p.line_segment([Pos2::new(rx + 1.0, pc.y), Pos2::new(rx + 10.0, pc.y)], Stroke::new(2.0_f32, AMBER_TEXT));
            p.line_segment([Pos2::new(rx, pc.y + 8.0), Pos2::new(rx + 8.0, pc.y + 12.0)], Stroke::new(2.0_f32, AMBER_TEXT));
        }
        GuideState::NoTethering => {
            // Purple radio/tethering tower icon inside phone
            let tower_top = Pos2::new(pc.x, pc.y - 2.0);
            p.circle_filled(tower_top, 2.8, ACCENT_PURPLE_SOFT);
            p.line_segment(
                [tower_top, Pos2::new(pc.x - 6.5, pc.y + 14.0)],
                Stroke::new(1.9_f32, ACCENT_PURPLE_SOFT),
            );
            p.line_segment(
                [tower_top, Pos2::new(pc.x + 6.5, pc.y + 14.0)],
                Stroke::new(1.9_f32, ACCENT_PURPLE_SOFT),
            );
            p.line_segment(
                [Pos2::new(pc.x - 3.6, pc.y + 7.5), Pos2::new(pc.x + 3.6, pc.y + 7.5)],
                Stroke::new(1.6_f32, ACCENT_PURPLE_SOFT),
            );
            // Left & right signal arcs around antenna tip
            draw_arc(p, tower_top, 8.0, -0.75, 0.75, Stroke::new(1.5_f32, ACCENT_PURPLE));
            draw_arc(p, tower_top, 13.0, -0.70, 0.70, Stroke::new(1.3_f32, with_alpha(ACCENT_PURPLE, 0.65)));
            draw_arc(p, tower_top, 8.0, std::f32::consts::PI - 0.75, std::f32::consts::PI + 0.75, Stroke::new(1.5_f32, ACCENT_PURPLE));
            draw_arc(p, tower_top, 13.0, std::f32::consts::PI - 0.70, std::f32::consts::PI + 0.70, Stroke::new(1.3_f32, with_alpha(ACCENT_PURPLE, 0.65)));

            // Dashed purple network trail extending to the right of phone (as requested)
            for i in 0..4 {
                let dx = right_side.x + 3.0 + i as f32 * 6.5;
                p.line_segment(
                    [Pos2::new(dx, pc.y), Pos2::new(dx + 3.8, pc.y)],
                    Stroke::new(2.0_f32, with_alpha(ACCENT_PURPLE_SOFT, 0.9 - i as f32 * 0.16)),
                );
            }
        }
        GuideState::Bluetooth => {
            // Amber Bluetooth rune inside phone
            let s = 12.0_f32;
            let pts = [
                Pos2::new(pc.x - s * 0.45, pc.y - s * 0.45),
                Pos2::new(pc.x + s * 0.45, pc.y + s * 0.45),
                Pos2::new(pc.x, pc.y + s * 0.9),
                Pos2::new(pc.x, pc.y - s * 0.9),
                Pos2::new(pc.x + s * 0.45, pc.y - s * 0.45),
                Pos2::new(pc.x - s * 0.45, pc.y + s * 0.45),
            ];
            for pair in pts.windows(2) {
                p.line_segment([pair[0], pair[1]], Stroke::new(2.0_f32, AMBER_TEXT));
            }
            draw_arc(p, Pos2::new(right_side.x - 4.0, pc.y), 11.0, -0.65, 0.65, Stroke::new(1.8_f32, AMBER_TEXT));
            draw_arc(p, Pos2::new(right_side.x - 4.0, pc.y), 17.0, -0.58, 0.58, Stroke::new(1.4_f32, with_alpha(AMBER_TEXT, 0.6)));
        }
        GuideState::Ready => {
            // Green musical note (beamed eighth notes) inside phone
            let note_col = GREEN_DOT;
            // Subtle glow behind note
            p.circle_filled(pc, 17.0, with_alpha(note_col, 0.12));
            let n1 = Pos2::new(pc.x - 7.0, pc.y + 9.0);
            let n2 = Pos2::new(pc.x + 6.5, pc.y + 6.0);
            let t1 = Pos2::new(n1.x + 3.5, pc.y - 10.0);
            let t2 = Pos2::new(n2.x + 3.5, pc.y - 13.0);
            // Note heads
            p.circle_filled(n1, 4.2, note_col);
            p.circle_filled(n2, 4.2, note_col);
            // Stems
            p.line_segment([Pos2::new(n1.x + 3.5, n1.y - 1.0), t1], Stroke::new(2.2_f32, note_col));
            p.line_segment([Pos2::new(n2.x + 3.5, n2.y - 1.0), t2], Stroke::new(2.2_f32, note_col));
            // Top beam
            p.line_segment([t1, t2], Stroke::new(3.2_f32, note_col));

            // Radiating green sound waves to the right of phone
            let pulse = if anim.animations_enabled {
                0.6 + 0.4 * (t_loop * TAU / 1.2).sin()
            } else {
                0.9
            };
            draw_arc(
                p,
                Pos2::new(right_side.x - 4.0, pc.y),
                11.0,
                -0.70,
                0.70,
                Stroke::new(2.0_f32, with_alpha(note_col, 0.9 * pulse)),
            );
            draw_arc(
                p,
                Pos2::new(right_side.x - 4.0, pc.y),
                17.5,
                -0.62,
                0.62,
                Stroke::new(1.8_f32, with_alpha(note_col, 0.55 * pulse)),
            );
        }
    }
}

fn draw_usb_plug(p: &egui::Painter, left_x: f32, cy: f32, col: Color32, glow: bool) {
    let body = Rect::from_min_size(Pos2::new(left_x, cy - 5.0), Vec2::new(17.0, 10.0));
    if glow {
        p.rect_filled(body.expand(2.5), Rounding::same(4.0), with_alpha(col, 0.25));
    }
    p.rect_filled(body, Rounding::same(2.5), col);
    // Metallic connector tip
    let tip = Rect::from_min_size(Pos2::new(body.right(), cy - 3.5), Vec2::new(7.0, 7.0));
    p.rect_filled(tip, Rounding::same(1.0), Color32::from_rgb(176, 174, 194));
    // Two tiny dark pins on tip
    p.rect_filled(
        Rect::from_min_size(Pos2::new(tip.left() + 2.5, cy - 2.0), Vec2::new(2.0, 1.3)),
        Rounding::ZERO,
        BG_WINDOW,
    );
    p.rect_filled(
        Rect::from_min_size(Pos2::new(tip.left() + 2.5, cy + 0.7), Vec2::new(2.0, 1.3)),
        Rounding::ZERO,
        BG_WINDOW,
    );
}

/// Draws the 4-node horizontal stepper with animated left-to-right connecting lines,
/// node overshoot scaling, animated checkmarks, and wrapped localized labels.
pub fn draw_horizontal_stepper(
    ui: &mut egui::Ui,
    lang: Lang,
    state: GuideState,
    anim: &GuideAnimState,
) {
    let active_idx = state.step_index(); // 0..=4 (4 = all done)
    let t_change = anim.since_change();
    let line_prog = ease_out_cubic(t_change / 0.30);
    let node_scale = if anim.animations_enabled {
        0.85 + 0.15 * ease_out_back((t_change / 0.20).clamp(0.0, 1.0))
    } else {
        1.0
    };
    let check_prog = ease_out_cubic(t_change / 0.25);

    let total_w = ui.available_width();
    let track_h = 34.0;
    let (track_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, track_h), Sense::hover());
    let p = ui.painter();

    let col_w = total_w / 4.0;
    let ny = track_rect.center().y;
    let node_xs = [
        track_rect.left() + col_w * 0.5,
        track_rect.left() + col_w * 1.5,
        track_rect.left() + col_w * 2.5,
        track_rect.left() + col_w * 3.5,
    ];
    let r = 12.5_f32;

    // 1. Connecting tracks between adjacent nodes
    for i in 0..3 {
        let x0 = node_xs[i] + r + 2.0;
        let x1 = node_xs[i + 1] - r - 2.0;
        p.line_segment(
            [Pos2::new(x0, ny), Pos2::new(x1, ny)],
            Stroke::new(2.0_f32, Color32::from_rgb(46, 42, 64)),
        );

        if i < active_idx {
            // Animate the most recently completed segment left-to-right (300 ms)
            let fill_frac = if i + 1 == active_idx { line_prog } else { 1.0 };
            let fx = x0 + (x1 - x0) * fill_frac;
            let seg_col = if active_idx == 4 || i + 1 < active_idx {
                GREEN_DOT
            } else {
                lerp_color(GREEN_DOT, ACCENT_PURPLE, 0.35)
            };
            p.line_segment([Pos2::new(x0, ny), Pos2::new(fx, ny)], Stroke::new(2.2_f32, seg_col));
        }
    }

    // 2. Nodes (1..=4)
    for (i, &nx) in node_xs.iter().enumerate() {
        let c = Pos2::new(nx, ny);
        if i < active_idx {
            // Completed: green circle + checkmark (newest completed animates draw-in)
            let is_newest = i + 1 == active_idx;
            let cp = if is_newest { check_prog } else { 1.0 };
            p.circle_filled(c, r, GREEN_DOT);
            draw_animated_check(p, c, 5.2, BG_WINDOW, cp);
        } else if i == active_idx {
            // Current: purple filled circle with soft glowing halo ring + overshoot
            let cur_r = r * node_scale;
            p.circle_filled(c, cur_r + 6.0, with_alpha(ACCENT_PURPLE, 0.14));
            p.circle_stroke(c, cur_r + 3.0, Stroke::new(1.3_f32, with_alpha(ACCENT_PURPLE_SOFT, 0.55)));
            p.circle_filled(c, cur_r, ACCENT_PURPLE);
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                format!("{}", i + 1),
                egui::FontId::proportional(12.5),
                Color32::WHITE,
            );
        } else {
            // Pending: dark muted circle
            p.circle_filled(c, r, Color32::from_rgb(24, 21, 36));
            p.circle_stroke(c, r, Stroke::new(1.3_f32, Color32::from_rgb(66, 62, 88)));
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                format!("{}", i + 1),
                egui::FontId::proportional(12.0),
                TEXT_MUTED,
            );
        }
    }

    // 3. Wrapped labels aligned directly under each node
    let labels = [
        i18n::t(lang, Key::StepperDebug),
        i18n::t(lang, Key::StepperAuth),
        i18n::t(lang, Key::StepperTether),
        i18n::t(lang, Key::StepperAudio),
    ];
    ui.add_space(2.0);
    ui.columns(4, |cols| {
        for (i, col) in cols.iter_mut().enumerate() {
            col.vertical_centered(|ui| {
                let text_col = if i == active_idx {
                    TEXT_PRIMARY
                } else if i < active_idx {
                    Color32::from_rgb(185, 224, 198)
                } else {
                    TEXT_MUTED
                };
                let rt = egui::RichText::new(labels[i]).size(11.2).color(text_col);
                let rt = if i == active_idx { rt.strong() } else { rt };
                ui.add(egui::Label::new(rt).wrap());
            });
        }
    });
}

/// Draws the single active step detail panel (with 180 ms fade + 8 px slide on step transitions)
/// and the purple circular (i) info icon before "Por quê:" (inspired by Image 5).
pub fn draw_step_detail_panel(
    ui: &mut egui::Ui,
    lang: Lang,
    state: GuideState,
    anim: &GuideAnimState,
) {
    let t_panel = ease_out_cubic(anim.since_change() / 0.18);
    let slide_px = if anim.animations_enabled {
        (1.0 - t_panel) * 8.0
    } else {
        0.0
    };
    let alpha = if anim.animations_enabled {
        0.25 + 0.75 * t_panel
    } else {
        1.0
    };

    if slide_px > 0.1 {
        ui.add_space(slide_px);
    }

    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_CARD))
        .rounding(Rounding::same(11.0))
        .inner_margin(egui::Margin::symmetric(16.0, 14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);

            if state == GuideState::Ready {
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    let p = ui.painter();
                    let c = icon_rect.center();
                    p.circle_filled(c, 13.5, with_alpha(GREEN_DOT, alpha));
                    draw_animated_check(
                        p,
                        c,
                        5.6,
                        BG_WINDOW,
                        ease_out_cubic(anim.since_change() / 0.25),
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(i18n::t(lang, Key::GuideReadyTitle))
                                    .size(16.0)
                                    .strong()
                                    .color(with_alpha(TEXT_PRIMARY, alpha)),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(i18n::t(lang, Key::GuideReadySub))
                                    .size(12.5)
                                    .color(with_alpha(TEXT_SECONDARY, alpha)),
                            )
                            .wrap(),
                        );
                    });
                });
                return;
            }

            let (title_key, desc_key, why_key) = match state {
                GuideState::NoDevice => (Key::GuideNoDeviceTitle, Key::Step1Desc, Key::Step1Why),
                GuideState::Unauthorized => (Key::GuideUnauthTitle, Key::Step2Desc, Key::Step2Why),
                GuideState::NoTethering => (Key::GuideNoTetherTitle, Key::Step3Desc, Key::Step3Why),
                GuideState::Bluetooth => (Key::GuideBtTitle, Key::Step4Desc, Key::Step4Why),
                GuideState::Ready => unreachable!(),
            };

            ui.add(
                egui::Label::new(
                    egui::RichText::new(i18n::t(lang, title_key))
                        .size(15.5)
                        .strong()
                        .color(with_alpha(TEXT_PRIMARY, alpha)),
                )
                .wrap(),
            );

            ui.add(
                egui::Label::new(
                    egui::RichText::new(i18n::t(lang, desc_key))
                        .size(12.5)
                        .color(with_alpha(Color32::from_rgb(206, 206, 218), alpha)),
                )
                .wrap(),
            );

            ui.add_space(2.0);

            // "Por quê:" row with purple circular (i) info icon (Image 5)
            ui.horizontal_top(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                let p = ui.painter();
                let c = Pos2::new(icon_rect.center().x, icon_rect.center().y + 1.0);
                p.circle_filled(c, 7.5, with_alpha(ACCENT_PURPLE, alpha));
                p.text(
                    Pos2::new(c.x, c.y + 0.3),
                    egui::Align2::CENTER_CENTER,
                    "i",
                    egui::FontId::proportional(10.5),
                    with_alpha(Color32::WHITE, alpha),
                );

                ui.add_space(2.0);

                let why_text = format!(
                    "{} {}",
                    i18n::t(lang, Key::WhyPrefix),
                    i18n::t(lang, why_key)
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(why_text)
                            .size(12.0)
                            .color(with_alpha(ACCENT_PURPLE_SOFT, alpha)),
                    )
                    .wrap(),
                );
            });
        });
}
