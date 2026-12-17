//! Vista de esquema: componentes globales y diagrama del modelo de contenido.
//!
//! Notación del diagrama:
//! - Caja continua: elemento obligatorio. Caja discontinua: opcional (minOccurs=0).
//! - Caja con sombra apilada: se puede repetir (maxOccurs>1), con el rango debajo.
//! - Símbolos pequeños: secuencia (puntos en línea), elección (bifurcación), todos.
//! - El círculo a la derecha de una caja expande o contrae su contenido.

use xmlhawk_core::i18n::l;
use xmlhawk_core::tr;
use crate::tab::{Component, DocTab, SchemaState};
use crate::theme::{with_icon, *};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Galley, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use xmlhawk_core::doc::NodeId;
use xmlhawk_core::xsd::{CompositorKind, DKind, DNode, Schema, SimpleType, SimpleVariety, Use};
use std::sync::Arc;

const BOX_H: f32 = 26.0;
const PAD_X: f32 = 10.0;
const EXP_R: f32 = 6.0;
const H_GAP: f32 = 40.0;
const V_GAP: f32 = 12.0;

/// Muestra un componente global en el diagrama.
pub fn show_component(st: &mut SchemaState, c: Component, i: usize) {
    st.showing = Some((c, i));
    st.selected = Some(Vec::new());
    st.root = match c {
        Component::Element => st.schema.diagram_for_element(i),
        Component::ComplexType => st.schema.diagram_for_complex_type(i),
        Component::Group => st.schema.diagram_for_group(i),
        Component::SimpleType | Component::AttributeGroup => None,
    };
}

/// Copia el estado expandido de un diagrama anterior (tras volver a analizar).
pub fn restore_expansion(schema: &Schema, old: &DNode, new: &mut DNode) {
    if old.expanded && !matches!(new.kind, DKind::Compositor { .. }) {
        schema.expand(new);
    } else if !old.expanded {
        new.expanded = false;
    }
    if let (Some(oc), Some(nc)) = (&old.children, new.children.as_mut()) {
        for (o, n) in oc.iter().zip(nc.iter_mut()) {
            restore_expansion(schema, o, n);
        }
    }
}

fn node_at_mut<'a>(root: &'a mut DNode, path: &[usize]) -> Option<&'a mut DNode> {
    let mut cur = root;
    for &i in path {
        cur = cur.children.as_mut()?.get_mut(i)?;
    }
    Some(cur)
}

pub fn node_at<'a>(root: &'a DNode, path: &[usize]) -> Option<&'a DNode> {
    let mut cur = root;
    for &i in path {
        cur = cur.children.as_ref()?.get(i)?;
    }
    Some(cur)
}

fn expand_all(schema: &Schema, node: &mut DNode, depth: usize) {
    if depth == 0 || node.recursive {
        return;
    }
    if !matches!(node.kind, DKind::Compositor { .. }) {
        schema.expand(node);
    }
    node.expanded = true;
    if let Some(cs) = node.children.as_mut() {
        for c in cs {
            expand_all(schema, c, depth - 1);
        }
    }
}

enum Act {
    Show(Component, usize),
    Toggle(Vec<usize>),
    Select(Vec<usize>),
    ExpandAll(Vec<usize>),
    Jump(NodeId),
}

/// Dibuja la vista. Devuelve un nodo del texto al que saltar, si se pidió.
pub fn show(ui: &mut egui::Ui, tab: &mut DocTab) -> Option<NodeId> {
    let tab_id = tab.id;
    let Some(st) = tab.schema.as_mut() else {
        ui.label(l("Este documento no es un esquema XSD.", "This document is not an XSD schema."));
        return None;
    };
    let mut acts: Vec<Act> = Vec::new();

    egui::Panel::left(("componentes", tab_id))
        .resizable(true)
        .default_size(230.0)
        .min_size(160.0)
        .show(ui, |ui| {
            components_list(ui, st, &mut acts);
        });

    egui::CentralPanel::default().show(ui, |ui| {
        toolbar(ui, st, &mut acts);
        ui.separator();
        match st.showing {
            Some((Component::SimpleType, i)) => {
                if let Some(t) = st.schema.simple_types.get(i) {
                    egui::ScrollArea::vertical().show(ui, |ui| simple_type_card(ui, t, &mut acts));
                }
            }
            Some((Component::AttributeGroup, i)) => {
                if let Some(g) = st.schema.attribute_groups.get(i).cloned() {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.heading(tr!("Grupo de atributos «{}»", "Attribute group “{}”", g.name));
                        if let Some(d) = &g.doc {
                            ui.label(RichText::new(d).italics().color(c().muted));
                        }
                        let ct = xmlhawk_core::xsd::ComplexType { attributes: g.attributes.clone(), ..Default::default() };
                        attributes_table(ui, &st.schema.effective_attributes(&ct, 0));
                        if ui.link(l("Ir a la definición", "Go to definition")).clicked() {
                            acts.push(Act::Jump(g.node));
                        }
                    });
                }
            }
            _ => canvas(ui, st, tab_id, &mut acts),
        }
    });

    let mut jump = None;
    for a in acts {
        match a {
            Act::Show(c, i) => show_component(st, c, i),
            Act::Select(p) => st.selected = Some(p),
            Act::Toggle(p) => {
                let schema = &st.schema;
                if let Some(n) = st.root.as_mut().and_then(|r| node_at_mut(r, &p)) {
                    if n.expanded {
                        n.expanded = false;
                    } else if matches!(n.kind, DKind::Compositor { .. }) {
                        n.expanded = true;
                    } else {
                        schema.expand(n);
                    }
                }
                st.selected = Some(p);
            }
            Act::ExpandAll(p) => {
                let schema = &st.schema;
                if let Some(n) = st.root.as_mut().and_then(|r| node_at_mut(r, &p)) {
                    expand_all(schema, n, 8);
                }
            }
            Act::Jump(n) => jump = Some(n),
        }
    }
    jump
}

