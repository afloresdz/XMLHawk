//! Vista de cuadrícula: el documento como tablas anidadas.
//!
//! - Cada elemento es una fila: a la izquierda su nombre, a la derecha su
//!   contenido (un valor o un bloque anidado con atributos e hijos).
//! - Los elementos hermanos repetidos con el mismo nombre se muestran como
//!   una tabla: una fila por elemento y una columna por atributo o hijo.
//! - Doble clic sobre un valor o un nombre para editarlo. Clic derecho para
//!   añadir, duplicar o eliminar nodos.

use xmlhawk_core::i18n::l;
use xmlhawk_core::tr;
use crate::tab::{CellEdit, DocTab, EditTarget, GridState, RowHeights};
use crate::theme::{with_icon, *};
use eframe::egui::{self, Color32, RichText, Sense, Stroke};
use xmlhawk_core::doc::{Document, NodeId, NodeKind};
use xmlhawk_core::edit::{self, Patch};
use xmlhawk_core::xpath::XPathItem;
use std::collections::{HashMap, HashSet};

/// Filas máximas de una tabla (las que no se ven no se dibujan).
const MAX_TABLE_ROWS: usize = 200_000;
/// Separación entre celdas de las cuadrículas (horizontal, vertical).
const SPACING: egui::Vec2 = egui::vec2(10.0, 3.0);
/// Altura supuesta de una fila aún no dibujada.
const DEFAULT_ROW: f32 = 23.0;

pub enum GridAction {
    Patch(Vec<Patch>),
    Select(NodeId, Option<usize>),
    Toggle(String, usize),
    ToggleList(String),
    StartEdit(CellEdit),
    CancelEdit,
    CopyText(String),
    ShowInText(NodeId),
    Error(String),
}

struct Cx<'a> {
    source: &'a str,
    doc: &'a Document,
    keys: &'a [String],
    st: &'a GridState,
    editing: Option<CellEdit>,
    selected: Option<NodeId>,
    selected_attr: Option<usize>,
    matches: HashSet<NodeId>,
    attr_matches: HashSet<(NodeId, usize)>,
    /// Errores de validación por nodo y por atributo.
    invalid: HashMap<NodeId, Vec<String>>,
    invalid_attrs: HashMap<(NodeId, usize), Vec<String>>,
    editable: bool,
    actions: Vec<GridAction>,
    /// Nodos cuyas filas se dibujan siempre aunque no se vean: la selección y
    /// la celda en edición, con sus antepasados.
    pinned: HashSet<NodeId>,
    /// Identifica documento, tema, zoom e idioma: si cambia, se vuelven a medir las filas.
    layout_key: u64,
}

/// Filas que se saltan si no se ven: en vez de dibujarlas se ocupa su sitio con
/// huecos del mismo tamaño, sin crear widgets. Las alturas se miden al dibujar
/// cada fila; las que aún no se han dibujado usan la media de las medidas.
///
/// Mientras se dibuja la tabla, sus alturas salen del estado compartido y
/// vuelven al terminar (`Drop`): así una tabla anidada en una fila no choca
/// con la de fuera.
struct RowSkipper<'a> {
    st: &'a GridState,
    key: String,
    rows: RowHeights,
    /// Anchura de cada columna (la que da la cuadrícula a la cabecera).
    col_widths: Vec<f32>,
    average: f32,
    /// Ya se ocupó una fila con todas las columnas en este fotograma (basta una
    /// para que la cuadrícula conserve las anchuras; el resto ocupa una celda).
    widths_kept: std::cell::Cell<bool>,
}

impl Drop for RowSkipper<'_> {
    fn drop(&mut self) {
        let rows = std::mem::take(&mut self.rows);
        self.st.rows.borrow_mut().insert(std::mem::take(&mut self.key), rows);
    }
}

impl<'a> RowSkipper<'a> {
    fn new(st: &'a GridState, layout_key: u64, key: String, col_widths: Vec<f32>) -> Self {
        let mut rows = st.rows.borrow_mut().remove(&key).unwrap_or_default();
        if rows.layout_key != layout_key {
            rows.layout_key = layout_key;
            rows.clear();
        }
        let average = rows.average().unwrap_or(DEFAULT_ROW);
        RowSkipper { st, key, rows, col_widths, average, widths_kept: std::cell::Cell::new(false) }
    }

    /// Si la fila `row` no se ve (y no está fijada), ocupa su sitio y devuelve `true`.
    fn skip(&self, ui: &mut egui::Ui, row: usize, pinned: bool) -> bool {
        if pinned {
            return false;
        }
        let h = self.rows.get(row).unwrap_or(self.average);
        let top = ui.cursor().min;
        if ui.is_rect_visible(egui::Rect::from_min_size(top, egui::vec2(1.0, h))) {
            return false;
        }
        let height = (h - SPACING.y).max(0.0);
        if self.widths_kept.replace(true) {
            ui.allocate_space(egui::vec2(0.0, height));
        } else {
            for &w in &self.col_widths {
                ui.allocate_space(egui::vec2(w.max(0.0), height));
            }
        }
        ui.end_row();
        true
    }

