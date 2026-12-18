//! Panel de estructura: árbol de elementos del documento.
//!
//! El árbol se aplana en una lista de líneas (solo las de los nodos abiertos)
//! que se recalcula al cambiar el documento o al abrir y cerrar nodos; cada
//! fotograma se dibujan solo las líneas que caben en pantalla. Así un documento
//! con miles de elementos cuesta lo mismo que uno pequeño.

use xmlhawk_core::i18n::l;
use crate::tab::DocTab;
use crate::theme::*;
use eframe::egui::{self, RichText, Sense};
use std::collections::HashSet;
use xmlhawk_core::doc::{Document, NodeId};

/// Profundidad hasta la que los nodos empiezan abiertos.
const OPEN_DEPTH: usize = 2;
/// Límite de líneas (para documentos enormes totalmente desplegados).
const MAX_LINES: usize = 500_000;

/// Estado del árbol de una pestaña.
#[derive(Default)]
pub struct State {
    /// Nodos cuyo estado difiere del de por defecto (abiertos si están por
    /// debajo de [`OPEN_DEPTH`], cerrados si no), por su clave estable.
    toggled: HashSet<String>,
    /// Líneas visibles y con qué versión del documento y del estado se calcularon.
    lines: Vec<Line>,
    built_for: Option<(u64, u64)>,
    /// Cambia cada vez que se abre o se cierra un nodo.
    generation: u64,
}

#[derive(Clone, Copy)]
struct Line {
    id: NodeId,
    depth: usize,
    /// Tiene hijos y, entonces, si está abierto.
    expandable: bool,
    open: bool,
}

impl State {
    fn is_open(&self, key: &str, depth: usize) -> bool {
        (depth < OPEN_DEPTH) != self.toggled.contains(key)
    }

    fn set_open(&mut self, key: &str, depth: usize, open: bool) {
        if self.is_open(key, depth) != open {
            if !self.toggled.remove(key) {
                self.toggled.insert(key.to_string());
            }
            self.generation += 1;
        }
    }

    fn build(&mut self, doc: &Document, keys: &[String], version: u64) {
        if self.built_for == Some((version, self.generation)) {
            return;
        }
        self.lines.clear();
        let Some(root) = doc.root_element() else { return };
        // Recorrido en profundidad sin recursión (documentos muy anidados).
        let mut stack = vec![(root, 0usize)];
        while let Some((id, depth)) = stack.pop() {
            if self.lines.len() >= MAX_LINES {
                break;
            }
            let expandable = doc.element_children(id).next().is_some();
            let open = expandable && self.is_open(&keys[id], depth);
            self.lines.push(Line { id, depth, expandable, open });
            if open {
                let kids: Vec<NodeId> = doc.element_children(id).collect();
                stack.extend(kids.into_iter().rev().map(|k| (k, depth + 1)));
            }
        }
        self.built_for = Some((version, self.generation));
    }
}

/// Pista corta para reconocer un elemento: id, nombre o su texto.
fn hint(doc: &Document, id: NodeId) -> Option<String> {
    let n = doc.node(id);
    for key in ["id", "name", "nombre", "codigo", "code", "key", "isbn"] {
        if let Some(a) = n.attributes.iter().find(|a| a.name.local == key) {
            return Some(format!("{}={}", a.name.local, short(&a.value)));
        }
    }
    if doc.is_simple_element(id) {
        let t = doc.simple_text(id);
        let t = t.trim();
        if !t.is_empty() {
            return Some(short(t));
        }
    }
    None
}

fn short(s: &str) -> String {
    let first = s.lines().next().unwrap_or("");
    let mut out: String = first.chars().take(28).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

/// Triángulo de abrir/cerrar.
fn toggle(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(14.0, 16.0), Sense::click());
    let ctr = rect.center();
    let color = if resp.hovered() { c().accent } else { c().muted };
    let pts = if open {
        vec![ctr + egui::vec2(-4.0, -2.0), ctr + egui::vec2(4.0, -2.0), ctr + egui::vec2(0.0, 3.0)]
    } else {
        vec![ctr + egui::vec2(-2.0, -4.0), ctr + egui::vec2(3.0, 0.0), ctr + egui::vec2(-2.0, 4.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, color, egui::Stroke::NONE));
    resp
}

/// Dibuja el árbol. Devuelve el elemento pulsado.
pub fn show(ui: &mut egui::Ui, tab: &mut DocTab, reveal: bool) -> Option<NodeId> {
    let Some(doc) = tab.doc.as_ref() else {
        ui.label(RichText::new(l("Sin estructura: el documento no está bien formado.", "No outline: the document is not well-formed.")).color(c().muted));
        return None;
    };
    let state = &mut tab.outline;
    let mut clicked = None;
    // Al cambiar la selección desde otra vista, abrir sus antepasados.
    if reveal {
        if let Some(sel) = tab.selected {
            let mut cur = doc.node(sel).parent;
            let mut chain = Vec::new();
            while let Some(p) = cur {
                if doc.node(p).is_element() {
                    chain.push(p);
                }
                cur = doc.node(p).parent;
            }
            // `chain` va del padre a la raíz: su profundidad es la distancia a la raíz.
            let n = chain.len();
            for (i, &p) in chain.iter().enumerate() {
                state.set_open(&tab.keys[p], n - 1 - i, true);
            }
        }
    }
    state.build(doc, &tab.keys, tab.version);
    let invalid: HashSet<NodeId> = tab.validation.as_ref().map(|v| v.issues.iter().map(|i| i.node).collect()).unwrap_or_default();
    let row_h = ui.spacing().interact_size.y;
    let indent = ui.spacing().indent;
    let mut scroll = egui::ScrollArea::both().id_salt(("estructura", tab.id)).auto_shrink([false, false]);
    if reveal {
        if let Some(i) = tab.selected.and_then(|s| state.lines.iter().position(|l| l.id == s)) {
            // Centrar la línea seleccionada.
            let step = row_h + ui.spacing().item_spacing.y;
            let offset = (i as f32 * step - ui.available_height() / 2.0).max(0.0);
            scroll = scroll.vertical_scroll_offset(offset);
        }
    }
    let mut toggles: Vec<(NodeId, usize, bool)> = Vec::new();
    scroll.show_rows(ui, row_h, state.lines.len(), |ui, range| {
        for line in &state.lines[range] {
            let id = line.id;
            let n = doc.node(id);
            let selected = tab.selected == Some(id);
            ui.horizontal(|ui| {
                ui.set_height(row_h);
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(line.depth as f32 * indent);
                if line.expandable {
                    if toggle(ui, line.open).clicked() {
                        toggles.push((id, line.depth, !line.open));
                    }
                } else {
                    ui.add_space(14.0);
                }
                let mut label = RichText::new(n.name.display()).color(if invalid.contains(&id) { c().error } else { c().syn_element });
                if selected {
                    label = label.strong();
                }
                let resp = ui.selectable_label(selected, label);
                if let Some(h) = hint(doc, id) {
                    ui.label(RichText::new(h).small().color(c().muted));
                }
                if resp.clicked() {
                    clicked = Some(id);
                }
                if resp.double_clicked() && line.expandable {
                    toggles.push((id, line.depth, !line.open));
                }
            });
        }
    });
    for (id, depth, open) in toggles {
        state.set_open(&tab.keys[id], depth, open);
    }
    clicked
}