fn components_list(ui: &mut egui::Ui, st: &SchemaState, acts: &mut Vec<Act>) {
    ui.add_space(4.0);
    ui.label(RichText::new(l("Componentes globales", "Global components")).strong());
    if let Some(ns) = &st.schema.target_ns {
        ui.label(RichText::new(tr!("Espacio de nombres: {ns}", "Namespace: {ns}")).small().color(c().muted));
    }
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let s = &st.schema;
        let mut section = |ui: &mut egui::Ui, title: &str, comp: Component, names: Vec<String>, color: Color32, sym: &str| {
            if names.is_empty() {
                return;
            }
            egui::CollapsingHeader::new(RichText::new(format!("{title} ({})", names.len())).strong())
                .id_salt(title)
                .default_open(true)
                .show(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        let selected = st.showing == Some((comp, i));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(RichText::new(sym).monospace().size(11.0).color(color));
                            if ui.selectable_label(selected, name.as_str()).clicked() {
                                acts.push(Act::Show(comp, i));
                            }
                        });
                    }
                });
        };
        section(ui, l("Elementos", "Elements"), Component::Element, s.elements.iter().map(|e| e.name.clone()).collect(), c().syn_element, "‹›");
        section(
            ui,
            l("Tipos complejos", "Complex types"),
            Component::ComplexType,
            s.complex_types.iter().map(|t| t.name.clone().unwrap_or_default()).collect(),
            c().dia_type_stroke,
            "CT",
        );
        section(
            ui,
            l("Tipos simples", "Simple types"),
            Component::SimpleType,
            s.simple_types.iter().map(|t| t.name.clone().unwrap_or_default()).collect(),
            c().syn_value,
            "ST",
        );
        section(ui, l("Grupos", "Groups"), Component::Group, s.groups.iter().map(|g| g.name.clone()).collect(), c().dia_compositor_stroke, "G");
        section(
            ui,
            l("Grupos de atributos", "Attribute groups"),
            Component::AttributeGroup,
            s.attribute_groups.iter().map(|g| g.name.clone()).collect(),
            c().syn_attr,
            "=",
        );
        if !s.includes.is_empty() {
            ui.separator();
            ui.label(RichText::new(l("Esquemas incluidos o importados:", "Included or imported schemas:")).small().color(c().muted));
            for i in &s.includes {
                let kind = match i.kind {
                    xmlhawk_core::xsd::IncludeKind::Import => l("importa", "imports"),
                    _ => l("incluye", "includes"),
                };
                let what = i.location.clone().or_else(|| i.namespace.clone()).unwrap_or_default();
                ui.label(RichText::new(format!("• {kind} {what}")).small().color(c().muted));
            }
            ui.label(
                RichText::new(l("(se usan al validar con F8; todavía no se dibujan en el diagrama)", "(used when validating with F8; not drawn in the diagram yet)")).small().italics().color(c().muted),
            );
        }
    });
}