    /// Anota la altura de una fila recién dibujada (desde `top`, antes de dibujarla).
    fn measured(&mut self, ui: &egui::Ui, row: usize, top: f32) {
        let h = ui.cursor().min.y - top;
        if h > 0.0 {
            self.rows.set(row, h);
        }
    }
}

pub fn show(ui: &mut egui::Ui, tab: &mut DocTab) -> Vec<GridAction> {
    let Some(doc) = tab.doc.as_ref() else {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(l("El documento no está bien formado.", "The document is not well-formed.")).color(c().error).size(15.0));
            ui.label(l("Corrige el error en la vista de texto para ver la cuadrícula.", "Fix the error in the text view to see the grid."));
        });
        return Vec::new();
    };
    let mut matches = HashSet::new();
    let mut attr_matches = HashSet::new();
    if tab.doc_current {
        if let Some(Ok(items)) = &tab.xpath.result {
            for it in items {
                match it {
                    XPathItem::Node(id) => {
                        matches.insert(*id);
                    }
                    XPathItem::Attribute(el, i) => {
                        attr_matches.insert((*el, *i));
                    }
                    XPathItem::Value { .. } => {}
                }
            }
        }
    }
    if !tab.doc_current {
        egui::Frame::new().fill(c().banner_warn_bg).inner_margin(6).show(ui, |ui| {
            ui.colored_label(
                c().warn,
                l("⚠ El texto tiene errores. Se muestra la última versión correcta, en solo lectura.", "⚠ The text has errors. Showing the last correct version, read-only."),
            );
        });
    }
    let (invalid, invalid_attrs) = tab.validation.as_ref().map(|v| v.by_node()).unwrap_or_default();
    // La selección y la celda en edición (y sus antepasados) se dibujan siempre.
    let mut pinned = HashSet::new();
    let edit_node = tab.grid.editing.as_ref().map(|e| match e.target {
        EditTarget::AttrValue(n, _) | EditTarget::AttrName(n, _) | EditTarget::ElementText(n) | EditTarget::NodeText(n) | EditTarget::ElementName(n) => n,
    });
    for start in [tab.selected, edit_node].into_iter().flatten() {
        let mut cur = Some(start);
        while let Some(n) = cur.filter(|&n| n < doc.nodes.len()) {
            pinned.insert(n);
            cur = doc.node(n).parent;
        }
    }
    let layout_key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (tab.version, is_dark(), ui.ctx().pixels_per_point().to_bits(), xmlhawk_core::i18n::lang() as u8).hash(&mut h);
        h.finish()
    };
    let mut cx = Cx {
        invalid,
        invalid_attrs,
        source: &tab.source,
        doc,
        keys: &tab.keys,
        st: &tab.grid,
        editing: tab.grid.editing.clone(),
        selected: tab.selected,
        selected_attr: tab.selected_attr,
        matches,
        attr_matches,
        editable: tab.doc_current,
        actions: Vec::new(),
        pinned,
        layout_key,
    };
    egui::ScrollArea::both()
        .id_salt(("scroll-cuadricula", tab.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            block(ui, "doc", |ui| {
                for &c in &cx.doc.node(xmlhawk_core::doc::ROOT).children.clone() {
                    let n = cx.doc.node(c);
                    match n.kind {
                        NodeKind::Element => element_row(ui, &mut cx, c, 1),
                        NodeKind::Comment | NodeKind::Pi => other_row(ui, &mut cx, c),
                        _ => {}
                    }
                }
            });
            ui.add_space(12.0);
        });
    if let Some(e) = cx.editing.take() {
        // Mantener el texto escrito entre fotogramas.
        if !cx.actions.iter().any(|a| matches!(a, GridAction::StartEdit(_) | GridAction::CancelEdit | GridAction::Patch(_))) {
            cx.actions.push(GridAction::StartEdit(e));
        }
    }
    cx.actions
}

/// Celda con el contenido alineado arriba a la izquierda.
fn top<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), add).inner
}

/// Bloque con borde que contiene una cuadrícula de dos columnas.
fn block(ui: &mut egui::Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut egui::Ui)) {
    top(ui, |ui| block_inner(ui, id, add));
}

thread_local! {
    /// ¿Se está dibujando sobre el fondo de un bloque? Entonces un bloque o una
    /// tabla anidados no necesitan pintar el suyo, que es del mismo color: sin
    /// GPU cada fondo se rasteriza píxel a píxel y los bloques anidados
    /// llegaban a duplicar el coste de pintar la cuadrícula.
    static ON_BLOCK_BG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Indica, mientras vive, si lo que queda debajo es el fondo de un bloque
/// (y al soltarse deja el valor anterior).
struct OnBlockBg(bool);

impl OnBlockBg {
    fn set(on_block_bg: bool) -> OnBlockBg {
        OnBlockBg(ON_BLOCK_BG.replace(on_block_bg))
    }
}

impl Drop for OnBlockBg {
    fn drop(&mut self) {
        ON_BLOCK_BG.set(self.0);
    }
}

/// Fondo de un bloque o tabla: transparente si ya está sobre otro bloque.
fn block_fill() -> Color32 {
    if ON_BLOCK_BG.get() { Color32::TRANSPARENT } else { c().grid_cell_bg }
}

fn block_inner(ui: &mut egui::Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, c().grid_border))
        .fill(block_fill())
        .inner_margin(egui::Margin::same(3))
        .corner_radius(2)
        .show(ui, |ui| {
            let _on_block = OnBlockBg::set(true);
            egui::Grid::new(id)
                .num_columns(2)
                .spacing(egui::vec2(10.0, 3.0))
                .min_row_height(20.0)
                .show(ui, |ui| add(ui));
        });
}

