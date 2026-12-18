//! Identidad visual de XMLHawk: paleta, tipografías, iconos y estilo.
//!
//! Colores de marca: Hawk Graphite `#101820`, Hawk Mint `#46E0B8`,
//! Hawk Slate `#2D4864` y Hawk Cloud `#F7FAFA`. Tipografías: Inter (interfaz)
//! y JetBrains Mono (editor). Iconos: Lucide.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, RichText, Stroke, TextStyle, Theme};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const GRAPHITE: Color32 = Color32::from_rgb(0x10, 0x18, 0x20);
pub const MINT: Color32 = Color32::from_rgb(0x46, 0xe0, 0xb8);
pub const MINT_DARK: Color32 = Color32::from_rgb(0x08, 0x7f, 0x6d);
pub const SLATE: Color32 = Color32::from_rgb(0x2d, 0x48, 0x64);
pub const CLOUD: Color32 = Color32::from_rgb(0xf7, 0xfa, 0xfa);

/// Iconos de Lucide (fuente recortada en `assets/fonts/lucide-subset.ttf`).
#[allow(dead_code)]
pub mod icon {
    pub const NEW: &str = "\u{e0c9}";
    pub const OPEN: &str = "\u{e247}";
    pub const SAVE: &str = "\u{e14d}";
    pub const UNDO: &str = "\u{e2a1}";
    pub const REDO: &str = "\u{e2a0}";
    pub const CHECK: &str = "\u{e226}";
    pub const VALIDATE: &str = "\u{e1ff}";
    pub const FORMAT: &str = "\u{e185}";
    pub const SEARCH: &str = "\u{e151}";
    pub const PLAY: &str = "\u{e13c}";
    pub const FILE_CODE: &str = "\u{e0c3}";
    pub const TABLE: &str = "\u{e2f9}";
    pub const SCHEMA: &str = "\u{e125}";
    pub const CLOSE: &str = "\u{e1b2}";
    pub const SUN: &str = "\u{e178}";
    pub const MOON: &str = "\u{e11e}";
    pub const FILE_CHECK: &str = "\u{e0c1}";
    pub const INFO: &str = "\u{e0f9}";
    pub const WARN: &str = "\u{e193}";
    pub const ERROR: &str = "\u{e084}";
    pub const MESSAGES: &str = "\u{e117}";
    pub const TREE: &str = "\u{e408}";
    pub const COPY: &str = "\u{e09e}";
    pub const ZOOM_IN: &str = "\u{e1b6}";
    pub const ZOOM_OUT: &str = "\u{e1b7}";
    pub const REFRESH: &str = "\u{e145}";
    pub const PLUS: &str = "\u{e13d}";
    pub const TRASH: &str = "\u{e18e}";
    pub const EDIT: &str = "\u{e1f9}";
    pub const ERASE: &str = "\u{e28f}";
    pub const EYE: &str = "\u{e0ba}";
    pub const CODE: &str = "\u{e206}";
    pub const BRACES: &str = "\u{e36a}";
    pub const FILE: &str = "\u{e0c0}";
}