fn toolbar(ui: &mut egui::Ui, st: &mut SchemaState, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        let title = match st.showing {
            Some((Component::Element, i)) => st.schema.elements.get(i).map(|e| tr!("Elemento «{}»", "Element “{}”", e.name)),
            Some((Component::ComplexType, i)) => st
                .schema
                .complex_types
                .get(i)
                .map(|t| tr!("Tipo complejo «{}»", "Complex type “{}”", t.name.clone().unwrap_or_default())),
            Some((Component::Group, i)) => st.schema.groups.get(i).map(|g| tr!("Grupo «{}»", "Group “{}”", g.name)),
            Some((Component::SimpleType, i)) => st
                .schema
                .simple_types
                .get(i)
                .map(|t| tr!("Tipo simple «{}»", "Simple type “{}”", t.name.clone().unwrap_or_default())),
            Some((Component::AttributeGroup, i)) => {
                st.schema.attribute_groups.get(i).map(|g| tr!("Grupo de atributos «{}»", "Attribute group “{}”", g.name))
            }
            None => None,
        };
        ui.label(RichText::new(title.unwrap_or_else(|| l("Elige un componente", "Choose a component").into())).strong().size(15.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(crate::theme::primary_button(with_icon(icon::FILE_CODE, l("Generar XML de ejemplo", "Generate sample XML"))))
                .on_hover_text(l("Crear un documento XML de ejemplo válido según este esquema", "Create a sample XML document that is valid for this schema"))
                .clicked()
            {
                st.generate_requested = true;
            }
        });
    });
    // Segunda fila: opciones de la vista y zoom.
    ui.horizontal(|ui| {
        if st.root.is_some() && ui.button(l("Expandir todo", "Expand all")).clicked() {
            acts.push(Act::ExpandAll(Vec::new()));
        }
        ui.checkbox(&mut st.show_types, l("Tipos", "Types"));
        ui.checkbox(&mut st.show_docs, l("Documentación", "Documentation"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(icon::ZOOM_IN).on_hover_text(l("Acercar (Ctrl + rueda)", "Zoom in (Ctrl + wheel)")).clicked() {
                st.zoom = (st.zoom * 1.15).min(3.0);
            }
            if ui.button(format!("{:.0} %", st.zoom * 100.0)).on_hover_text(l("Tamaño real", "Actual size")).clicked() {
                st.zoom = 1.0;
            }
            if ui.button(icon::ZOOM_OUT).on_hover_text(l("Alejar (Ctrl + rueda)", "Zoom out (Ctrl + wheel)")).clicked() {
                st.zoom = (st.zoom / 1.15).max(0.3);
            }
        });
    });
}

fn facet_label(name: &str) -> &str {
    match name {
        "length" => l("longitud", "length"),
        "minLength" => l("longitud mínima", "minimum length"),
        "maxLength" => l("longitud máxima", "maximum length"),
        "pattern" => l("patrón", "pattern"),
        "minInclusive" => l("mínimo (incluido)", "minimum (inclusive)"),
        "maxInclusive" => l("máximo (incluido)", "maximum (inclusive)"),
        "minExclusive" => l("mínimo (excluido)", "minimum (exclusive)"),
        "maxExclusive" => l("máximo (excluido)", "maximum (exclusive)"),
        "totalDigits" => l("dígitos totales", "total digits"),
        "fractionDigits" => l("dígitos decimales", "fraction digits"),
        "whiteSpace" => l("espacios en blanco", "white space"),
        other => other,
    }
}

pub fn simple_type_details(ui: &mut egui::Ui, t: &SimpleType) {
    let variety = match t.variety {
        SimpleVariety::Restriction => l("restricción de", "restriction of"),
        SimpleVariety::List => l("lista de", "list of"),
        SimpleVariety::Union => l("unión de", "union of"),
    };
    let bases: Vec<String> = t.base.iter().map(|b| b.display.clone()).collect();
    ui.label(format!("{} {}", variety, bases.join(", ")));
    if !t.facets.is_empty() {
        egui::Grid::new(("facetas", t.node)).striped(true).show(ui, |ui| {
            for (f, v) in &t.facets {
                ui.label(RichText::new(facet_label(f)).color(c().muted));
                ui.label(RichText::new(v).monospace());
                ui.end_row();
            }
        });
    }
    if !t.enumeration.is_empty() {
        ui.label(RichText::new(l("Valores permitidos:", "Allowed values:")).color(c().muted));
        for v in &t.enumeration {
            ui.label(RichText::new(format!("• {v}")).monospace());
        }
    }
}

fn simple_type_card(ui: &mut egui::Ui, t: &SimpleType, acts: &mut Vec<Act>) {
    ui.add_space(6.0);
    if let Some(d) = &t.doc {
        ui.label(RichText::new(d).italics().color(c().muted));
        ui.add_space(4.0);
    }
    simple_type_details(ui, t);
    ui.add_space(6.0);
    if ui.link(l("Ir a la definición", "Go to definition")).clicked() {
        acts.push(Act::Jump(t.node));
    }
}

pub fn attributes_table(ui: &mut egui::Ui, attrs: &[xmlhawk_core::xsd::AttributeDecl]) {
    if attrs.is_empty() {
        return;
    }
    egui::Grid::new(ui.next_auto_id()).striped(true).num_columns(3).show(ui, |ui| {
        ui.label(RichText::new(l("Atributo", "Attribute")).strong());
        ui.label(RichText::new(l("Tipo", "Type")).strong());
        ui.label(RichText::new(l("Uso", "Use")).strong());
        ui.end_row();
        for a in attrs {
            ui.label(RichText::new(&a.name).color(c().syn_attr));
            ui.label(a.type_ref.as_ref().map(|t| t.display.clone()).unwrap_or_else(|| "—".into()));
            let uso = match a.use_ {
                Use::Required => l("obligatorio", "required"),
                Use::Optional => l("opcional", "optional"),
                Use::Prohibited => l("prohibido", "prohibited"),
            };
            let mut s = uso.to_string();
            if let Some(d) = &a.default {
                s.push_str(&tr!(", por defecto «{d}»", ", default “{d}”"));
            }
            if let Some(f) = &a.fixed {
                s.push_str(&tr!(", fijo «{f}»", ", fixed “{f}”"));
            }
            ui.label(s);
            ui.end_row();
        }
    });
}