/// Triángulo de expandir/contraer.
fn toggle(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(14.0, 16.0), Sense::click());
    let ctr = rect.center();
    let color = if resp.hovered() { c().accent } else { c().muted };
    let pts = if open {
        vec![ctr + egui::vec2(-4.0, -2.0), ctr + egui::vec2(4.0, -2.0), ctr + egui::vec2(0.0, 3.0)]
    } else {
        vec![ctr + egui::vec2(-2.0, -4.0), ctr + egui::vec2(3.0, 0.0), ctr + egui::vec2(-2.0, 4.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    resp
}

fn spacer(ui: &mut egui::Ui) {
    ui.allocate_exact_size(egui::vec2(14.0, 16.0), Sense::hover());
}

#[derive(Clone, Copy)]
enum Icon {
    Element,
    Attribute,
    Namespace,
    Text,
    Comment,
    Pi,
    Table,
}

fn icon(ui: &mut egui::Ui, icon: Icon) {
    let (text, color) = match icon {
        Icon::Element => ("‹›", c().syn_element),
        Icon::Attribute => ("=", c().syn_attr),
        Icon::Namespace => ("ns", c().syn_pi),
        Icon::Text => ("Abc", c().syn_text),
        Icon::Comment => ("<!>", c().syn_comment),
        Icon::Pi => ("<?>", c().syn_pi),
        Icon::Table => ("", c().syn_element),
    };
    if let Icon::Table = icon {
        // Pequeña tabla dibujada a mano.
        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
        let r = egui::Rect::from_center_size(rect.center(), egui::vec2(12.0, 10.0));
        let p = ui.painter();
        p.rect_filled(r, 1.0, c().grid_cell_bg);
        p.rect_stroke(r, 1.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        p.rect_filled(egui::Rect::from_min_max(r.min, egui::pos2(r.max.x, r.min.y + 3.0)), 1.0, color);
        p.line_segment([egui::pos2(r.center().x, r.min.y), egui::pos2(r.center().x, r.max.y)], Stroke::new(1.0, color));
        p.line_segment([egui::pos2(r.min.x, r.center().y + 1.5), egui::pos2(r.max.x, r.center().y + 1.5)], Stroke::new(1.0, color));
        return;
    }
    ui.add_sized(
        egui::vec2(22.0, 16.0),
        egui::Label::new(RichText::new(text).monospace().size(11.0).color(color)).selectable(false),
    );
}

/// Texto para mostrar en una celda: primera línea, recortada.
fn display_value(v: &str) -> (String, bool) {
    let trimmed = v.trim();
    let first = trimmed.lines().next().unwrap_or("");
    let mut s: String = first.chars().take(70).collect();
    let cut = s.len() < first.len() || first.len() < trimmed.len();
    if cut {
        s.push('…');
    }
    (s, cut)
}

fn fill_for(cx: &Cx, id: NodeId, attr: Option<usize>) -> Color32 {
    let selected = cx.selected == Some(id) && cx.selected_attr == attr;
    let matched = match attr {
        Some(i) => cx.attr_matches.contains(&(id, i)),
        None => cx.matches.contains(&id),
    };
    let invalid = match attr {
        Some(i) => cx.invalid_attrs.contains_key(&(id, i)),
        None => cx.invalid.contains_key(&id),
    };
    if selected {
        c().bg_selected_strong
    } else if invalid {
        c().bg_invalid
    } else if matched {
        c().bg_match
    } else {
        Color32::TRANSPARENT
    }
}

/// Celda de valor editable con doble clic.
fn value_cell(ui: &mut egui::Ui, cx: &mut Cx, key: String, target: EditTarget, value: &str, owner: NodeId, attr: Option<usize>) {
    top(ui, |ui| value_cell_inner(ui, cx, key, target, value, owner, attr));
}

fn value_cell_inner(ui: &mut egui::Ui, cx: &mut Cx, key: String, target: EditTarget, value: &str, owner: NodeId, attr: Option<usize>) {
    if let Some(ed) = cx.editing.as_mut().filter(|e| e.key == key) {
        if !ed.options.is_empty() {
            // Lista cerrada según el esquema: desplegable.
            let mut chosen = None;
            let current = ed.buffer.clone();
            let combo = egui::ComboBox::from_id_salt(("valores", &key))
                .selected_text(RichText::new(&current).monospace())
                .width(200.0)
                .show_ui(ui, |ui| {
                    for o in &ed.options {
                        if ui.selectable_label(current.trim() == o, RichText::new(o).monospace()).clicked() {
                            chosen = Some(o.clone());
                        }
                    }
                });
            if !ed.focus_requested {
                // Abrir la lista directamente al empezar a editar.
                egui::Popup::open_id(ui.ctx(), combo.response.id.with("popup"));
                ed.focus_requested = true;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                cx.actions.push(GridAction::CancelEdit);
            } else if let Some(v) = chosen {
                ed.buffer = v;
                let ed = ed.clone();
                commit(cx, &ed);
            }
            return;
        }
        let multiline = ed.buffer.contains('\n');
        let te = if multiline {
            egui::TextEdit::multiline(&mut ed.buffer).desired_rows(3)
        } else {
            egui::TextEdit::singleline(&mut ed.buffer)
        };
        let resp = ui.add(te.desired_width(280.0));
        if !ed.focus_requested {
            resp.request_focus();
            ed.focus_requested = true;
        }
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            cx.actions.push(GridAction::CancelEdit);
        } else if resp.lost_focus() {
            let ed = ed.clone();
            commit(cx, &ed);
        }
        return;
    }
    let (shown, cut) = display_value(value);
    let fill = fill_for(cx, owner, attr);
    let resp = egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(3, 1))
        .corner_radius(2)
        .show(ui, |ui| {
            let text = if shown.is_empty() {
                RichText::new("·").color(c().placeholder)
            } else {
                RichText::new(shown).color(c().syn_text)
            };
            ui.add(egui::Label::new(text).sense(Sense::click()).selectable(false))
        })
        .inner;
    let resp = if cut { resp.on_hover_text(value) } else { resp };
    let problems = match attr {
        Some(i) => cx.invalid_attrs.get(&(owner, i)),
        None if matches!(target, EditTarget::ElementText(_)) => cx.invalid.get(&owner),
        None => None,
    };
    let resp = match problems {
        Some(p) => resp.on_hover_text(RichText::new(p.join("\n")).color(c().error)),
        None => resp,
    };
    if resp.double_clicked() {
        start_edit(cx, key, target, value.to_string());
    } else if resp.clicked() {
        cx.actions.push(GridAction::Select(owner, attr));
    }
}

fn start_edit(cx: &mut Cx, key: String, target: EditTarget, value: String) {
    if !cx.editable {
        cx.actions.push(GridAction::Error(l("Corrige primero los errores del texto para poder editar.", "Fix the errors in the text first to be able to edit.").into()));
        return;
    }
    cx.actions.push(GridAction::StartEdit(CellEdit { key, target, buffer: value, focus_requested: false, options: Vec::new() }));
}

fn commit(cx: &mut Cx, ed: &CellEdit) {
    let (doc, src) = (cx.doc, cx.source);
    let v = ed.buffer.as_str();
    let check_name = |cx: &mut Cx| -> bool {
        if edit::is_valid_name(v) {
            true
        } else {
            cx.actions.push(GridAction::Error(tr!("«{v}» no es un nombre XML válido.", "“{v}” is not a valid XML name.")));
            cx.actions.push(GridAction::CancelEdit);
            false
        }
    };
    let patches = match &ed.target {
        EditTarget::AttrValue(el, i) => {
            if doc.node(*el).attributes[*i].value == v {
                cx.actions.push(GridAction::CancelEdit);
                return;
            }
            vec![edit::set_attribute_value(src, doc, *el, *i, v)]
        }
        EditTarget::AttrName(el, i) => {
            if doc.node(*el).attributes[*i].name.display() == v || !check_name(cx) {
                cx.actions.push(GridAction::CancelEdit);
                return;
            }
            vec![edit::rename_attribute(doc, *el, *i, v)]
        }
        EditTarget::ElementText(el) => {
            if doc.simple_text(*el) == v {
                cx.actions.push(GridAction::CancelEdit);
                return;
            }
            edit::set_element_text(doc, *el, v).into_iter().collect()
        }
        EditTarget::NodeText(id) => {
            if doc.node(*id).text == v {
                cx.actions.push(GridAction::CancelEdit);
                return;
            }
            edit::set_node_text(doc, *id, v).into_iter().collect()
        }
        EditTarget::ElementName(el) => {
            if doc.node(*el).name.display() == v || !check_name(cx) {
                cx.actions.push(GridAction::CancelEdit);
                return;
            }
            edit::rename_element(src, doc, *el, v)
        }
    };
    cx.actions.push(GridAction::Patch(patches));
}

/// Nombre libre para un atributo nuevo.
fn free_attr_name(doc: &Document, el: NodeId) -> String {
    let n = doc.node(el);
    (1..)
        .map(|i| {
            let base = l("atributo", "attribute");
            if i == 1 { base.to_string() } else { format!("{base}{i}") }
        })
        .find(|name| !n.attributes.iter().any(|a| a.name.display() == *name))
        .unwrap()
}

fn element_menu(ui: &mut egui::Ui, cx: &mut Cx, el: NodeId) {
    let (doc, src) = (cx.doc, cx.source);
    ui.set_min_width(190.0);
    ui.add_enabled_ui(cx.editable, |ui| {
        if ui.button(with_icon(icon::EDIT, l("Cambiar nombre", "Rename"))).clicked() {
            let key = format!("{}#nombre", cx.keys[el]);
            start_edit(cx, key, EditTarget::ElementName(el), doc.node(el).name.display());
            ui.close();
        }
        if ui.button(with_icon(icon::PLUS, l("Añadir atributo", "Add attribute"))).clicked() {
            let name = free_attr_name(doc, el);
            cx.actions.push(GridAction::Patch(vec![edit::add_attribute(doc, el, &name, "")]));
            ui.close();
        }
        if ui.button(with_icon(icon::PLUS, l("Añadir elemento hijo", "Add child element"))).clicked() {
            cx.actions.push(GridAction::Patch(vec![edit::add_child_element(src, doc, el, l("elemento", "element"))]));
            ui.close();
        }
        if doc.node(el).parent.is_some_and(|p| doc.node(p).is_element()) {
            if ui.button(with_icon(icon::PLUS, l("Insertar elemento detrás", "Insert element after"))).clicked() {
                cx.actions.push(GridAction::Patch(vec![edit::add_sibling_after(src, doc, el, l("elemento", "element"))]));
                ui.close();
            }
            if ui.button(with_icon(icon::COPY, l("Duplicar", "Duplicate"))).clicked() {
                cx.actions.push(GridAction::Patch(vec![edit::duplicate_node(src, doc, el)]));
                ui.close();
            }
        }
    });
    ui.separator();
    if ui.button(l("Copiar XPath", "Copy XPath")).clicked() {
        cx.actions.push(GridAction::CopyText(doc.xpath_of(el)));
        ui.close();
    }
    if ui.button(with_icon(icon::EYE, l("Mostrar en el texto", "Show in text"))).clicked() {
        cx.actions.push(GridAction::ShowInText(el));
        ui.close();
    }
    if doc.node(el).parent.is_some_and(|p| doc.node(p).is_element()) {
        ui.separator();
        ui.add_enabled_ui(cx.editable, |ui| {
            if ui.button(RichText::new(with_icon(icon::TRASH, l("Eliminar", "Delete"))).color(c().error)).clicked() {
                cx.actions.push(GridAction::Patch(vec![edit::delete_node(src, doc, el)]));
                ui.close();
            }
        });
    }
}

/// Celda con el nombre de un elemento (con triángulo, icono y menú contextual).
fn element_name_cell(ui: &mut egui::Ui, cx: &mut Cx, el: NodeId, depth: usize, expandable: bool, expanded: bool, suffix: Option<String>) {
    let key = cx.keys[el].clone();
    let name_key = format!("{key}#nombre");
    top(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if expandable {
            if toggle(ui, expanded).clicked() {
                cx.actions.push(GridAction::Toggle(key.clone(), depth));
            }
        } else {
            spacer(ui);
        }
        icon(ui, Icon::Element);
        if cx.editing.as_ref().is_some_and(|e| e.key == name_key) {
            value_cell(ui, cx, name_key, EditTarget::ElementName(el), &cx.doc.node(el).name.display(), el, None);
            return;
        }
        let fill = fill_for(cx, el, None);
        let resp = egui::Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(3, 1))
            .corner_radius(2)
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(cx.doc.node(el).name.display()).color(c().syn_element).strong())
                        .sense(Sense::click())
                        .selectable(false),
                )
            })
            .inner;
        if let Some(s) = suffix {
            ui.label(RichText::new(s).color(c().muted).small());
        }
        let resp = match cx.invalid.get(&el) {
            Some(p) => resp.on_hover_text(RichText::new(p.join("\n")).color(c().error)),
            None => resp,
        };
        if resp.double_clicked() {
            if expandable {
                cx.actions.push(GridAction::Toggle(key.clone(), depth));
            } else {
                start_edit(cx, name_key, EditTarget::ElementName(el), cx.doc.node(el).name.display());
            }
        } else if resp.clicked() {
            cx.actions.push(GridAction::Select(el, None));
        }
        resp.context_menu(|ui| element_menu(ui, cx, el));
    });
}