/// Colores de la interfaz para un modo (oscuro o claro).
pub struct Palette {
    pub dark: bool,
    // Marca y estado
    pub accent: Color32,
    pub muted: Color32,
    pub text: Color32,
    pub ok: Color32,
    pub info: Color32,
    pub warn: Color32,
    pub error: Color32,
    // Interfaz
    pub panel: Color32,
    pub editor_bg: Color32,
    pub surface: Color32,
    pub faint: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub button_bg: Color32,
    pub button_hover: Color32,
    pub selection: Color32,
    pub gutter_bg: Color32,
    pub gutter_line: Color32,
    pub tab_bg: Color32,
    pub tab_active_bg: Color32,
    pub banner_warn_bg: Color32,
    // Resaltado de sintaxis
    pub syn_punct: Color32,
    pub syn_element: Color32,
    pub syn_attr: Color32,
    pub syn_value: Color32,
    pub syn_text: Color32,
    pub syn_comment: Color32,
    pub syn_pi: Color32,
    pub syn_cdata: Color32,
    pub syn_entity: Color32,
    // Fondos de marcado
    pub bg_error: Color32,
    pub bg_invalid: Color32,
    pub bg_match: Color32,
    pub bg_selected: Color32,
    pub bg_selected_strong: Color32,
    // Cuadrícula
    pub grid_border: Color32,
    pub grid_table_header: Color32,
    pub grid_attr_bg: Color32,
    pub grid_cell_bg: Color32,
    pub placeholder: Color32,
    // Diagrama
    pub dia_canvas: Color32,
    pub dia_element_fill: Color32,
    pub dia_element_stroke: Color32,
    pub dia_type_fill: Color32,
    pub dia_type_stroke: Color32,
    pub dia_compositor_fill: Color32,
    pub dia_compositor_stroke: Color32,
    pub dia_line: Color32,
    pub dia_attr_fill: Color32,
    pub dia_attr_stroke: Color32,
    pub dia_attr_optional: Color32,
    pub dia_selected: Color32,
    pub dia_grid_dot: Color32,
    pub dia_name: Color32,
    pub dia_doc: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub static DARK_PALETTE: Palette = Palette {
    dark: true,
    accent: MINT,
    muted: rgb(0x84, 0x96, 0xa8),
    text: rgb(0xe4, 0xeb, 0xf1),
    ok: MINT,
    info: rgb(0x7d, 0xb5, 0xff),
    warn: rgb(0xf6, 0xc7, 0x68),
    error: rgb(0xf8, 0x71, 0x71),
    panel: GRAPHITE,
    editor_bg: rgb(0x0c, 0x13, 0x1a),
    surface: rgb(0x13, 0x1d, 0x27),
    faint: rgb(0x16, 0x22, 0x2d),
    border: SLATE,
    border_subtle: rgb(0x22, 0x36, 0x4a),
    button_bg: rgb(0x18, 0x25, 0x31),
    button_hover: rgb(0x21, 0x34, 0x45),
    selection: rgb(0x1e, 0x4d, 0x45),
    gutter_bg: rgb(0x0e, 0x16, 0x1e),
    gutter_line: rgb(0x22, 0x36, 0x4a),
    tab_bg: rgb(0x13, 0x1d, 0x27),
    tab_active_bg: rgb(0x0c, 0x13, 0x1a),
    banner_warn_bg: rgb(0x3a, 0x31, 0x18),
    syn_punct: rgb(0x6f, 0x83, 0x96),
    syn_element: rgb(0x7d, 0xb5, 0xff),
    syn_attr: MINT,
    syn_value: rgb(0xf6, 0xc7, 0x68),
    syn_text: rgb(0xe4, 0xeb, 0xf1),
    syn_comment: rgb(0x6f, 0x83, 0x96),
    syn_pi: rgb(0xc3, 0xa6, 0xff),
    syn_cdata: rgb(0xe0, 0xa8, 0x6e),
    syn_entity: rgb(0xf8, 0x71, 0x71),
    bg_error: rgb(0x4b, 0x1e, 0x25),
    bg_invalid: rgb(0x3d, 0x1d, 0x24),
    bg_match: rgb(0x4a, 0x41, 0x20),
    bg_selected: rgb(0x1b, 0x34, 0x46),
    bg_selected_strong: rgb(0x1e, 0x5c, 0x50),
    grid_border: SLATE,
    grid_table_header: rgb(0x1b, 0x2c, 0x3c),
    grid_attr_bg: rgb(0x1a, 0x26, 0x30),
    grid_cell_bg: rgb(0x11, 0x1b, 0x24),
    placeholder: rgb(0x3d, 0x52, 0x66),
    dia_canvas: rgb(0x0e, 0x16, 0x20),
    dia_element_fill: rgb(0x13, 0x26, 0x3a),
    dia_element_stroke: rgb(0x7d, 0xb5, 0xff),
    dia_type_fill: rgb(0x2a, 0x26, 0x18),
    dia_type_stroke: rgb(0xf6, 0xc7, 0x68),
    dia_compositor_fill: rgb(0x1b, 0x2a, 0x38),
    dia_compositor_stroke: rgb(0x8f, 0xa6, 0xbc),
    dia_line: rgb(0x4e, 0x6a, 0x85),
    dia_attr_fill: rgb(0x17, 0x24, 0x2b),
    dia_attr_stroke: rgb(0x2f, 0x8f, 0x78),
    dia_attr_optional: rgb(0x7f, 0xbf, 0xad),
    dia_selected: MINT,
    dia_grid_dot: rgb(0x1a, 0x27, 0x33),
    dia_name: CLOUD,
    dia_doc: rgb(0x84, 0x96, 0xa8),
};

pub static LIGHT_PALETTE: Palette = Palette {
    dark: false,
    accent: MINT_DARK,
    muted: rgb(0x5f, 0x6f, 0x7e),
    text: GRAPHITE,
    ok: MINT_DARK,
    info: rgb(0x1d, 0x5f, 0xa8),
    warn: rgb(0x9a, 0x64, 0x00),
    error: rgb(0xc6, 0x2f, 0x2f),
    panel: CLOUD,
    editor_bg: Color32::WHITE,
    surface: Color32::WHITE,
    faint: rgb(0xf0, 0xf4, 0xf6),
    border: rgb(0xc5, 0xd1, 0xdb),
    border_subtle: rgb(0xdd, 0xe4, 0xea),
    button_bg: rgb(0xe8, 0xee, 0xf2),
    button_hover: rgb(0xdb, 0xe5, 0xec),
    selection: rgb(0xbf, 0xf2, 0xe4),
    gutter_bg: rgb(0xee, 0xf2, 0xf5),
    gutter_line: rgb(0xd5, 0xdb, 0xe3),
    tab_bg: rgb(0xe6, 0xec, 0xf0),
    tab_active_bg: Color32::WHITE,
    banner_warn_bg: rgb(0xff, 0xf4, 0xe5),
    syn_punct: rgb(0x5f, 0x6f, 0x7e),
    syn_element: rgb(0x1d, 0x5f, 0xa8),
    syn_attr: MINT_DARK,
    syn_value: rgb(0xa1, 0x5c, 0x00),
    syn_text: GRAPHITE,
    syn_comment: rgb(0x7a, 0x88, 0x96),
    syn_pi: rgb(0x7a, 0x3f, 0xb0),
    syn_cdata: rgb(0x6d, 0x4c, 0x41),
    syn_entity: rgb(0xc6, 0x2f, 0x2f),
    bg_error: rgb(0xff, 0xd3, 0xd3),
    bg_invalid: rgb(0xfd, 0xe4, 0xe4),
    bg_match: rgb(0xff, 0xf1, 0xa8),
    bg_selected: rgb(0xd8, 0xec, 0xfa),
    bg_selected_strong: rgb(0xbf, 0xf2, 0xe4),
    grid_border: rgb(0xc5, 0xd1, 0xdb),
    grid_table_header: rgb(0xe3, 0xeb, 0xf1),
    grid_attr_bg: rgb(0xf3, 0xfa, 0xf8),
    grid_cell_bg: Color32::WHITE,
    placeholder: rgb(0xc0, 0xc8, 0xd0),
    dia_canvas: Color32::WHITE,
    dia_element_fill: rgb(0xf1, 0xf7, 0xfe),
    dia_element_stroke: SLATE,
    dia_type_fill: rgb(0xfb, 0xf6, 0xe9),
    dia_type_stroke: rgb(0x9a, 0x6b, 0x16),
    dia_compositor_fill: rgb(0xec, 0xef, 0xf3),
    dia_compositor_stroke: rgb(0x5f, 0x6b, 0x7a),
    dia_line: rgb(0x6f, 0x7d, 0x8c),
    dia_attr_fill: rgb(0xf1, 0xfb, 0xf8),
    dia_attr_stroke: rgb(0x5f, 0xb8, 0xa2),
    dia_attr_optional: rgb(0x4f, 0x8f, 0x82),
    dia_selected: MINT_DARK,
    dia_grid_dot: rgb(0xe3, 0xe8, 0xee),
    dia_name: GRAPHITE,
    dia_doc: rgb(0x55, 0x60, 0x6e),
};

static DARK: AtomicBool = AtomicBool::new(true);

/// Paleta del modo activo.
pub fn c() -> &'static Palette {
    if DARK.load(Ordering::Relaxed) { &DARK_PALETTE } else { &LIGHT_PALETTE }
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn prop(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Inter seminegrita, para títulos.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("seminegrita".into()))
}

