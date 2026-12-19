//! Controles con proporciones de macOS.

use crate::icons::{self, Icon};
use crate::theme::{self, Scheme, layer};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Painter, Pos2, Rect, Response, RichText, Role, Sense, Shadow, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, text::LayoutJob, vec2,
};

pub const CONTROL: u8 = 6;

/// Como el Finder: 1 GB son mil millones de bytes.
pub fn size(bytes: u64) -> String {
    let (value, unit) = match bytes {
        0..1_000 => return format!("{bytes} B"),
        1_000..1_000_000 => (bytes as f64 / 1e3, "KB"),
        1_000_000..1_000_000_000 => (bytes as f64 / 1e6, "MB"),
        1_000_000_000..1_000_000_000_000 => (bytes as f64 / 1e9, "GB"),
        _ => (bytes as f64 / 1e12, "TB"),
    };
    if value >= 99.95 || unit == "KB" { format!("{value:.0} {unit}") } else { format!("{value:.1} {unit}") }
}

/// 1250787 como «1 250 787».
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let groups: Vec<&str> = digits.as_bytes().rchunks(3).rev().map(|g| std::str::from_utf8(g).unwrap()).collect();
    groups.join("\u{a0}")
}

/// Una línea, cortada con puntos suspensivos si no cabe. Devuelve el ancho usado.
pub fn line_of_text(painter: &Painter, at: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    let galley = painter.layout_job(job);
    let used = galley.size().x;
    painter.galley(at, galley, color);
    used
}

pub fn focus_ring(ui: &Ui, rect: Rect, response: &Response) {
    if response.has_focus() {
        let s = Scheme::of(ui);
        ui.painter().rect_stroke(rect, CornerRadius::same(CONTROL), Stroke::new(2.0, s.primary), StrokeKind::Inside);
    }
}

/// Resalte gris de una fila: más marcado si está elegida, tenue bajo el puntero.
pub fn row_highlight(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    let s = Scheme::of(ui);
    let fill = match (selected, response.is_pointer_button_down_on(), response.hovered()) {
        (true, _, _) => s.secondary_container,
        (false, true, _) => s.on_surface.gamma_multiply(0.09),
        (false, false, true) => s.on_surface.gamma_multiply(0.05),
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, CornerRadius::same(CONTROL), fill);
    focus_ring(ui, rect, response);
}

pub fn nav_row(ui: &mut Ui, icon: Icon, label: &str, value: Option<String>, selected: bool) -> Response {
    let s = Scheme::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), selected, label));
    row_highlight(ui, rect, &response, selected);
    let color = if selected { s.primary } else { s.on_surface_variant };
    icons::paint(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), Vec2::splat(17.0)), icon, color);
    ui.painter().text(rect.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, label, theme::medium(13.0), s.on_surface);
    if let Some(value) = value {
        ui.painter().text(
            rect.right_center() - vec2(10.0, 0.0),
            Align2::RIGHT_CENTER,
            value,
            FontId::proportional(12.0),
            s.on_surface_variant,
        );
    }
    response
}

fn push_button(ui: &mut Ui, label: &str, fill: Color32, fg: Color32, edge: Option<Color32>) -> Response {
    let s = Scheme::of(ui);
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::medium(13.0), fg);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let over = if fill == s.primary { s.on_primary } else { s.on_surface };
    let state = match (enabled, response.is_pointer_button_down_on(), response.hovered()) {
        (true, true, _) => 0.14,
        (true, _, true) => 0.07,
        _ => 0.0,
    };
    let dim = if enabled { 1.0 } else { 0.4 };
    let radius = CornerRadius::same(CONTROL);
    ui.painter().rect_filled(rect, radius, layer(fill, over, state).gamma_multiply(dim));
    if let Some(edge) = edge {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(CONTROL + 2),
            Stroke::new(2.0, s.primary.gamma_multiply(0.6)),
            StrokeKind::Outside,
        );
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg.gamma_multiply(dim));
    response
}

/// La única acción principal de una pantalla.
pub fn filled_button(ui: &mut Ui, label: &str) -> Response {
    let s = Scheme::of(ui);
    push_button(ui, label, s.primary, s.on_primary, None)
}

pub fn text_button(ui: &mut Ui, label: &str) -> Response {
    let s = Scheme::of(ui);
    let fill = if s.dark { layer(s.surface_container_low, s.on_surface, 0.12) } else { s.surface_container_low };
    push_button(ui, label, fill, s.on_surface, Some(s.hairline))
}

pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let s = Scheme::of(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    row_highlight(ui, rect, &response, false);
    let color = if ui.is_enabled() { s.on_surface_variant } else { s.on_surface_variant.gamma_multiply(0.38) };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(16.0)), icon, color);
    response.on_hover_text(label)
}

pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, String)]) -> bool {
    let s = Scheme::of(ui);
    let font = theme::medium(12.5);
    let width = |label: &str| ui.painter().layout_no_wrap(label.to_owned(), font.clone(), s.on_surface).size().x + 26.0;
    let widths: Vec<f32> = options.iter().map(|(_, label)| width(label)).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 4.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(CONTROL + 1), s.surface_container_highest);
    let raised = if s.dark { layer(s.surface_container_highest, s.on_surface, 0.2) } else { Color32::WHITE };
    let mut changed = false;
    let mut x = rect.left() + 2.0;
    for ((option, label), width) in options.iter().zip(&widths) {
        let segment = Rect::from_min_size(egui::pos2(x, rect.top() + 2.0), vec2(*width, 24.0));
        let response = ui.interact(segment, ui.make_persistent_id(("segment", x as i32)), Sense::click());
        let selected = option == value;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), selected, label));
        if selected {
            ui.painter().rect_filled(segment, CornerRadius::same(CONTROL - 1), raised);
            focus_ring(ui, segment, &response);
        } else {
            row_highlight(ui, segment, &response, false);
        }
        let color = if selected { s.on_surface } else { s.on_surface_variant };
        ui.painter().text(segment.center(), Align2::CENTER_CENTER, label, font.clone(), color);
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        x += width;
    }
    changed
}

pub fn card_frame(s: &Scheme) -> Frame {
    let shadow = if s.dark { Shadow::NONE } else { Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(14) } };
    Frame::new().fill(s.surface_container_low).stroke(Stroke::new(1.0, s.hairline)).shadow(shadow).corner_radius(10)
}

/// Casilla cuadrada con estado intermedio, para grupos marcados a medias.
pub fn checkbox(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, label: &str, state: Option<bool>) -> Response {
    let s = Scheme::of(ui);
    let response = ui.interact(rect.expand(6.0), ui.make_persistent_id(("checkbox", egui::Id::unique(salt))), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), state != Some(false), label));
    let radius = CornerRadius::same(4);
    let dim = if ui.is_enabled() { 1.0 } else { 0.35 };
    if state == Some(false) {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.5, s.outline.gamma_multiply(dim)), StrokeKind::Inside);
    } else {
        ui.painter().rect_filled(rect, radius, s.primary.gamma_multiply(dim));
        if state.is_some() {
            icons::paint(ui.painter(), rect.shrink(1.0), Icon::Check, s.on_primary);
        } else {
            ui.painter().hline(rect.shrink(4.0).x_range(), rect.center().y, Stroke::new(2.0, s.on_primary));
        }
    }
    focus_ring(ui, rect.expand(3.0), &response);
    response
}

pub fn meter(ui: &mut Ui, fraction: f32, height: f32) {
    let s = Scheme::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let radius = CornerRadius::same((height / 2.0) as u8);
    ui.painter().rect_filled(rect, radius, s.surface_container_highest);
    let filled = Rect::from_min_size(rect.min, vec2((rect.width() * fraction.clamp(0.0, 1.0)).max(height), height));
    ui.painter().rect_filled(filled, radius, s.primary);
}

pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, body: &str) {
    let s = Scheme::of(ui);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(14), s.surface_container_highest);
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(26.0)), icon, s.on_surface_variant);
        ui.add_space(14.0);
        ui.label(RichText::new(title).font(theme::semibold(16.0)).color(s.on_surface));
        ui.add_space(4.0);
        ui.scope(|ui| {
            ui.set_max_width(440.0);
            ui.label(RichText::new(body).color(s.on_surface_variant));
        });
        ui.add_space(14.0);
    });
}

pub fn banner(ui: &mut Ui, text: &str, action: &str) -> bool {
    let s = Scheme::of(ui);
    let frame = card_frame(&s).inner_margin(Margin::symmetric(12, 8));
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                icons::paint(ui.painter(), rect, Icon::Warning, s.warning);
                let width = ui.available_width() - 130.0;
                ui.allocate_ui(vec2(width, 0.0), |ui| ui.add(egui::Label::new(RichText::new(text).color(s.on_surface)).wrap()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| text_button(ui, action).clicked()).inner
            })
            .inner
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_pesos_se_leen_como_en_el_finder() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(38_000), "38 KB");
        assert_eq!(size(1_250_000), "1.2 MB");
        assert_eq!(size(494_384_795_648), "494 GB");
        assert_eq!(size(28_970_000_000), "29.0 GB");
        assert_eq!(thousands(4_915_643), "4\u{a0}915\u{a0}643");
        assert_eq!(thousands(12), "12");
    }
}