fn summary(doc: &Document, el: NodeId) -> String {
    let n = doc.node(el);
    let attrs = n.attributes.len();
    let kids = doc.element_children(el).count();
    let mut parts = Vec::new();
    if attrs > 0 {
        parts.push(if attrs == 1 { l("1 atributo", "1 attribute").to_string() } else { tr!("{attrs} atributos", "{attrs} attributes") });
    }
    if kids > 0 {
        parts.push(if kids == 1 { l("1 elemento", "1 element").to_string() } else { tr!("{kids} elementos", "{kids} elements") });
    }
    if doc.is_simple_element(el) {
        let (t, _) = display_value(&doc.simple_text(el));
        if !t.is_empty() {
            parts.push(xmlhawk_core::i18n::q(&t));
        }
    }
    if parts.is_empty() {
        l("(vacío)", "(empty)").to_string()
    } else {
        parts.join(", ")
    }
}

/// Una fila de cuadrícula para un elemento.
fn element_row(ui: &mut egui::Ui, cx: &mut Cx, el: NodeId, depth: usize) {
    let n = cx.doc.node(el);
    let simple = cx.doc.is_simple_element(el);
    let expandable = !(simple && n.attributes.is_empty() && n.ns_decls.is_empty());
    let key = cx.keys[el].clone();
    let expanded = expandable && cx.st.is_expanded(&key, depth);
    element_name_cell(ui, cx, el, depth, expandable, expanded, None);
    if !expandable {
        let v = cx.doc.simple_text(el);
        value_cell(ui, cx, format!("{key}#texto"), EditTarget::ElementText(el), &v, el, None);
    } else if expanded {
        block(ui, &key, |ui| content_rows(ui, cx, el, depth));
    } else {
        top(ui, |ui| ui.label(RichText::new(summary(cx.doc, el)).color(c().muted).italics()));
    }
    ui.end_row();
}