// ---------------------------------------------------------------------------
// Maquetación y dibujo del diagrama

struct Lay {
    block: Vec2,
    box_rel: Rect,
    subtree: Vec2,
    children: Vec<Lay>,
    children_h: f32,
    name: Arc<Galley>,
    info_left: Option<Arc<Galley>>,
    info_right: Option<Arc<Galley>>,
    doc: Option<Arc<Galley>>,
    attrs: Vec<(Arc<Galley>, Arc<Galley>, bool)>,
    attrs_rect_rel: Option<Rect>,
    has_children: bool,
}

struct Painter<'a> {
    ui: &'a egui::Ui,
    schema: &'a Schema,
    z: f32,
    show_types: bool,
    show_docs: bool,
}

impl Painter<'_> {
    fn font(&self, size: f32) -> FontId {
        prop(size * self.z)
    }

    fn text(&self, s: &str, size: f32, color: Color32) -> Arc<Galley> {
        self.ui.painter().layout_no_wrap(s.to_string(), self.font(size), color)
    }

    fn wrapped(&self, s: &str, size: f32, color: Color32, width: f32) -> Arc<Galley> {
        let mut job = egui::text::LayoutJob::simple(s.to_string(), self.font(size), color, width);
        job.wrap.max_rows = 3;
        job.wrap.break_anywhere = false;
        let fmt = egui::TextFormat { font_id: self.font(size), color, italics: true, ..Default::default() };
        job.sections[0].format = fmt;
        self.ui.painter().layout_job(job)
    }

    fn layout(&self, node: &DNode) -> Lay {
        let z = self.z;
        let has_children = self.schema.has_children(node);
        let occurs = node.occurs();
        let (name, box_w, box_h) = match &node.kind {
            DKind::Compositor { .. } => (self.text("", 12.0, c().muted), 46.0 * z, 22.0 * z),
            _ => {
                let label = match &node.kind {
                    DKind::GroupRef { reference, .. } => tr!("grupo {}", "group {}", reference.display),
                    DKind::Any { namespace, .. } => tr!("cualquiera ({namespace})", "any ({namespace})"),
                    _ => node.name(),
                };
                let strong = matches!(node.kind, DKind::Element { .. } | DKind::ComplexType { .. } | DKind::Group { .. });
                let color = if strong { c().dia_name } else { c().syn_text };
                let g = self.text(&label, 13.0, color);
                let extra = if has_children || node.recursive { EXP_R * 2.0 + 6.0 } else { 0.0 } * z;
                let w = (g.size().x + PAD_X * 2.0 * z + extra).max(64.0 * z);
                (g, w, BOX_H * z)
            }
        };
        let mut block = vec2(box_w, box_h);
        let box_rel = Rect::from_min_size(Pos2::ZERO, vec2(box_w, box_h));

        // Línea de información bajo la caja: tipo (izquierda) y apariciones (derecha).
        let type_label = match &node.kind {
            DKind::Element { decl } if self.show_types => self.schema.type_label(decl),
            DKind::ComplexType { ty } if self.show_types => ty.base.as_ref().map(|b| tr!("extiende {}", "extends {}", b.display)),
            _ => None,
        };
        let info_left = type_label.map(|t| self.text(&t, 11.0, c().muted));
        let info_right = (!occurs.is_default()).then(|| self.text(&occurs.label(), 11.0, c().syn_element));
        let info_h = info_left
            .as_ref()
            .map(|g| g.size().y)
            .into_iter()
            .chain(info_right.as_ref().map(|g| g.size().y))
            .fold(0.0, f32::max);
        if info_h > 0.0 {
            let w = info_left.as_ref().map(|g| g.size().x).unwrap_or(0.0)
                + info_right.as_ref().map(|g| g.size().x + 8.0 * z).unwrap_or(0.0);
            block.x = block.x.max(w);
            block.y += info_h + 2.0 * z;
        }
        let doc_text = match &node.kind {
            DKind::Element { decl } => self.schema.resolve_element(decl).doc.clone(),
            DKind::ComplexType { ty } => ty.doc.clone(),
            DKind::Group { group } => group.doc.clone(),
            _ => None,
        };
        let doc = doc_text
            .filter(|_| self.show_docs)
            .map(|d| self.wrapped(&d, 11.0, c().dia_doc, (block.x).max(200.0 * z)));
        if let Some(g) = &doc {
            block.x = block.x.max(g.size().x);
            block.y += g.size().y + 2.0 * z;
        }

        // Atributos (solo con la caja expandida).
        let mut attrs = Vec::new();
        let mut attrs_rect_rel = None;
        if node.expanded {
            let list = self.schema.attributes_of(node);
            if !list.is_empty() {
                let mut w: f32 = 0.0;
                let mut h = 16.0 * z;
                for a in &list {
                    let required = a.use_ == Use::Required;
                    let n = self.text(&a.name, 12.0, if required { c().syn_attr } else { c().dia_attr_optional });
                    let t = self.text(
                        &a.type_ref.as_ref().map(|t| t.display.clone()).unwrap_or_default(),
                        11.0,
                        c().muted,
                    );
                    w = w.max(n.size().x + t.size().x + 30.0 * z);
                    h += n.size().y.max(t.size().y) + 2.0 * z;
                    attrs.push((n, t, required));
                }
                let top = block.y + 4.0 * z;
                let r = Rect::from_min_size(pos2(0.0, top), vec2(w.max(110.0 * z), h + 4.0 * z));
                block.x = block.x.max(r.width());
                block.y = r.bottom();
                attrs_rect_rel = Some(r);
            }
        }

        let mut children = Vec::new();
        let mut children_h = 0.0;
        let mut children_w: f32 = 0.0;
        if node.expanded {
            if let Some(cs) = &node.children {
                for c in cs {
                    let l = self.layout(c);
                    children_h += l.subtree.y;
                    children_w = children_w.max(l.subtree.x);
                    children.push(l);
                }
                if !children.is_empty() {
                    children_h += V_GAP * z * (children.len() - 1) as f32;
                }
            }
        }
        let subtree = if children.is_empty() {
            block
        } else {
            vec2(block.x + H_GAP * z + children_w, block.y.max(children_h))
        };
        Lay {
            block,
            box_rel,
            subtree,
            children,
            children_h,
            name,
            info_left,
            info_right,
            doc,
            attrs,
            attrs_rect_rel,
            has_children,
        }
    }

    /// Dibuja un subárbol con la esquina superior izquierda en `origin`.
    /// Devuelve el rectángulo de la caja del nodo.
    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        ui: &egui::Ui,
        node: &DNode,
        lay: &Lay,
        origin: Pos2,
        path: &mut Vec<usize>,
        selected: Option<&Vec<usize>>,
        acts: &mut Vec<Act>,
    ) -> Rect {
        let z = self.z;
        let block_top = origin.y + (lay.subtree.y - lay.block.y) / 2.0;
        let block_min = pos2(origin.x, block_top);
        let box_rect = lay.box_rel.translate(block_min.to_vec2());
        let p = ui.painter().clone();
        let occurs = node.occurs();
        let is_selected = selected.is_some_and(|s| s == path);

        // Hijos primero (líneas por debajo de las cajas).
        if !lay.children.is_empty() {
            let cx0 = origin.x + lay.block.x + H_GAP * z;
            let mut y = origin.y + (lay.subtree.y - lay.children_h) / 2.0;
            let bus_x = origin.x + lay.block.x + H_GAP * z / 2.0;
            let start_x = box_rect.right() + if lay.has_children { EXP_R * 2.0 * z } else { 0.0 };
            let line = Stroke::new(1.2 * z.max(0.6), c().dia_line);
            let mut ys = vec![box_rect.center().y];
            if let Some(cs) = &node.children {
                for (i, (c, cl)) in cs.iter().zip(&lay.children).enumerate() {
                    path.push(i);
                    let r = self.paint(ui, c, cl, pos2(cx0, y), path, selected, acts);
                    path.pop();
                    p.line_segment([pos2(bus_x, r.center().y), pos2(r.left(), r.center().y)], line);
                    ys.push(r.center().y);
                    y += cl.subtree.y + V_GAP * z;
                }
            }
            let (ymin, ymax) = ys.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
            p.line_segment([pos2(start_x, box_rect.center().y), pos2(bus_x, box_rect.center().y)], line);
            p.line_segment([pos2(bus_x, ymin), pos2(bus_x, ymax)], line);
        }

        // Caja del nodo
        let (fill, stroke_color) = match &node.kind {
            DKind::Element { .. } => (c().dia_element_fill, c().dia_element_stroke),
            DKind::ComplexType { .. } | DKind::Group { .. } | DKind::GroupRef { .. } => (c().dia_type_fill, c().dia_type_stroke),
            DKind::Compositor { .. } => (c().dia_compositor_fill, c().dia_compositor_stroke),
            DKind::Any { .. } => (c().dia_canvas, c().dia_compositor_stroke),
        };
        let stroke = Stroke::new(if is_selected { 2.4 } else { 1.2 } * z.max(0.6), if is_selected { c().dia_selected } else { stroke_color });
        let radius = if matches!(node.kind, DKind::Compositor { .. }) { 11.0 * z } else { 3.0 * z };
        if occurs.is_repeating() {
            let back = box_rect.translate(vec2(3.5 * z, 3.5 * z));
            p.rect_filled(back, radius, fill);
            p.rect_stroke(back, radius, Stroke::new(1.0 * z.max(0.6), stroke_color), egui::StrokeKind::Inside);
        }
        p.rect_filled(box_rect, radius, fill);
        if occurs.is_optional() || matches!(node.kind, DKind::Any { .. }) {
            let r = box_rect.shrink(0.5);
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            p.extend(egui::Shape::dashed_line(&pts, stroke, 4.0 * z, 3.0 * z));
        } else {
            p.rect_stroke(box_rect, radius, stroke, egui::StrokeKind::Inside);
        }

        match &node.kind {
            DKind::Compositor { kind, .. } => self.compositor_icon(&p, box_rect, *kind),
            _ => {
                p.galley(pos2(box_rect.left() + PAD_X * z, box_rect.center().y - lay.name.size().y / 2.0), lay.name.clone(), c().syn_text);
                if matches!(node.kind, DKind::ComplexType { .. } | DKind::Group { .. }) {
                    // Franja lateral para distinguir tipos y grupos.
                    p.rect_filled(
                        Rect::from_min_size(box_rect.min, vec2(4.0 * z, box_rect.height())),
                        egui::CornerRadius { nw: (3.0 * z) as u8, sw: (3.0 * z) as u8, ne: 0, se: 0 },
                        c().dia_type_stroke,
                    );
                }
            }
        }

        // Expandir / contraer
        if lay.has_children || node.recursive {
            let ctr = pos2(box_rect.right() - EXP_R * z - 4.0 * z, box_rect.center().y);
            let ctr = if matches!(node.kind, DKind::Compositor { .. }) { pos2(box_rect.right() + EXP_R * z, ctr.y) } else { ctr };
            let er = Rect::from_center_size(ctr, vec2(EXP_R * 2.0 * z, EXP_R * 2.0 * z));
            if node.recursive {
                p.text(ctr, egui::Align2::CENTER_CENTER, "↻", self.font(11.0), c().muted);
            } else {
                p.circle_filled(ctr, EXP_R * z, c().dia_canvas);
                p.circle_stroke(ctr, EXP_R * z, Stroke::new(1.0, stroke_color));
                p.line_segment([ctr - vec2(3.0 * z, 0.0), ctr + vec2(3.0 * z, 0.0)], Stroke::new(1.3, stroke_color));
                if !node.expanded {
                    p.line_segment([ctr - vec2(0.0, 3.0 * z), ctr + vec2(0.0, 3.0 * z)], Stroke::new(1.3, stroke_color));
                }
                let id = ui.scope_id().with(("exp", path.clone()));
                if ui.interact(er.expand(2.0), id, Sense::click()).on_hover_text(if node.expanded { l("Contraer", "Collapse") } else { l("Expandir", "Expand") }).clicked() {
                    acts.push(Act::Toggle(path.clone()));
                }
            }
        }

        // Información bajo la caja
        let mut y = box_rect.bottom() + 2.0 * z;
        if let Some(g) = &lay.info_left {
            p.galley(pos2(box_rect.left(), y), g.clone(), c().muted);
        }
        if let Some(g) = &lay.info_right {
            p.galley(pos2(box_rect.left() + lay.block.x.max(box_rect.width()) - g.size().x, y), g.clone(), c().syn_element);
        }
        let info_h = lay.info_left.iter().chain(lay.info_right.iter()).map(|g| g.size().y).fold(0.0, f32::max);
        if info_h > 0.0 {
            y += info_h + 2.0 * z;
        }
        if let Some(g) = &lay.doc {
            p.galley(pos2(box_rect.left(), y), g.clone(), c().muted);
        }
        if let Some(r) = lay.attrs_rect_rel {
            let r = r.translate(block_min.to_vec2());
            p.rect_filled(r, 3.0 * z, c().dia_attr_fill);
            p.rect_stroke(r, 3.0 * z, Stroke::new(1.0, c().dia_attr_stroke), egui::StrokeKind::Inside);
            p.text(pos2(r.left() + 6.0 * z, r.top() + 2.0 * z), egui::Align2::LEFT_TOP, l("atributos", "attributes"), self.font(10.0), c().dia_attr_stroke);
            let mut ay = r.top() + 16.0 * z;
            for (n, t, required) in &lay.attrs {
                let mark = if *required { "=" } else { "?" };
                p.text(pos2(r.left() + 6.0 * z, ay), egui::Align2::LEFT_TOP, mark, self.font(11.0), c().dia_attr_stroke);
                p.galley(pos2(r.left() + 18.0 * z, ay), n.clone(), c().syn_attr);
                p.galley(pos2(r.right() - t.size().x - 6.0 * z, ay), t.clone(), c().muted);
                ay += n.size().y.max(t.size().y) + 2.0 * z;
            }
        }

        // Interacción con la caja
        let id = ui.scope_id().with(("caja", path.clone()));
        let resp = ui.interact(box_rect, id, Sense::click());
        if resp.clicked() {
            acts.push(Act::Select(path.clone()));
        }
        if resp.double_clicked() && lay.has_children {
            acts.push(Act::Toggle(path.clone()));
        }
        let source = match &node.kind {
            DKind::Element { decl } => Some(self.schema.resolve_element(decl).node),
            DKind::ComplexType { ty } => Some(ty.node),
            DKind::Group { group } => Some(group.node),
            DKind::GroupRef { reference, .. } => self.schema.find_group(&reference.local).map(|g| g.node),
            _ => None,
        };
        let type_target = match &node.kind {
            DKind::Element { decl } => self
                .schema
                .resolve_element(decl)
                .type_ref
                .as_ref()
                .filter(|r| !r.builtin)
                .and_then(|r| {
                    self.schema
                        .complex_types
                        .iter()
                        .position(|t| t.name.as_deref() == Some(&r.local))
                        .map(|i| (Component::ComplexType, i))
                        .or_else(|| {
                            self.schema
                                .simple_types
                                .iter()
                                .position(|t| t.name.as_deref() == Some(&r.local))
                                .map(|i| (Component::SimpleType, i))
                        })
                }),
            _ => None,
        };
        let hover = node.name();
        let resp = resp.on_hover_text(hover);
        resp.context_menu(|ui| {
            if let Some(n) = source {
                if ui.button(l("Ir a la definición en el texto", "Go to definition in the text")).clicked() {
                    acts.push(Act::Jump(n));
                    ui.close();
                }
            }
            if let Some((c, i)) = type_target {
                if ui.button(l("Abrir el diagrama del tipo", "Open the type's diagram")).clicked() {
                    acts.push(Act::Show(c, i));
                    ui.close();
                }
            }
            if lay.has_children && ui.button(l("Expandir todo desde aquí", "Expand all from here")).clicked() {
                acts.push(Act::ExpandAll(path.clone()));
                ui.close();
            }
        });
        box_rect
    }

    fn compositor_icon(&self, p: &egui::Painter, r: Rect, kind: CompositorKind) {
        let z = self.z;
        let ctr = r.center();
        let s = Stroke::new(1.4 * z.max(0.6), c().dia_compositor_stroke);
        match kind {
            CompositorKind::Sequence => {
                p.line_segment([ctr - vec2(14.0 * z, 0.0), ctr + vec2(14.0 * z, 0.0)], s);
                for dx in [-8.0, 0.0, 8.0] {
                    p.rect_filled(Rect::from_center_size(ctr + vec2(dx * z, 0.0), vec2(4.0 * z, 4.0 * z)), 0.0, c().dia_compositor_stroke);
                }
            }
            CompositorKind::Choice => {
                let a = ctr - vec2(14.0 * z, 0.0);
                let m = ctr - vec2(3.0 * z, 0.0);
                p.line_segment([a, m], s);
                p.line_segment([m, ctr + vec2(7.0 * z, -6.0 * z)], s);
                for dy in [-6.0, 0.0, 6.0] {
                    p.circle_filled(ctr + vec2(11.0 * z, dy * z), 1.8 * z, c().dia_compositor_stroke);
                }
            }
            CompositorKind::All => {
                for dy in [-5.0, 0.0, 5.0] {
                    p.line_segment([ctr + vec2(-8.0 * z, dy * z), ctr + vec2(10.0 * z, dy * z)], s);
                    p.circle_filled(ctr + vec2(-12.0 * z, dy * z), 1.8 * z, c().dia_compositor_stroke);
                }
            }
        }
    }
}