/// Texto con un icono de Lucide delante.
pub fn with_icon(icon: &str, label: &str) -> String {
    if label.is_empty() { icon.to_string() } else { format!("{icon}  {label}") }
}

/// Botón para mostrar u ocultar un panel lateral: un rectángulo con su franja
/// izquierda (rellena si el panel está a la vista). Se dibuja a mano porque el
/// subconjunto de iconos no trae ese símbolo.
pub fn panel_toggle(ui: &mut egui::Ui, open: bool, tip: &str) -> egui::Response {
    let size = egui::vec2(28.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let visuals = ui.style().interact_selectable(&resp, open);
    if resp.hovered() || open {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    let color = if open { c().accent } else { visuals.fg_stroke.color };
    let glyph = egui::Rect::from_center_size(rect.center(), egui::vec2(15.0, 12.0));
    let stroke = egui::Stroke::new(1.3, color);
    ui.painter().rect_stroke(glyph, 2.0, stroke, egui::StrokeKind::Inside);
    let split = glyph.left() + 5.0;
    ui.painter().line_segment([egui::pos2(split, glyph.top()), egui::pos2(split, glyph.bottom())], stroke);
    if open {
        let bar = egui::Rect::from_min_max(glyph.min + egui::vec2(1.5, 1.5), egui::pos2(split, glyph.bottom() - 1.5));
        ui.painter().rect_filled(bar, 1.0, color);
    }
    resp.on_hover_text(tip)
}

/// Botón de acción principal: menta con texto grafito.
pub fn primary_button(label: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.into()).color(GRAPHITE).font(semibold(13.5))).fill(MINT)
}

