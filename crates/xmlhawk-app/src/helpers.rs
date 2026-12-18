//! Panel de ayudantes de entrada: elementos, atributos y valores que permite
//! el esquema para el nodo seleccionado.

use crate::tab::DocTab;
use crate::theme::{c, icon, with_icon};
use eframe::egui::{self, RichText, Sense};
use xmlhawk_core::assist::{qualify, Assist, AttrSuggestion, ChildSuggestion, NsScope, ValueInfo};
use xmlhawk_core::doc::{Document, NodeId};
use xmlhawk_core::edit::{self, Patch};
use xmlhawk_core::i18n::l;
use xmlhawk_core::tr;

/// Lo que muestra el panel, calculado una sola vez por documento, selección y
/// esquema: preguntar al esquema qué cabe en cada sitio recorre el modelo de
/// contenido y es caro para repetirlo en cada fotograma.
/// Pestaña, versión del documento, nodo seleccionado, posición en el texto,
/// esquema e idioma con que se calculó.
type Key = (u64, u64, Option<NodeId>, Option<usize>, usize, u8);

#[derive(Default)]
pub struct Cache {
    key: Option<Key>,
    data: Option<Data>,
}

struct Data {
    el: NodeId,
    el_name: String,
    decl: Option<xmlhawk_core::xsd::ElementDecl>,
    allows_children: bool,
    allows_any: bool,
    inside: Vec<ChildSuggestion>,
    /// Padre y elementos que pueden ir detrás del seleccionado.
    after: Option<(NodeId, Vec<ChildSuggestion>)>,
    attrs: Vec<AttrSuggestion>,
    /// Título, información de valores, valor actual y atributo (si es de un atributo).
    values: (String, ValueInfo, Option<String>, Option<usize>),
}

fn compute(tab: &DocTab, doc: &Document, assist: &Assist) -> Option<Data> {
    let root = doc.root_element()?;
    // Elemento de referencia: el seleccionado (o el padre de un texto), o la raíz.
    let el = match tab.selected {
        Some(s) if doc.node(s).is_element() => s,
        Some(s) => doc.node(s).parent.filter(|&p| doc.node(p).is_element()).unwrap_or(root),
        None => root,
    };
    let el_name = doc.node(el).name.display();
    let Some(decl) = assist.decl_for_node(doc, el) else {
        return Some(Data {
            el,
            el_name,
            decl: None,
            allows_children: false,
            allows_any: false,
            inside: Vec::new(),
            after: None,
            attrs: Vec::new(),
            values: (String::new(), ValueInfo::default(), None, None),
        });
    };
    let kids: Vec<NodeId> = doc.element_children(el).collect();
    let inside = assist.children(&decl, &as_refs(&names_of(doc, &kids)));
    let after = doc.node(el).parent.filter(|&p| doc.node(p).is_element()).and_then(|parent| {
        let pdecl = assist.decl_for_node(doc, parent)?;
        let sibs: Vec<NodeId> = doc.element_children(parent).collect();
        let idx = sibs.iter().position(|&k| k == el).unwrap_or(0);
        Some((parent, assist.insertable_at(&pdecl, &as_refs(&names_of(doc, &sibs)), idx + 1)))
    });
    let present: Vec<(Option<String>, String)> = doc.node(el).attributes.iter().map(|a| (a.name.ns.clone(), a.name.local.clone())).collect();
    let attrs = assist.attributes(&decl, &as_refs(&present));
    let target_attr = tab.selected_attr.filter(|&i| tab.selected == Some(el) && i < doc.node(el).attributes.len());
    let values = match target_attr {
        Some(i) => {
            let a = &doc.node(el).attributes[i];
            let info = assist.attribute_values(&decl, &a.name.local, a.name.ns.as_deref());
            (tr!("Valores de «{}»", "Values of “{}”", a.name.display()), info, Some(a.value.clone()), Some(i))
        }
        None => {
            let info = assist.element_values(&decl);
            let cur = doc.is_simple_element(el).then(|| doc.simple_text(el));
            (tr!("Valores de «{}»", "Values of “{}”", el_name), info, cur, None)
        }
    };
    Some(Data {
        el,
        el_name,
        allows_children: assist.allows_children(&decl),
        allows_any: assist.allows_any(&decl),
        decl: Some(decl),
        inside,
        after,
        attrs,
        values,
    })
}

