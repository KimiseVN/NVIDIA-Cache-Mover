//! Theme + component helper cho giao diện. Không chứa logic nghiệp vụ.

use eframe::egui::{
    self, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, TextStyle, Ui, Visuals,
};
use std::path::Path;
use std::sync::Arc;

// ── Palette ──
pub const BG: Color32 = Color32::from_rgb(0x10, 0x14, 0x13);
pub const PANEL: Color32 = Color32::from_rgb(0x18, 0x1e, 0x1c);
pub const RAISED: Color32 = Color32::from_rgb(0x20, 0x27, 0x24);
pub const BORDER: Color32 = Color32::from_rgb(0x30, 0x3a, 0x35);
pub const FG: Color32 = Color32::from_rgb(0xee, 0xf3, 0xef);
pub const MUTED: Color32 = Color32::from_rgb(0xa0, 0xad, 0xa5);
pub const ACCENT: Color32 = Color32::from_rgb(0xa4, 0xe4, 0x47);
pub const SUCCESS: Color32 = Color32::from_rgb(0x73, 0xd6, 0xa0);
pub const WARNING: Color32 = Color32::from_rgb(0xea, 0xc1, 0x7b);
pub const DANGER: Color32 = Color32::from_rgb(0xef, 0xb2, 0xab);
const INPUT_BG: Color32 = Color32::from_rgb(0x10, 0x15, 0x13);
const HEADER_BG: Color32 = Color32::from_rgb(0x1d, 0x25, 0x21);
const TRACK: Color32 = Color32::from_rgb(0x39, 0x44, 0x3e);
const TRACK_FILL: Color32 = Color32::from_rgb(0x83, 0xb9, 0x43);
const ACTIVE_BG: Color32 = Color32::from_rgb(0x23, 0x30, 0x1d);
const ACTIVE_BORDER: Color32 = Color32::from_rgb(0x71, 0x98, 0x3d);
const ON_ACCENT: Color32 = Color32::from_rgb(0x18, 0x21, 0x0e);
const HOVER: Color32 = Color32::from_rgb(0x27, 0x30, 0x2c);
const SOFT_LINE: Color32 = Color32::from_rgb(0x4a, 0x5a, 0x50);

fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Segoe UI (có đủ dấu tiếng Việt), Segoe UI Semibold, Consolas — đều là font hệ thống Windows.
pub fn setup_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let load = |file: &str| std::fs::read(Path::new(&windir).join("Fonts").join(file)).ok();
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |key: &str, file: &str| -> bool {
        match load(file) {
            Some(b) => {
                fonts.font_data.insert(key.into(), Arc::new(egui::FontData::from_owned(b)));
                true
            }
            None => false,
        }
    };
    let (segoe, semi, mono) = (add("segoe", "segoeui.ttf"), add("segoe-sb", "seguisb.ttf"), add("consolas", "consola.ttf"));
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if segoe {
        prop.insert(0, "segoe".into());
    }
    let mut semi_list: Vec<String> = Vec::new();
    if semi {
        semi_list.push("segoe-sb".into());
    }
    if segoe {
        semi_list.push("segoe".into());
    }
    let mono_fam = fonts.families.entry(FontFamily::Monospace).or_default();
    if segoe {
        mono_fam.insert(0, "segoe".into()); // dự phòng dấu tiếng Việt
    }
    if mono {
        mono_fam.insert(0, "consolas".into());
    }
    // Family "semibold" luôn phải tồn tại để egui không panic khi font thiếu.
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(semibold_family(), if semi_list.is_empty() { fallback } else { semi_list.into_iter().chain(fonts.families[&FontFamily::Proportional].clone()).collect() });
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = Visuals::dark();
    {
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = INPUT_BG;
        v.faint_bg_color = HEADER_BG;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.30);
        v.selection.stroke = Stroke::new(2.0, ACCENT);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, FG);
        w.inactive.bg_fill = RAISED;
        w.inactive.weak_bg_fill = RAISED;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, FG);
        w.hovered.bg_fill = HOVER;
        w.hovered.weak_bg_fill = HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, SOFT_LINE);
        w.hovered.fg_stroke = Stroke::new(1.0, FG);
        w.active.bg_fill = HOVER;
        w.active.weak_bg_fill = HOVER;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, FG);
        for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = CornerRadius::same(8);
        }
    }
    style.text_styles.insert(TextStyle::Heading, FontId::new(25.0, semibold_family()));
    style.text_styles.insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(11.0, FontFamily::Monospace));
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(14.0, 9.0);
    ctx.set_style(style);
}

// ── Text helpers ──
pub fn semibold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, semibold_family())).color(FG)
}
pub fn muted(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).color(MUTED)
}
pub fn mono(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(11.0, FontFamily::Monospace)).color(color)
}