/// Carga las tipografías de la marca (y los iconos) en egui.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let data = |bytes: &'static [u8]| Arc::new(egui::FontData::from_static(bytes));
    fonts.font_data.insert("inter".into(), data(include_bytes!("../assets/fonts/Inter-Regular.otf")));
    fonts.font_data.insert("inter-semibold".into(), data(include_bytes!("../assets/fonts/Inter-SemiBold.otf")));
    fonts.font_data.insert("jetbrains-mono".into(), data(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")));
    fonts.font_data.insert("lucide".into(), data(include_bytes!("../assets/fonts/lucide-subset.ttf")));
    let prop_fallbacks = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // Lucide va primero: solo tiene iconos (zona de uso privado), y así ninguna
    // otra fuente con glifos propios en esa zona se le adelanta.
    if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        f.insert(0, "inter".into());
        f.insert(0, "lucide".into());
    }
    if let Some(f) = fonts.families.get_mut(&FontFamily::Monospace) {
        f.insert(0, "jetbrains-mono".into());
        f.insert(0, "lucide".into());
    }
    let mut semi = vec!["lucide".to_string(), "inter-semibold".to_string()];
    semi.extend(prop_fallbacks);
    fonts.families.insert(FontFamily::Name("seminegrita".into()), semi);
    ctx.set_fonts(fonts);
}

fn style_for(style: &mut egui::Style, p: &Palette) {
    style.text_styles.insert(TextStyle::Body, prop(13.5));
    style.text_styles.insert(TextStyle::Button, prop(13.5));
    style.text_styles.insert(TextStyle::Monospace, mono(13.0));
    style.text_styles.insert(TextStyle::Small, prop(11.0));
    style.text_styles.insert(TextStyle::Heading, semibold(17.0));
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    style.spacing.interact_size.y = 24.0;
    let v = &mut style.visuals;
    *v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    // Los paneles no pintan fondo: la ventana ya se borra con su color
    // (`XmlHawkApp::clear_color`). Sin GPU (máquinas virtuales) cada fondo es un
    // rectángulo del tamaño del panel que el rasterizador por software pinta
    // píxel a píxel, y con los paneles anidados se repetía hasta tres veces.
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.editor_bg;
    v.faint_bg_color = p.faint;

    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(if p.dark { 90 } else { 30 }) };
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;
    let r = CornerRadius::same(4);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border_subtle);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = p.button_bg;
    w.inactive.weak_bg_fill = p.button_bg;
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    // Borde discreto: hace visibles las casillas sin marcar y separa los botones.
    w.inactive.bg_stroke = Stroke::new(1.0, p.border_subtle);
    w.inactive.corner_radius = r;
    w.hovered.bg_fill = p.button_hover;
    w.hovered.weak_bg_fill = p.button_hover;
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.hovered.corner_radius = r;
    w.active.bg_fill = p.selection;
    w.active.weak_bg_fill = p.selection;
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.corner_radius = r;
    w.open.bg_fill = p.button_hover;
    w.open.weak_bg_fill = p.button_hover;
    w.open.corner_radius = r;
}

/// Prepara fuentes y estilos de los dos modos, y activa el indicado.
pub fn setup(ctx: &egui::Context, dark: bool) {
    install_fonts(ctx);
    ctx.style_mut_of(Theme::Dark, |s| style_for(s, &DARK_PALETTE));
    ctx.style_mut_of(Theme::Light, |s| style_for(s, &LIGHT_PALETTE));
    set_dark(ctx, dark);
}

pub fn set_dark(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    ctx.set_theme(if dark { Theme::Dark } else { Theme::Light });
}