pub enum HelperAction {
    /// Inserta un elemento; el desplazamiento indica dónde queda, para seleccionarlo.
    Insert(Vec<Patch>, usize),
    Patch(Vec<Patch>),
}

/// Nombre de una faceta en el idioma de la interfaz.
pub fn facet_label(name: &str) -> &str {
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

fn names_of(doc: &Document, ids: &[NodeId]) -> Vec<(Option<String>, String)> {
    ids.iter().map(|&k| (doc.node(k).name.ns.clone(), doc.node(k).name.local.clone())).collect()
}

fn as_refs(v: &[(Option<String>, String)]) -> Vec<(Option<&str>, &str)> {
    v.iter().map(|(n, l)| (n.as_deref(), l.as_str())).collect()
}

/// Parche que inserta un elemento (con lo obligatorio) en la posición indicada.
fn insert_patch(source: &str, doc: &Document, assist: &Assist, parent: NodeId, s: &ChildSuggestion) -> (Patch, usize) {
    let scope: NsScope = doc.in_scope_namespaces(parent);
    let qname = qualify(s.ns.as_deref(), &s.name, &scope);
    let unit = edit::indent_unit(source, doc);
    let snippet = assist.skeleton(&s.decl, &qname, &unit);
    let kids: Vec<NodeId> = doc.element_children(parent).collect();
    let patch = match kids.get(s.position) {
        Some(&next) => edit::insert_before_snippet(source, doc, next, &snippet),
        None => edit::add_child_snippet(source, doc, parent, &snippet),
    };
    let lt = patch.text.find('<').unwrap_or(0);
    let at = patch.range.start + lt;
    (patch, at)
}

pub fn show(ui: &mut egui::Ui, tab: &DocTab, schema: Option<&std::sync::Arc<xmlhawk_core::xsd::Schema>>, cache: &mut Cache) -> Option<HelperAction> {
    let mut action = None;
    ui.label(RichText::new(with_icon(icon::EDIT, l("Ayudantes de entrada", "Entry helpers"))).font(crate::theme::semibold(13.5)));
    if tab.is_xsd() {
        ui.label(RichText::new(l("Los ayudantes se usan en documentos XML que indican su esquema.", "Helpers are used in XML documents that reference their schema.")).color(c().muted));
        return None;
    }
    let Some(schema) = schema else {
        match &tab.assist_error {
            Some(e) => ui.label(RichText::new(format!("⚠ {e}")).color(c().warn)),
            None => ui.label(
                RichText::new(l(
                    "Sin esquema. Usa XML → Asignar esquema… (o Generar esquema XSD…) para tener sugerencias.",
                    "No schema. Use XML → Assign schema… (or Generate XSD schema…) to get suggestions.",
                ))
                .color(c().muted),
            ),
        };
        return None;
    };
    let Some(doc) = tab.doc.as_ref() else {
        ui.label(RichText::new(l("El documento no está bien formado.", "The document is not well-formed.")).color(c().muted));
        return None;
    };
    // Recalcular solo si cambió el documento, la selección o el esquema.
    // (los títulos dependen del idioma)
    let key = (tab.id, tab.version, tab.selected, tab.selected_attr, std::sync::Arc::as_ptr(schema) as usize, xmlhawk_core::i18n::lang() as u8);
    if cache.key != Some(key) {
        let assist = Assist::new(schema);
        cache.data = compute(tab, doc, &assist);
        cache.key = Some(key);
    }
    let data = cache.data.as_ref()?;
    if data.decl.is_none() {
        ui.label(RichText::new(tr!("«{}» no está declarado en el esquema.", "“{}” is not declared in the schema.", data.el_name)).color(c().warn));
        return None;
    }
    let editable = tab.doc_current;
    if !editable {
        ui.label(RichText::new(l("Corrige los errores del texto para poder insertar.", "Fix the errors in the text to be able to insert.")).color(c().warn).small());
    }
    let source = tab.source.as_str();
    let (el, el_name) = (data.el, data.el_name.as_str());

    egui::ScrollArea::vertical().id_salt(("ayudantes", tab.id)).auto_shrink([false, false]).show(ui, |ui| {
        // ---- Elementos
        egui::CollapsingHeader::new(RichText::new(l("Elementos", "Elements")).strong()).id_salt("ay-elementos").default_open(true).show(ui, |ui| {
            if data.allows_children {
                ui.label(RichText::new(tr!("Dentro de «{}»", "Inside “{}”", el_name)).color(c().muted).small());
                if data.inside.is_empty() {
                    ui.label(RichText::new(l("(nada más que añadir)", "(nothing else to add)")).color(c().muted).italics());
                }
                for s in &data.inside {
                    if element_row(ui, s, editable) {
                        let (p, at) = insert_patch(source, doc, &Assist::new(schema), el, s);
                        action = Some(HelperAction::Insert(vec![p], at));
                    }
                }
                if data.allows_any {
                    ui.label(RichText::new(l("· admite otros elementos (comodín)", "· allows other elements (wildcard)")).color(c().muted).small());
                }
            } else {
                ui.label(RichText::new(tr!("«{}» no admite elementos hijos.", "“{}” does not allow child elements.", el_name)).color(c().muted).small());
            }
            // Hermanos que pueden ir detrás.
            if let Some((parent, after)) = &data.after {
                ui.add_space(4.0);
                ui.label(RichText::new(tr!("Después de «{}»", "After “{}”", el_name)).color(c().muted).small());
                if after.is_empty() {
                    ui.label(RichText::new(l("(ninguno)", "(none)")).color(c().muted).italics());
                }
                for s in after {
                    if element_row(ui, s, editable) {
                        let (p, at) = insert_patch(source, doc, &Assist::new(schema), *parent, s);
                        action = Some(HelperAction::Insert(vec![p], at));
                    }
                }
            }
        });

        // ---- Atributos
        egui::CollapsingHeader::new(RichText::new(tr!("Atributos de «{}»", "Attributes of “{}”", el_name)).strong())
            .id_salt("ay-atributos")
            .default_open(true)
            .show(ui, |ui| {
                if data.attrs.is_empty() {
                    ui.label(RichText::new(l("(no declara atributos)", "(no attributes declared)")).color(c().muted).italics());
                }
                for a in data.attrs.iter().filter(|a| !a.prohibited) {
                    if let Some(p) = attr_row(ui, doc, el, a, editable) {
                        action = Some(HelperAction::Patch(vec![p]));
                    }
                }
            });

        // ---- Valores
        let (title, info, current, target_attr) = &data.values;
        if !info.values.is_empty() || !info.facets.is_empty() || info.type_label.is_some() {
            egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt("ay-valores").default_open(true).show(ui, |ui| {
                if let Some(v) = value_section(ui, info, current.as_deref(), editable) {
                    let patch = match target_attr {
                        Some(i) => Some(edit::set_attribute_value(source, doc, el, *i, &v)),
                        None => edit::set_element_text(doc, el, &v),
                    };
                    if let Some(p) = patch {
                        action = Some(HelperAction::Patch(vec![p]));
                    }
                }
            });
        }
    });
    action
}

/// Fila de un elemento sugerido. Devuelve `true` si se ha pulsado.
fn element_row(ui: &mut egui::Ui, s: &ChildSuggestion, editable: bool) -> bool {
    let color = if s.needed { c().error } else { c().syn_element };
    let mut text = RichText::new(with_icon(icon::PLUS, &s.name)).color(color);
    if s.needed {
        text = text.strong();
    }
    let resp = ui.add_enabled(editable, egui::Button::new(text).frame(false));
    let mut tip = String::new();
    if s.needed {
        tip.push_str(l("Obligatorio: falta en el documento.\n", "Required: missing from the document.\n"));
    }
    if let Some(d) = &s.doc {
        tip.push_str(d);
        tip.push('\n');
    }
    tip.push_str(l("Clic para insertarlo con sus partes obligatorias.", "Click to insert it with its required parts."));
    resp.on_hover_text(tip).clicked()
}

/// Fila de un atributo. Devuelve el parche si se pulsa para añadirlo.
fn attr_row(ui: &mut egui::Ui, doc: &Document, el: NodeId, a: &AttrSuggestion, editable: bool) -> Option<Patch> {
    let mut tip = Vec::new();
    if let Some(t) = &a.type_label {
        tip.push(tr!("Tipo: {}", "Type: {}", t));
    }
    if let Some(d) = &a.default {
        tip.push(tr!("Por defecto: {}", "Default: {}", d));
    }
    if let Some(f) = &a.fixed {
        tip.push(tr!("Fijo: {}", "Fixed: {}", f));
    }
    if !a.values.is_empty() {
        tip.push(tr!("Valores: {}", "Values: {}", a.values.join(", ")));
    }
    if let Some(d) = &a.doc {
        tip.push(d.clone());
    }
    let tip = tip.join("\n");
    match a.present {
        Some(i) => {
            let v = &doc.node(el).attributes[i].value;
            let shown: String = v.chars().take(30).collect();
            let resp = ui.horizontal(|ui| {
                ui.label(RichText::new(icon::CHECK).color(c().ok));
                ui.label(RichText::new(&a.name).color(c().syn_attr));
                ui.label(RichText::new(format!("= {shown}")).color(c().muted));
            });
            if !tip.is_empty() {
                resp.response.on_hover_text(tip);
            }
            None
        }
        None => {
            let (glyph, color, label) = if a.required {
                (icon::WARN, c().error, format!("{} {}", a.name, l("(obligatorio)", "(required)")))
            } else {
                (icon::PLUS, c().syn_attr, a.name.clone())
            };
            let mut text = RichText::new(with_icon(glyph, &label)).color(color);
            if a.required {
                text = text.strong();
            }
            let resp = ui.add_enabled(editable, egui::Button::new(text).frame(false).sense(Sense::click()));
            let resp = resp.on_hover_text(if tip.is_empty() { l("Clic para añadirlo.", "Click to add it.").to_string() } else { tip });
            if resp.clicked() {
                let value = a.fixed.clone().or(a.default.clone()).or_else(|| a.values.first().cloned()).unwrap_or_default();
                return Some(edit::add_attribute(doc, el, &a.name, &value));
            }
            None
        }
    }
}

/// Lista de valores permitidos y facetas. Devuelve el valor elegido.
fn value_section(ui: &mut egui::Ui, info: &ValueInfo, current: Option<&str>, editable: bool) -> Option<String> {
    let mut chosen = None;
    if let Some(t) = &info.type_label {
        ui.label(RichText::new(tr!("Tipo: {}", "Type: {}", t)).color(c().muted).small());
    }
    if !info.values.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for v in &info.values {
                let selected = current.map(str::trim) == Some(v.as_str());
                let resp = ui.add_enabled(editable, egui::Button::selectable(selected, RichText::new(v).monospace()));
                if resp.on_hover_text(l("Clic para usar este valor.", "Click to use this value.")).clicked() {
                    chosen = Some(v.clone());
                }
            }
        });
    }
    for (f, v) in &info.facets {
        ui.horizontal(|ui| {
            ui.label(RichText::new(facet_label(f)).color(c().muted).small());
            ui.label(RichText::new(v).monospace().small());
        });
    }
    if info.values.is_empty() && info.facets.is_empty() {
        ui.label(RichText::new(l("(valor libre)", "(free value)")).color(c().muted).italics().small());
    }
    chosen
}