// ── Card ──
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn h_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER);
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn track(ui: &mut Ui, frac: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let r = CornerRadius::same((height / 2.0).ceil() as u8);
    ui.painter().rect_filled(rect, r, TRACK);
    let w = rect.width() * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(w.max(height), height)), r, TRACK_FILL);
    }
}

// ── Icons (vẽ bằng painter, không phụ thuộc font) ──
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    None,
    Play,
    Power,
    Trash,
    Undo,
    Refresh,
    Stop,
}

fn arc(c: Pos2, r: f32, from_deg: f32, to_deg: f32) -> Vec<Pos2> {
    let n = 24;
    (0..=n)
        .map(|i| {
            let a = (from_deg + (to_deg - from_deg) * i as f32 / n as f32).to_radians();
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

fn paint_icon(p: &egui::Painter, icon: Icon, c: Pos2, s: f32, col: Color32) {
    let st = Stroke::new(1.6, col);
    let h = s / 2.0;
    match icon {
        Icon::None => {}
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![c + vec2(-h * 0.6, -h), c + vec2(-h * 0.6, h), c + vec2(h, 0.0)], col, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(s * 0.8, s * 0.8)), 2.0, col);
        }
        Icon::Power => {
            p.add(Shape::line(arc(c + vec2(0.0, 1.0), h * 0.85, -60.0, 240.0), st));
            p.line_segment([c + vec2(0.0, -h), c + vec2(0.0, 0.0)], st);
        }
        Icon::Trash => {
            p.line_segment([c + vec2(-h, -h * 0.55), c + vec2(h, -h * 0.55)], st);
            p.line_segment([c + vec2(-h * 0.35, -h * 0.55), c + vec2(-h * 0.35, -h * 0.95)], st);
            p.line_segment([c + vec2(h * 0.35, -h * 0.55), c + vec2(h * 0.35, -h * 0.95)], st);
            p.line_segment([c + vec2(-h * 0.35, -h * 0.95), c + vec2(h * 0.35, -h * 0.95)], st);
            p.add(Shape::line(vec![c + vec2(-h * 0.7, -h * 0.55), c + vec2(-h * 0.55, h), c + vec2(h * 0.55, h), c + vec2(h * 0.7, -h * 0.55)], st));
        }
        Icon::Undo | Icon::Refresh => {
            // cung ~270° + đầu mũi tên
            let (from, to) = if icon == Icon::Undo { (-120.0, 150.0) } else { (-60.0, 210.0) };
            let pts = arc(c, h * 0.85, from, to);
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, st));
            let dir = if icon == Icon::Undo { 1.0 } else { -1.0 };
            p.line_segment([end, end + vec2(-3.5 * dir, -3.0)], st);
            p.line_segment([end, end + vec2(3.0 * dir, -3.5)], st);
        }
    }
}

/// Một dòng log: ký hiệu ✔ / ✘ / ⚠ ở đầu dòng (chuỗi từ core) được vẽ bằng painter vì font không có glyph.
pub fn log_line(ui: &mut Ui, line: &str) {
    let (kind, rest) = if let Some(r) = line.strip_prefix('✔') {
        (1, r)
    } else if let Some(r) = line.strip_prefix('✘') {
        (2, r)
    } else if let Some(r) = line.strip_prefix('⚠') {
        (3, r)
    } else {
        (0, line)
    };
    let color = match kind {
        1 => SUCCESS,
        2 => DANGER,
        3 => WARNING,
        _ => MUTED,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if kind > 0 {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
            let (c, p, st) = (rect.center(), ui.painter(), Stroke::new(1.6, color));
            match kind {
                1 => {
                    p.add(Shape::line(vec![c + vec2(-4.0, 0.5), c + vec2(-1.2, 3.4), c + vec2(4.2, -3.2)], st));
                }
                2 => {
                    p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], st);
                    p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], st);
                }
                _ => {
                    p.add(Shape::closed_line(vec![c + vec2(0.0, -4.5), c + vec2(4.5, 3.5), c + vec2(-4.5, 3.5)], Stroke::new(1.3, color)));
                    p.line_segment([c + vec2(0.0, -1.5), c + vec2(0.0, 0.8)], Stroke::new(1.3, color));
                }
            }
        }
        ui.label(RichText::new(rest.trim_start()).size(12.0).color(color));
    });
}

// ── Button ──
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Secondary,
    Danger,
}