fn canvas(ui: &mut egui::Ui, st: &mut SchemaState, tab_id: u64, acts: &mut Vec<Act>) {
    let Some(root) = st.root.as_ref() else {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| ui.label(RichText::new(l("Elige un elemento, tipo o grupo a la izquierda.", "Choose an element, type or group on the left.")).color(c().muted)));
        return;
    };
    // Zoom con Ctrl + rueda sobre el lienzo.
    let hovered = ui.rect_contains_pointer(ui.max_rect());
    if hovered {
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 {
            st.zoom = (st.zoom * zoom).clamp(0.3, 3.0);
        }
    }
    let painter = Painter { ui, schema: &st.schema, z: st.zoom, show_types: st.show_types, show_docs: st.show_docs };
    let lay = painter.layout(root);
    let margin = 24.0;
    egui::ScrollArea::both()
        .id_salt(("lienzo", tab_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let size = lay.subtree + vec2(margin * 2.0, margin * 2.0);
            let avail = ui.available_size();
            let (rect, _) = ui.allocate_exact_size(size.max(avail), Sense::hover());
            // Fondo punteado
            let clip = ui.clip_rect().intersect(rect);
            let step = 20.0;
            let mut x = rect.left() + ((clip.left() - rect.left()) / step).floor() * step;
            while x < clip.right() {
                let mut y = rect.top() + ((clip.top() - rect.top()) / step).floor() * step;
                while y < clip.bottom() {
                    ui.painter().circle_filled(pos2(x, y), 1.0, c().dia_grid_dot);
                    y += step;
                }
                x += step;
            }
            let painter = Painter { ui, schema: &st.schema, z: st.zoom, show_types: st.show_types, show_docs: st.show_docs };
            let origin = rect.min + vec2(margin, margin);
            let mut path = Vec::new();
            painter.paint(ui, root, &lay, origin, &mut path, st.selected.as_ref(), acts);
        });
}