/// Filas de contenido de un elemento: espacios de nombres, atributos, texto e hijos.
fn content_rows(ui: &mut egui::Ui, cx: &mut Cx, el: NodeId, depth: usize) {
    let doc = cx.doc;
    let n = doc.node(el);
    let key = cx.keys[el].clone();
    for d in &n.ns_decls {
        top(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            spacer(ui);
            icon(ui, Icon::Namespace);
            let name = match &d.prefix {
                Some(p) => format!("xmlns:{p}"),
                None => "xmlns".to_string(),
            };
            ui.label(RichText::new(name).color(c().syn_pi));
        });
        ui.label(RichText::new(&d.uri).color(c().muted));
        ui.end_row();
    }
    for (i, a) in n.attributes.iter().enumerate() {
        let akey = format!("{key}/@{}", a.name.display());
        let name_key = format!("{akey}#nombre");
        top(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            spacer(ui);
            icon(ui, Icon::Attribute);
            if cx.editing.as_ref().is_some_and(|e| e.key == name_key) {
                value_cell(ui, cx, name_key.clone(), EditTarget::AttrName(el, i), &a.name.display(), el, Some(i));
                return;
            }
            let fill = fill_for(cx, el, Some(i));
            let resp = egui::Frame::new()
                .fill(if fill == Color32::TRANSPARENT { c().grid_attr_bg } else { fill })
                .inner_margin(egui::Margin::symmetric(3, 1))
                .corner_radius(2)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(a.name.display()).color(c().syn_attr))
                            .sense(Sense::click())
                            .selectable(false),
                    )
                })
                .inner;
            if resp.double_clicked() {
                start_edit(cx, name_key.clone(), EditTarget::AttrName(el, i), a.name.display());
            } else if resp.clicked() {
                cx.actions.push(GridAction::Select(el, Some(i)));
            }
            resp.context_menu(|ui| {
                ui.add_enabled_ui(cx.editable, |ui| {
                    if ui.button(l("Cambiar nombre", "Rename")).clicked() {
                        start_edit(cx, name_key.clone(), EditTarget::AttrName(el, i), a.name.display());
                        ui.close();
                    }
                    if ui.button(RichText::new(with_icon(icon::TRASH, l("Eliminar atributo", "Delete attribute"))).color(c().error)).clicked() {
                        cx.actions.push(GridAction::Patch(vec![edit::delete_attribute(cx.source, doc, el, i)]));
                        ui.close();
                    }
                });
                if ui.button(l("Copiar XPath", "Copy XPath")).clicked() {
                    cx.actions.push(GridAction::CopyText(format!("{}/@{}", doc.xpath_of(el), a.name.display())));
                    ui.close();
                }
            });
        });
        value_cell(ui, cx, akey, EditTarget::AttrValue(el, i), &a.value, el, Some(i));
        ui.end_row();
    }
    if doc.is_simple_element(el) {
        top(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            spacer(ui);
            icon(ui, Icon::Text);
        });
        let v = doc.simple_text(el);
        value_cell(ui, cx, format!("{key}#texto"), EditTarget::ElementText(el), &v, el, None);
        ui.end_row();
        return;
    }
    let kids: Vec<NodeId> = doc.significant_children(el).collect();
    let mut i = 0;
    while i < kids.len() {
        let c = kids[i];
        let cn = doc.node(c);
        match cn.kind {
            NodeKind::Element => {
                let mut run = 1;
                while i + run < kids.len() && doc.node(kids[i + run]).is_element() && doc.node(kids[i + run]).name == cn.name {
                    run += 1;
                }
                if run >= 2 {
                    group_row(ui, cx, &kids[i..i + run], depth + 1);
                } else {
                    element_row(ui, cx, c, depth + 1);
                }
                i += run;
            }
            NodeKind::Text => {
                top(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    spacer(ui);
                    icon(ui, Icon::Text);
                });
                let tkey = cx.keys[c].clone();
                value_cell(ui, cx, tkey, EditTarget::NodeText(c), &cn.text, c, None);
                ui.end_row();
                i += 1;
            }
            _ => {
                other_row(ui, cx, c);
                i += 1;
            }
        }
    }
}

