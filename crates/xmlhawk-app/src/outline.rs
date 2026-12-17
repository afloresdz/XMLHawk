//! Panel de estructura: árbol de elementos del documento.

use xmlhawk_core::i18n::l;
use xmlhawk_core::tr;
use crate::tab::DocTab;
use crate::theme::*;
use eframe::egui::{self, collapsing_header::CollapsingState, RichText};
use xmlhawk_core::doc::{Document, NodeId};

const MAX_CHILDREN: usize = 2000;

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

/// Dibuja el árbol. Devuelve el elemento pulsado.
pub fn show(ui: &mut egui::Ui, tab: &DocTab, reveal: bool) -> Option<NodeId> {
    let Some(doc) = tab.doc.as_ref() else {
        ui.label(RichText::new(l("Sin estructura: el documento no está bien formado.", "No outline: the document is not well-formed.")).color(c().muted));
        return None;
    };
    let root = doc.root_element()?;
    let mut clicked = None;
    // Al cambiar la selección desde otra vista, abrir sus antepasados.
    if reveal {
        if let Some(sel) = tab.selected {
            let mut cur = doc.node(sel).parent;
            while let Some(p) = cur {
                if doc.node(p).is_element() {
                    let id = ui.make_persistent_id(("estructura", tab.id, &tab.keys[p]));
                    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, false);
                    state.set_open(true);
                    state.store(ui.ctx());
                }
                cur = doc.node(p).parent;
            }
        }
    }
    egui::ScrollArea::both().id_salt(("estructura", tab.id)).auto_shrink([false, false]).show(ui, |ui| {
        node(ui, tab, doc, root, 0, reveal, &mut clicked);
    });
    clicked
}

fn node(ui: &mut egui::Ui, tab: &DocTab, doc: &Document, id: NodeId, depth: usize, reveal: bool, clicked: &mut Option<NodeId>) {
    let n = doc.node(id);
    let selected = tab.selected == Some(id);
    let invalid = tab.validation.as_ref().is_some_and(|v| v.issues.iter().any(|i| i.node == id));
    let mut label = RichText::new(n.name.display()).color(if invalid { c().error } else { c().syn_element });
    if selected {
        label = label.strong();
    }
    let draw_label = |ui: &mut egui::Ui, clicked: &mut Option<NodeId>| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let resp = ui.selectable_label(selected, label.clone());
        if let Some(h) = hint(doc, id) {
            ui.label(RichText::new(h).small().color(c().muted));
        }
        if resp.clicked() {
            *clicked = Some(id);
        }
        if selected && reveal {
            resp.scroll_to_me(Some(egui::Align::Center));
        }
    };
    let kids: Vec<NodeId> = doc.element_children(id).collect();
    if kids.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent);
            draw_label(ui, clicked);
        });
        return;
    }
    let state_id = ui.make_persistent_id(("estructura", tab.id, &tab.keys[id]));
    CollapsingState::load_with_default_open(ui.ctx(), state_id, depth < 2)
        .show_header(ui, |ui| draw_label(ui, clicked))
        .body(|ui| {
            for &k in kids.iter().take(MAX_CHILDREN) {
                node(ui, tab, doc, k, depth + 1, reveal, clicked);
            }
            if kids.len() > MAX_CHILDREN {
                ui.label(RichText::new(tr!("… y {} más", "… and {} more", kids.len() - MAX_CHILDREN)).color(c().muted));
            }
        });
}
