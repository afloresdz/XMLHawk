//! Colores y estilo de la aplicación.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

// Resaltado de sintaxis
pub const SYN_PUNCT: Color32 = Color32::from_rgb(0x5a, 0x6b, 0x7b);
pub const SYN_ELEMENT: Color32 = Color32::from_rgb(0x1f, 0x5a, 0xa6);
pub const SYN_ATTR: Color32 = Color32::from_rgb(0xb3, 0x54, 0x1e);
pub const SYN_VALUE: Color32 = Color32::from_rgb(0x2e, 0x7d, 0x32);
pub const SYN_TEXT: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
pub const SYN_COMMENT: Color32 = Color32::from_rgb(0x7a, 0x8a, 0x99);
pub const SYN_PI: Color32 = Color32::from_rgb(0x8e, 0x44, 0xad);
pub const SYN_CDATA: Color32 = Color32::from_rgb(0x6d, 0x4c, 0x41);
pub const SYN_ENTITY: Color32 = Color32::from_rgb(0xc6, 0x28, 0x28);

// Fondos de marcado
pub const BG_ERROR: Color32 = Color32::from_rgb(0xff, 0xcd, 0xd2);
pub const BG_INVALID: Color32 = Color32::from_rgb(0xfd, 0xe4, 0xe4);
pub const BG_MATCH: Color32 = Color32::from_rgb(0xff, 0xf3, 0x9d);
pub const BG_SELECTED: Color32 = Color32::from_rgb(0xd6, 0xe6, 0xfb);
pub const BG_SELECTED_STRONG: Color32 = Color32::from_rgb(0xff, 0xd8, 0x80);

// Cuadrícula
pub const GRID_BORDER: Color32 = Color32::from_rgb(0xb8, 0xc4, 0xd2);
pub const GRID_TABLE_HEADER: Color32 = Color32::from_rgb(0xdd, 0xe5, 0xef);
pub const GRID_ATTR_BG: Color32 = Color32::from_rgb(0xfd, 0xf6, 0xec);
pub const GRID_CELL_BG: Color32 = Color32::WHITE;

// Diagrama
pub const DIA_ELEMENT_FILL: Color32 = Color32::from_rgb(0xf3, 0xf8, 0xfe);
pub const DIA_ELEMENT_STROKE: Color32 = Color32::from_rgb(0x2f, 0x5f, 0x98);
pub const DIA_TYPE_FILL: Color32 = Color32::from_rgb(0xfb, 0xf6, 0xe9);
pub const DIA_TYPE_STROKE: Color32 = Color32::from_rgb(0x9a, 0x6b, 0x16);
pub const DIA_COMPOSITOR_FILL: Color32 = Color32::from_rgb(0xec, 0xef, 0xf3);
pub const DIA_COMPOSITOR_STROKE: Color32 = Color32::from_rgb(0x5f, 0x6b, 0x7a);
pub const DIA_LINE: Color32 = Color32::from_rgb(0x6f, 0x7d, 0x8c);
pub const DIA_ATTR_FILL: Color32 = Color32::from_rgb(0xfd, 0xf6, 0xec);
pub const DIA_ATTR_STROKE: Color32 = Color32::from_rgb(0xc8, 0x8a, 0x4a);
pub const DIA_SELECTED: Color32 = Color32::from_rgb(0xf0, 0x8c, 0x00);
pub const DIA_GRID_DOT: Color32 = Color32::from_rgb(0xe3, 0xe8, 0xee);

pub const MUTED: Color32 = Color32::from_rgb(0x6b, 0x77, 0x85);
pub const OK: Color32 = Color32::from_rgb(0x2e, 0x7d, 0x32);
pub const ERROR: Color32 = Color32::from_rgb(0xc6, 0x28, 0x28);
pub const WARN: Color32 = Color32::from_rgb(0xb2, 0x6a, 0x00);
pub const ACCENT: Color32 = Color32::from_rgb(0x1f, 0x5a, 0xa6);

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn prop(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Estilo general: tema claro y sobrio, pensado para trabajo de oficina.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|style| {
        style.text_styles.insert(TextStyle::Body, prop(13.5));
        style.text_styles.insert(TextStyle::Button, prop(13.5));
        style.text_styles.insert(TextStyle::Monospace, mono(13.0));
        style.text_styles.insert(TextStyle::Small, prop(11.0));
        style.text_styles.insert(TextStyle::Heading, prop(17.0));
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 3.0);
        style.spacing.interact_size.y = 22.0;
        let v = &mut style.visuals;
        v.panel_fill = Color32::from_rgb(0xf4, 0xf6, 0xf9);
        v.window_fill = Color32::from_rgb(0xfb, 0xfc, 0xfd);
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(0xf3, 0xf6, 0xfa);
        v.selection.bg_fill = Color32::from_rgb(0xb9, 0xd4, 0xf5);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0xd5, 0xdb, 0xe3));
        let r = CornerRadius::same(3);
        v.widgets.noninteractive.corner_radius = r;
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.corner_radius = r;
        v.widgets.open.corner_radius = r;
    });
}