/// Fila para comentarios e instrucciones de procesamiento.
fn other_row(ui: &mut egui::Ui, cx: &mut Cx, id: NodeId) {
    let n = cx.doc.node(id);
    top(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        spacer(ui);
        if n.kind == NodeKind::Comment {
            icon(ui, Icon::Comment);
        } else {
            icon(ui, Icon::Pi);
            ui.label(RichText::new(&n.name.local).color(c().syn_pi));
        }
    });
    let key = cx.keys[id].clone();
    value_cell(ui, cx, key, EditTarget::NodeText(id), &n.text.clone(), id, None);
    ui.end_row();
}

use crate::tab::TableCol as Col;

/// Fila para un grupo de elementos hermanos repetidos.
fn group_row(ui: &mut egui::Ui, cx: &mut Cx, items: &[NodeId], depth: usize) {
    let first = items[0];
    let gkey = format!("{}#grupo", cx.keys[first]);
    let expanded = cx.st.is_expanded(&gkey, depth);
    let as_list = cx.st.as_list.contains(&gkey);
    top(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if toggle(ui, expanded).clicked() {
            cx.actions.push(GridAction::Toggle(gkey.clone(), depth));
        }
        icon(ui, Icon::Table);
        let resp = ui.add(
            egui::Label::new(RichText::new(cx.doc.node(first).name.display()).color(c().syn_element).strong())
                .sense(Sense::click())
                .selectable(false),
        );
        ui.label(RichText::new(format!("({})", items.len())).color(c().muted));
        if resp.double_clicked() {
            cx.actions.push(GridAction::Toggle(gkey.clone(), depth));
        }
        resp.context_menu(|ui| {
            let label = if as_list { l("Mostrar como tabla", "Show as table") } else { l("Mostrar como lista", "Show as list") };
            if ui.button(label).clicked() {
                cx.actions.push(GridAction::ToggleList(gkey.clone()));
                ui.close();
            }
        });
    });
    if !expanded {
        ui.label(RichText::new(tr!("{} elementos", "{} elements", items.len())).color(c().muted).italics());
    } else if as_list {
        block(ui, &gkey, |ui| {
            // Lista: dos columnas (nombre y contenido); las filas que no se ven se saltan.
            let widths = vec![0.0, 0.0];
            let mut skipper = RowSkipper::new(cx.st, cx.layout_key, format!("{gkey}#lista"), widths);
            for (row, &it) in items.iter().enumerate() {
                if skipper.skip(ui, row, cx.pinned.contains(&it)) {
                    continue;
                }
                let top = ui.cursor().min.y;
                element_row(ui, cx, it, depth);
                skipper.measured(ui, row, top);
            }
        });
    } else {
        table(ui, cx, items, depth, &gkey);
    }
    ui.end_row();
}