/// Detalles de la caja seleccionada, para el panel de información.
pub fn selected_info(ui: &mut egui::Ui, st: &SchemaState) -> Option<NodeId> {
    let (Some(root), Some(path)) = (st.root.as_ref(), st.selected.as_ref()) else {
        ui.label(RichText::new(l("Selecciona una caja del diagrama.", "Select a box in the diagram.")).color(c().muted));
        return None;
    };
    let node = node_at(root, path)?;
    let s = &st.schema;
    let mut jump = None;
    let kv = |ui: &mut egui::Ui, k: &str, v: String| {
        ui.label(RichText::new(k).color(c().muted));
        ui.label(v);
        ui.end_row();
    };
    match &node.kind {
        DKind::Element { decl } => {
            let d = s.resolve_element(decl);
            ui.label(RichText::new(format!("‹› {}", d.name)).color(c().syn_element).strong().size(15.0));
            egui::Grid::new("info-elem").num_columns(2).show(ui, |ui| {
                kv(ui, l("Tipo", "Type"), s.type_label(d).unwrap_or_else(|| l("(anónimo)", "(anonymous)").into()));
                kv(ui, l("Apariciones", "Occurrences"), decl.occurs.label());
                if decl.reference.is_some() {
                    kv(ui, l("Referencia", "Reference"), l("elemento global", "global element").into());
                }
                if let Some(v) = &d.default {
                    kv(ui, l("Por defecto", "Default"), v.clone());
                }
                if let Some(v) = &d.fixed {
                    kv(ui, l("Fijo", "Fixed"), v.clone());
                }
                if d.nillable {
                    kv(ui, l("Nulo", "Nillable"), l("admite xsi:nil", "allows xsi:nil").into());
                }
                if d.is_abstract {
                    kv(ui, l("Abstracto", "Abstract"), l("sí", "yes").into());
                }
            });
            if let Some(doc) = &d.doc {
                ui.add_space(4.0);
                ui.label(RichText::new(doc).italics());
            }
            if let Some(t) = s.simple_type_of(d) {
                ui.add_space(4.0);
                simple_type_details(ui, t);
            }
            let attrs = s.attributes_of(node);
            if !attrs.is_empty() {
                ui.add_space(6.0);
                attributes_table(ui, &attrs);
            }
            ui.add_space(4.0);
            if ui.link(l("Ir a la definición", "Go to definition")).clicked() {
                jump = Some(d.node);
            }
        }
        DKind::ComplexType { ty } => {
            ui.label(RichText::new(tr!("Tipo complejo {}", "Complex type {}", ty.name.clone().unwrap_or_default())).strong().size(15.0));
            if let Some(b) = &ty.base {
                ui.label(tr!("Deriva de {}", "Derived from {}", b.display));
            }
            if ty.mixed {
                ui.label(l("Contenido mixto (texto y elementos)", "Mixed content (text and elements)"));
            }
            if let Some(doc) = &ty.doc {
                ui.label(RichText::new(doc).italics());
            }
            attributes_table(ui, &s.attributes_of(node));
            if ui.link(l("Ir a la definición", "Go to definition")).clicked() {
                jump = Some(ty.node);
            }
        }
        DKind::Compositor { kind, occurs } => {
            ui.label(RichText::new(format!("Compositor: {}", kind.label())).strong());
            ui.label(match kind {
                CompositorKind::Sequence => l("Los hijos deben aparecer en este orden.", "Children must appear in this order."),
                CompositorKind::Choice => l("Debe aparecer uno de los hijos.", "One of the children must appear."),
                CompositorKind::All => l("Los hijos pueden aparecer en cualquier orden, cada uno como mucho una vez.", "Children can appear in any order, each at most once."),
            });
            ui.label(tr!("Apariciones: {}", "Occurrences: {}", occurs.label()));
        }
        DKind::GroupRef { reference, occurs } => {
            ui.label(RichText::new(tr!("Grupo {}", "Group {}", reference.display)).strong());
            ui.label(tr!("Apariciones: {}", "Occurrences: {}", occurs.label()));
        }
        DKind::Group { group } => {
            ui.label(RichText::new(tr!("Grupo {}", "Group {}", group.name)).strong());
            if let Some(doc) = &group.doc {
                ui.label(RichText::new(doc).italics());
            }
        }
        DKind::Any { occurs, namespace } => {
            ui.label(RichText::new(l("Comodín (any)", "Wildcard (any)")).strong());
            ui.label(tr!("Espacio de nombres: {namespace}", "Namespace: {namespace}"));
            ui.label(tr!("Apariciones: {}", "Occurrences: {}", occurs.label()));
        }
    }
    jump
}