pub fn button(ui: &mut Ui, kind: Kind, icon: Icon, text: &str, enabled: bool, full: bool, small: bool) -> Response {
    let size = if small { 12.0 } else { 14.0 };
    let family = if kind == Kind::Primary { semibold_family() } else { FontFamily::Proportional };
    let pad = if small { vec2(11.0, 6.0) } else { vec2(16.0, 10.0) };
    let isz = if small { 11.0 } else { 14.0 };
    let max_w = ui.available_width();
    let icon_w = if icon == Icon::None { 0.0 } else { isz + 8.0 };
    let galley = ui.painter().layout(
        text.to_owned(),
        FontId::new(size, family),
        FG,
        (max_w - pad.x * 2.0 - icon_w).max(40.0),
    );
    let w = if full { max_w } else { (galley.size().x + icon_w + pad.x * 2.0).min(max_w) };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, galley.size().y + pad.y * 2.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));

    let hot = enabled && (resp.hovered() || resp.has_focus());
    let (bg, border, fg) = match kind {
        Kind::Primary => (if hot { Color32::from_rgb(0xb6, 0xee, 0x66) } else { ACCENT }, ACCENT, ON_ACCENT),
        Kind::Secondary => (if hot { HOVER } else { RAISED }, if hot { SOFT_LINE } else { BORDER }, FG),
        Kind::Danger => (if hot { Color32::from_rgb(0x2c, 0x22, 0x22) } else { RAISED }, Color32::from_rgb(0x5e, 0x3d, 0x3a), DANGER),
    };
    let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let p = ui.painter();
    p.rect_filled(rect, 8, fade(bg));
    p.rect_stroke(rect, 8, Stroke::new(1.0, fade(border)), StrokeKind::Inside);
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), 10, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
    }
    let content_w = galley.size().x + icon_w;
    let x0 = rect.center().x - content_w / 2.0;
    if icon != Icon::None {
        paint_icon(p, icon, Pos2::new(x0 + isz / 2.0, rect.center().y), isz, fade(fg));
    }
    p.galley(Pos2::new(x0 + icon_w, rect.center().y - galley.size().y / 2.0), galley, fade(fg));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ── Checkbox ──
pub fn check_box(ui: &mut Ui, value: &mut bool, enabled: bool, label: &str) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(18.0, 18.0), if enabled { Sense::click() } else { Sense::hover() });
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let on = *value;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, label));
    let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 4, fade(ACCENT));
        let c = rect.center();
        p.add(Shape::line(vec![c + vec2(-4.0, 0.5), c + vec2(-1.2, 3.4), c + vec2(4.2, -3.2)], Stroke::new(2.0, fade(ON_ACCENT))));
    } else {
        p.rect_filled(rect, 4, fade(INPUT_BG));
        p.rect_stroke(rect, 4, Stroke::new(1.0, fade(SOFT_LINE)), StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), 6, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
    }
    resp
}

// ── Drive tile ──
pub fn drive_tile(ui: &mut Ui, width: f32, active: bool, enabled: bool, letter: char, free_txt: &str, used_frac: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 54.0), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, format!("{letter}: {free_txt}")));
    let hot = enabled && (resp.hovered() || resp.has_focus());
    let (bg, border) = if active { (ACTIVE_BG, ACTIVE_BORDER) } else if hot { (HOVER, SOFT_LINE) } else { (RAISED, BORDER) };
    let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.5) };
    let p = ui.painter();
    p.rect_filled(rect, 8, fade(bg));
    p.rect_stroke(rect, 8, Stroke::new(1.0, fade(border)), StrokeKind::Inside);
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), 10, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
    }
    p.text(Pos2::new(rect.min.x + 14.0, rect.center().y), Align2::LEFT_CENTER, format!("{letter}:"), FontId::new(15.0, semibold_family()), fade(FG));
    let x = rect.min.x + 52.0;
    let bar_w = (rect.max.x - 12.0 - x).max(20.0);
    p.text(Pos2::new(x, rect.min.y + 17.0), Align2::LEFT_CENTER, free_txt, FontId::new(11.0, FontFamily::Proportional), fade(MUTED));
    let bar = Rect::from_min_size(Pos2::new(x, rect.min.y + 32.0), vec2(bar_w, 4.0));
    p.rect_filled(bar, 2, fade(TRACK));
    p.rect_filled(Rect::from_min_size(bar.min, vec2((bar_w * used_frac.clamp(0.0, 1.0)).max(2.0), 4.0)), 2, fade(TRACK_FILL));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Ô nhập đường dẫn: nền tối, monospace.
pub fn path_input(ui: &mut Ui, text: &mut String, width: f32, enabled: bool) -> Response {
    let mut resp = None;
    ui.add_enabled_ui(enabled, |ui| {
        resp = Some(ui.add(
            egui::TextEdit::singleline(text)
                .font(FontId::new(13.0, FontFamily::Monospace))
                .margin(vec2(13.0, 10.0))
                .desired_width(width)
                .text_color(FG),
        ));
    });
    resp.unwrap()
}