/// Columnas de una tabla: atributos, texto e hijos de todas sus filas, en orden de aparición.
fn table_columns(doc: &Document, items: &[NodeId]) -> Vec<Col> {
    let mut cols: Vec<Col> = Vec::new();
    let mut child_cols: Vec<Col> = Vec::new();
    let mut seen: HashSet<Col> = HashSet::new();
    let mut text_col = false;
    for &it in items {
        for a in &doc.node(it).attributes {
            let c = Col::Attr(a.name.clone());
            if seen.insert(c.clone()) {
                cols.push(c);
            }
        }
        if doc.is_simple_element(it) {
            text_col = true;
        }
        for c in doc.element_children(it) {
            let col = Col::Child(doc.node(c).name.clone());
            if seen.insert(col.clone()) {
                child_cols.push(col);
            }
        }
    }
    if text_col {
        cols.push(Col::Text);
    }
    cols.extend(child_cols);
    cols
}

fn table(ui: &mut egui::Ui, cx: &mut Cx, items: &[NodeId], depth: usize, gkey: &str) {
    // Columnas: se calculan una vez por versión del documento (recorren todas las filas).
    let cached = cx.st.columns.borrow().get(gkey).filter(|(k, _)| *k == cx.layout_key).map(|(_, c)| c.clone());
    let cols = match cached {
        Some(c) => c,
        None => {
            let c = std::rc::Rc::new(table_columns(cx.doc, items));
            cx.st.columns.borrow_mut().insert(gkey.to_string(), (cx.layout_key, c.clone()));
            c
        }
    };
    let cols: Vec<Col> = cols.as_ref().clone();

    egui::Frame::new()
        .stroke(Stroke::new(1.0, c().grid_border))
        .fill(block_fill())
        .inner_margin(egui::Margin::same(2))
        .corner_radius(2)
        .show(ui, |ui| {
            // Las filas alternas tienen otro fondo: lo anidado pinta el suyo.
            let _on_rows = OnBlockBg::set(false);
            egui::Grid::new((gkey, "tabla"))
                .num_columns(cols.len() + 1)
                .striped(true)
                .spacing(egui::vec2(10.0, 3.0))
                .min_row_height(20.0)
                .show(ui, |ui| {
                    // Cabecera (de paso, mide la anchura de cada columna).
                    let mut widths = Vec::with_capacity(cols.len() + 1);
                    let x = ui.cursor().min.x;
                    ui.label("");
                    widths.push(ui.cursor().min.x - x - SPACING.x);
                    for col in &cols {
                        let text = match col {
                            Col::Attr(q) => RichText::new(format!("= {}", q.display())).color(c().syn_attr),
                            Col::Text => RichText::new("Abc").color(c().syn_text),
                            Col::Child(q) => RichText::new(format!("‹› {}", q.display())).color(c().syn_element),
                        };
                        let x = ui.cursor().min.x;
                        egui::Frame::new()
                            .fill(c().grid_table_header)
                            .inner_margin(egui::Margin::symmetric(4, 1))
                            .corner_radius(2)
                            .show(ui, |ui| ui.label(text.strong()));
                        widths.push(ui.cursor().min.x - x - SPACING.x);
                    }
                    ui.end_row();
                    let mut skipper = RowSkipper::new(cx.st, cx.layout_key, format!("{gkey}#tabla"), widths);
                    for (row, &it) in items.iter().enumerate().take(MAX_TABLE_ROWS) {
                        if skipper.skip(ui, row, cx.pinned.contains(&it)) {
                            continue;
                        }
                        let top = ui.cursor().min.y;
                        let fill = fill_for(cx, it, None);
                        let resp = egui::Frame::new()
                            .fill(if fill == Color32::TRANSPARENT { c().grid_table_header } else { fill })
                            .inner_margin(egui::Margin::symmetric(4, 1))
                            .corner_radius(2)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new((row + 1).to_string()).color(c().muted).monospace())
                                        .sense(Sense::click())
                                        .selectable(false),
                                )
                            })
                            .inner;
                        if resp.clicked() {
                            cx.actions.push(GridAction::Select(it, None));
                        }
                        resp.context_menu(|ui| element_menu(ui, cx, it));
                        for col in &cols {
                            table_cell(ui, cx, it, col, depth);
                        }
                        ui.end_row();
                        skipper.measured(ui, row, top);
                    }
                    if items.len() > MAX_TABLE_ROWS {
                        ui.label("");
                        ui.label(
                            RichText::new(tr!("… y {} filas más", "… and {} more rows", items.len() - MAX_TABLE_ROWS))
                                .color(c().muted)
                                .italics(),
                        );
                        ui.end_row();
                    }
                });
        });
}

fn table_cell(ui: &mut egui::Ui, cx: &mut Cx, it: NodeId, col: &Col, depth: usize) {
    let doc = cx.doc;
    let key = cx.keys[it].clone();
    match col {
        Col::Attr(q) => match doc.node(it).attributes.iter().position(|a| a.name == *q) {
            Some(i) => {
                let v = doc.node(it).attributes[i].value.clone();
                value_cell(ui, cx, format!("{key}/@{}", q.display()), EditTarget::AttrValue(it, i), &v, it, Some(i));
            }
            None => {
                ui.label("");
            }
        },
        Col::Text => {
            if doc.is_simple_element(it) {
                let v = doc.simple_text(it);
                value_cell(ui, cx, format!("{key}#texto"), EditTarget::ElementText(it), &v, it, None);
            } else {
                ui.label("");
            }
        }
        Col::Child(q) => {
            let cs: Vec<NodeId> = doc.element_children(it).filter(|&c| doc.node(c).name == *q).collect();
            match cs.len() {
                0 => {
                    ui.label("");
                }
                1 if doc.is_simple_element(cs[0]) && doc.node(cs[0]).attributes.is_empty() => {
                    let hijo = cs[0];
                    let v = doc.simple_text(hijo);
                    let ck = cx.keys[hijo].clone();
                    value_cell(ui, cx, format!("{ck}#texto"), EditTarget::ElementText(hijo), &v, hijo, None);
                }
                1 => {
                    let hijo = cs[0];
                    let ck = cx.keys[hijo].clone();
                    let expanded = cx.st.is_expanded(&ck, depth + 1);
                    if expanded {
                        top(ui, |ui| {
                            if toggle(ui, true).clicked() {
                                cx.actions.push(GridAction::Toggle(ck.clone(), depth + 1));
                            }
                            block(ui, &ck, |ui| content_rows(ui, cx, hijo, depth + 1));
                        });
                    } else {
                        top(ui, |ui| {
                            if toggle(ui, false).clicked() {
                                cx.actions.push(GridAction::Toggle(ck.clone(), depth + 1));
                            }
                            ui.label(RichText::new(summary(doc, hijo)).color(c().muted).italics());
                        });
                    }
                }
                _ => {
                    block(ui, (&key, q.display()), |ui| group_row(ui, cx, &cs, depth + 1));
                }
            }
        }
    }
}
