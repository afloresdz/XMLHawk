//! Vista de texto: editor con números de línea, resaltado y marcas.

use crate::highlight::{self, Overlays};
use crate::tab::DocTab;
use crate::theme::{self, c};
use eframe::egui::{self, text::CCursor, text_selection::CCursorRange, Galley, Key, Modifiers, RichText, Sense};
use xmlhawk_core::assist::{qualify, resolve_qname, text_context, Assist, TextContext};
use xmlhawk_core::i18n::l;
use xmlhawk_core::xpath::XPathItem;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Texto ya coloreado y maquetado, para no volver a hacerlo en cada fotograma.
#[derive(Default)]
pub struct HighlightCache {
    /// Marcas (errores, XPath, selección) y estilo con que se maquetó.
    overlays_key: u64,
    style_key: (u32, bool),
    /// Texto ya maquetado: se devuelve tal cual mientras nada cambie.
    galley: Option<Arc<Galley>>,
    /// Ocupación del atlas de glifos al maquetar: si baja, egui lo ha vaciado y
    /// el texto maquetado apunta a glifos que ya no están.
    atlas_fill: f32,
    /// Líneas del texto maquetado (para el margen de números).
    line_count: usize,
    /// Líneas ya maquetadas: al cambiar el texto solo se maquetan las que
    /// cambian (ver `text_layout`).
    incremental: crate::text_layout::IncrementalLayout,
    /// Última conversión del cursor de carácter a byte: (versión, longitud del
    /// texto, carácter) → byte. Contar los caracteres desde el principio en cada
    /// fotograma es lento con archivos grandes.
    cursor_map: Option<((u64, usize, usize), usize)>,
    /// Lista de autocompletado abierta.
    completion: Option<Completion>,
    /// Abrir el autocompletado en el próximo fotograma (tras insertar un atributo).
    reopen: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompKind {
    Element,
    Attribute,
    Value,
}

struct CompItem {
    label: String,
    detail: String,
    insert: String,
    /// Cuántos bytes antes del final de `insert` queda el cursor.
    cursor_back: usize,
    needed: bool,
}

struct Completion {
    kind: CompKind,
    items: Vec<CompItem>,
    selected: usize,
    /// Comienzo de lo que se reemplaza (lo ya escrito del nombre o del valor).
    replace_start: usize,
}

/// Sugerencias para la posición del cursor según el esquema.
fn compute(text: &str, cursor: usize, assist: &Assist) -> Option<Completion> {
    let (ctx, scope) = text_context(text, cursor);
    let starts = |label: &str, partial: &str| {
        let p = partial.to_lowercase();
        let lbl = label.to_lowercase();
        lbl.starts_with(&p) || lbl.split(':').nth(1).is_some_and(|loc| loc.starts_with(&p))
    };
    let (kind, items, replace_start) = match ctx {
        TextContext::Content { path, siblings, partial, partial_start, after_lt } => {
            let rpath: Vec<(Option<&str>, &str)> = path.iter().map(|p| resolve_qname(p, &scope, false)).collect();
            let cands: Vec<(xmlhawk_core::xsd::ElementDecl, bool)> = if rpath.is_empty() {
                if !siblings.is_empty() {
                    return None; // ya hay elemento raíz
                }
                assist.roots().into_iter().map(|d| (d.clone(), false)).collect()
            } else {
                let decl = assist.decl_for_path(&rpath)?;
                let sibs: Vec<(Option<&str>, &str)> = siblings.iter().map(|p| resolve_qname(p, &scope, false)).collect();
                assist.insertable_at(&decl, &sibs, sibs.len()).into_iter().map(|s| (s.decl, s.needed)).collect()
            };
            let items: Vec<CompItem> = cands
                .into_iter()
                .filter_map(|(d, needed)| {
                    let qname = qualify(d.ns.as_deref(), &d.name, &scope);
                    if !starts(&qname, &partial) {
                        return None;
                    }
                    let has_content = assist.allows_children(&d)
                        || assist.element_values(&d).type_label.is_some()
                        || (d.type_ref.is_none() && d.inline.is_none());
                    let open = if after_lt { "" } else { "<" };
                    let (insert, back) = if has_content {
                        let close = format!("</{qname}>");
                        (format!("{open}{qname}>{close}"), close.len())
                    } else {
                        (format!("{open}{qname}/>"), 0)
                    };
                    Some(CompItem { label: qname, detail: d.doc.clone().unwrap_or_default(), insert, cursor_back: back, needed })
                })
                .collect();
            (CompKind::Element, items, if after_lt { partial_start } else { cursor })
        }
        TextContext::AttrName { path, present, partial, partial_start } => {
            let rpath: Vec<(Option<&str>, &str)> = path.iter().map(|p| resolve_qname(p, &scope, false)).collect();
            let decl = assist.decl_for_path(&rpath)?;
            let pres: Vec<(Option<&str>, &str)> = present.iter().map(|p| resolve_qname(p, &scope, true)).collect();
            let items = assist
                .attributes(&decl, &pres)
                .into_iter()
                .filter(|a| a.present.is_none() && !a.prohibited && starts(&a.name, &partial))
                .map(|a| {
                    let mut detail = a.type_label.clone().unwrap_or_default();
                    if !a.values.is_empty() {
                        detail.push_str(&format!(" · {}", a.values.join(" | ")));
                    }
                    CompItem { insert: format!("{}=\"\"", a.name), cursor_back: 1, needed: a.required, label: a.name, detail }
                })
                .collect();
            (CompKind::Attribute, items, partial_start)
        }
        TextContext::AttrValue { path, attr, partial, partial_start } => {
            let rpath: Vec<(Option<&str>, &str)> = path.iter().map(|p| resolve_qname(p, &scope, false)).collect();
            let decl = assist.decl_for_path(&rpath)?;
            let (ns, local) = resolve_qname(&attr, &scope, true);
            let info = assist.attribute_values(&decl, local, ns);
            let items = info
                .values
                .into_iter()
                .filter(|v| starts(v, &partial))
                .map(|v| CompItem { label: v.clone(), detail: String::new(), insert: v, cursor_back: 0, needed: false })
                .collect();
            (CompKind::Value, items, partial_start)
        }
        TextContext::None => return None,
    };
    let items: Vec<CompItem> = items;
    if items.is_empty() {
        return None;
    }
    Some(Completion { kind, items, selected: 0, replace_start })
}

pub fn show(ui: &mut egui::Ui, tab: &mut DocTab, cache: &mut HighlightCache, assist: Option<&Assist>) {
    let font = theme::mono(13.0);
    let row_height = ui.fonts_mut(|f| f.row_height(&font));
    let char_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));

    let overlays = overlays_for(tab);
    let line_count = if cache.galley.as_ref().is_some_and(|g| g.text().len() == tab.source.len()) {
        cache.line_count
    } else {
        tab.source.bytes().filter(|&b| b == b'\n').count() + 1
    };
    let digits = line_count.to_string().len().max(3);
    let gutter_width = digits as f32 * char_width + 18.0;
    let editor_id = egui::Id::unique(("texto", tab.id));

    // Teclas del autocompletado: se consumen antes de que las vea el editor.
    #[derive(PartialEq)]
    enum Nav {
        Move(i32),
        Accept,
        Close,
    }
    let focused = ui.memory(|m| m.has_focus(editor_id));
    let mut nav = None;
    if cache.completion.is_some() && focused {
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                nav = Some(Nav::Move(1));
            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                nav = Some(Nav::Move(-1));
            } else if i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab) {
                nav = Some(Nav::Accept);
            } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                nav = Some(Nav::Close);
            }
        });
    }
    let ctrl_space = focused && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Space));
    // Intro con sangría automática (se aplica antes de dibujar el editor).
    let mut auto_indented = false;
    if focused && nav.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), editor_id) {
            if let Some(range) = state.cursor.char_range() {
                let [a, b] = range.sorted_cursors();
                let to_byte = |ci: usize| tab.source.char_indices().nth(ci).map(|(i, _)| i).unwrap_or(tab.source.len());
                let (ab, bb) = (to_byte(a.index.0), to_byte(b.index.0));
                let unit = tab.doc.as_ref().map(|d| xmlhawk_core::edit::indent_unit(&tab.source, d)).unwrap_or_else(|| "  ".into());
                let (insert, back) = smart_newline(&tab.source, ab, bb, &unit);
                tab.source.replace_range(ab..bb, &insert);
                let new_idx = a.index.0 + insert[..insert.len() - back].chars().count();
                state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_idx))));
                state.store(ui.ctx(), editor_id);
                auto_indented = true;
            }
        }
    }
    let mut popup_anchor: Option<egui::Pos2> = None;
    let completion_open = cache.completion.is_some();

    let mut cursor_map = cache.cursor_map;
    let overlays_key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        overlays.hash(&mut h);
        h.finish()
    };
    // Los colores dependen del tema: al cambiarlo hay que volver a maquetar.
    let style_key = (ui.ctx().pixels_per_point().to_bits(), theme::is_dark());
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| -> Arc<Galley> {
        let text = buf.as_str();
        let fill = ui.fonts(|f| f.font_atlas_fill_ratio());
        let same_text = cache.galley.as_ref().is_some_and(|g| g.text() == text);
        let same_marks = cache.overlays_key == overlays_key && cache.style_key == style_key;
        if let Some(g) = cache.galley.as_ref().filter(|_| same_text && same_marks && fill >= cache.atlas_fill) {
            cache.atlas_fill = fill;
            return g.clone();
        }
        if fill < cache.atlas_fill {
            cache.incremental.clear(); // El atlas se vació: las líneas guardadas no valen.
        }
        if !same_text {
            cache.line_count = text.bytes().filter(|&b| b == b'\n').count() + 1;
        }
        cache.overlays_key = overlays_key;
        cache.style_key = style_key;
        let g = cache.incremental.layout(ui, text, highlight::highlight(text, font.clone(), &overlays));
        cache.atlas_fill = ui.fonts(|f| f.font_atlas_fill_ratio());
        cache.galley = Some(g.clone());
        g
    };

    let jump = tab.pending_jump.take();
    let source_before_len = tab.source.len();
    let mut changed = auto_indented;
    let mut new_cursor = None;

    egui::ScrollArea::both()
        .id_salt(("scroll-texto", tab.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (gutter, _) = ui.allocate_exact_size(
                    egui::vec2(gutter_width, line_count as f32 * row_height + 8.0),
                    Sense::hover(),
                );
                let edit = egui::TextEdit::multiline(&mut tab.source)
                    .id(editor_id)
                    .font(egui::TextStyle::Monospace)
                    .code_editor()
                    .lock_focus(true)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 4 })
                    .desired_width(f32::INFINITY)
                    .desired_rows(40)
                    .layouter(&mut layouter);
                let mut output = edit.show(ui);
                if output.response.changed() {
                    changed = true;
                }

                // Números de línea, alineados con las filas del texto.
                let painter = ui.painter_at(gutter.intersect(ui.clip_rect()));
                painter.rect_filled(gutter, 0.0, c().gutter_bg);
                painter.line_segment(
                    [gutter.right_top(), gutter.right_bottom()],
                    egui::Stroke::new(1.0, c().gutter_line),
                );
                let error_line = tab.error.as_ref().map(|e| e.pos.line);
                let current_line = tab.doc.as_ref().map(|d| d.lines.line_col(&tab.source, tab.cursor).line);
                let mut line = 1;
                let mut at_line_start = true;
                let clip = ui.clip_rect();
                for row in &output.galley.rows {
                    let y = output.galley_pos.y + row.pos.y;
                    if at_line_start && y + row_height >= clip.top() && y <= clip.bottom() {
                        let color = if Some(line) == error_line {
                            c().error
                        } else if Some(line) == current_line {
                            c().syn_element
                        } else {
                            c().muted
                        };
                        painter.text(
                            egui::pos2(gutter.right() - 8.0, y + row_height / 2.0),
                            egui::Align2::RIGHT_CENTER,
                            line.to_string(),
                            font.clone(),
                            color,
                        );
                    }
                    at_line_start = row.ends_with_newline;
                    if row.ends_with_newline {
                        line += 1;
                    }
                }

                // Salto pedido desde otra vista: seleccionar y desplazar.
                if let Some(range) = jump {
                    if range.end <= tab.source.len() {
                        let a = tab.source[..range.start].chars().count();
                        let b = a + tab.source[range.start..range.end].chars().count();
                        output.state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
                        output.state.clone().store(ui.ctx(), editor_id);
                        let r = output.galley.pos_from_cursor(CCursor::new(a));
                        let rect = r.translate(output.galley_pos.to_vec2()).expand(row_height * 3.0);
                        ui.scroll_to_rect(rect, Some(egui::Align::Center));
                        ui.memory_mut(|m| m.request_focus(editor_id));
                        new_cursor = Some(range.start);
                    }
                }
                if let Some(cr) = output.cursor_range {
                    if completion_open || ctrl_space || output.response.changed() {
                        let r = output.galley.pos_from_cursor(cr.primary);
                        popup_anchor = Some(r.translate(output.galley_pos.to_vec2()).left_bottom());
                    }
                    let idx = cr.primary.index.0;
                    let key = (tab.version, tab.source.len(), idx);
                    let byte = match cursor_map {
                        Some((k, b)) if k == key && !output.response.changed() => b,
                        _ => {
                            let b = tab.source.char_indices().nth(idx).map(|(i, _)| i).unwrap_or(tab.source.len());
                            cursor_map = Some((key, b));
                            b
                        }
                    };
                    if new_cursor.is_none() && (output.response.clicked() || output.response.changed() || byte != tab.cursor) {
                        new_cursor = Some(byte);
                    }
                }
            });
        });

    cache.cursor_map = cursor_map;
    if changed || tab.source.len() != source_before_len {
        tab.text_changed();
    }
    // ---- Autocompletado
    let old_cursor = tab.cursor;
    if let Some(c) = new_cursor {
        tab.cursor = c.min(tab.source.len());
    }
    let mut accept: Option<usize> = None;
    match nav {
        Some(Nav::Move(d)) => {
            if let Some(comp) = cache.completion.as_mut() {
                let n = comp.items.len() as i32;
                comp.selected = ((comp.selected as i32 + d).rem_euclid(n.max(1))) as usize;
            }
        }
        Some(Nav::Accept) => accept = cache.completion.as_ref().map(|c| c.selected),
        Some(Nav::Close) => cache.completion = None,
        None => {}
    }
    if let Some(assist) = assist {
        let typed_now = changed || tab.source.len() != source_before_len;
        let before = tab.source[..tab.cursor.min(tab.source.len())].chars().last();
        let trigger = ctrl_space
            || cache.reopen
            || (typed_now && matches!(before, Some('<') | Some(' ') | Some('"') | Some('\'')))
            || (typed_now && cache.completion.is_some());
        if trigger && accept.is_none() {
            cache.reopen = false;
            let comp = compute(&tab.source, tab.cursor, assist);
            // Con un espacio solo interesa si estamos dentro de una etiqueta.
            let keep = match (&comp, before) {
                (Some(c), Some(' ')) if !ctrl_space => c.kind == CompKind::Attribute,
                _ => true,
            };
            cache.completion = if keep { comp } else { None };
        }
    }
    // Lista emergente bajo el cursor.
    if cache.completion.is_some() && popup_anchor.is_none() {
        // Se acaba de abrir sin datos del cursor: dibujarla en el siguiente fotograma.
        ui.ctx().request_repaint();
    }
    if let (Some(comp), Some(anchor)) = (cache.completion.as_ref(), popup_anchor) {
        let resp = egui::Area::new(egui::Id::unique(("autocompletar", tab.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor + egui::vec2(0.0, 2.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(240.0);
                    let mut clicked = None;
                    for (i, it) in comp.items.iter().enumerate().take(14) {
                        let color = if it.needed {
                            c().error
                        } else {
                            match comp.kind {
                                CompKind::Element => c().syn_element,
                                CompKind::Attribute => c().syn_attr,
                                CompKind::Value => c().syn_value,
                            }
                        };
                        let mut text = RichText::new(&it.label).monospace().color(color);
                        if it.needed {
                            text = text.strong();
                        }
                        ui.horizontal(|ui| {
                            let r = ui.selectable_label(i == comp.selected, text);
                            if !it.detail.is_empty() {
                                let d: String = it.detail.chars().take(48).collect();
                                ui.label(RichText::new(d).small().color(c().muted));
                            }
                            if r.clicked() {
                                clicked = Some(i);
                            }
                        });
                    }
                    if comp.items.len() > 14 {
                        ui.label(RichText::new(format!("… +{}", comp.items.len() - 14)).small().color(c().muted));
                    }
                    ui.label(RichText::new(l("↑↓ elegir · Intro aceptar · Esc cerrar", "↑↓ choose · Enter accept · Esc close")).small().color(c().muted));
                    clicked
                })
                .inner
            });
        if let Some(i) = resp.inner {
            accept = Some(i);
        }
    }
    if let Some(i) = accept {
        if let Some(comp) = cache.completion.take() {
            if let Some(it) = comp.items.get(i) {
                let start = comp.replace_start.min(tab.cursor).min(tab.source.len());
                let end = tab.cursor.min(tab.source.len()).max(start);
                tab.source.replace_range(start..end, &it.insert);
                let cur = start + it.insert.len() - it.cursor_back;
                tab.text_changed();
                tab.cursor = cur;
                tab.pending_jump = Some(cur..cur);
                // Tras un atributo, ofrecer sus valores.
                cache.reopen = comp.kind == CompKind::Attribute;
            }
        }
    } else if cache.completion.is_some() && !focused && nav.is_none() {
        cache.completion = None;
    }

    if tab.cursor != old_cursor {
        let c = tab.cursor;
        {
            // Seguir el cursor en las demás vistas.
            if let Some(doc) = tab.current_doc() {
                if let Some(id) = doc.node_at_offset(c) {
                    let id = if doc.node(id).is_element() { id } else { doc.node(id).parent.unwrap_or(id) };
                    tab.selected = Some(id);
                    tab.selected_attr = None;
                }
            }
        }
    }
}

fn overlays_for(tab: &DocTab) -> Overlays {
    let mut o = Overlays::default();
    if let Some(e) = &tab.error {
        let start = e.offset.min(tab.source.len());
        let end = tab.source[start..]
            .char_indices()
            .find(|(i, c)| *i > 0 && (c.is_whitespace() || *c == '<' || *c == '>'))
            .map(|(i, _)| start + i)
            .unwrap_or(tab.source.len());
        let end = if end == start {
            // Error al final del texto: marcar el último carácter.
            tab.source[..start].char_indices().last().map(|(i, _)| i).unwrap_or(0)
        } else {
            end
        };
        o.error = Some(start.min(end)..start.max(end).max(start + 1).min(tab.source.len()));
    }
    if let (Some(doc), Some(v)) = (tab.current_doc(), &tab.validation) {
        for i in v.issues.iter().take(2000) {
            if i.node >= doc.nodes.len() {
                continue;
            }
            let n = doc.node(i.node);
            match i.attr.and_then(|a| n.attributes.get(a)) {
                Some(a) => o.invalid.push(a.range.clone()),
                None if n.is_element() => o.invalid.push(n.range.start..n.start_tag_end),
                None => o.invalid.push(n.range.clone()),
            }
        }
    }
    if let (Some(doc), Some(Ok(items))) = (tab.current_doc(), &tab.xpath.result) {
        for it in items.iter().take(5000) {
            match it {
                XPathItem::Node(id) => {
                    let n = doc.node(*id);
                    let end = if n.is_element() { n.start_tag_end } else { n.range.end };
                    o.matches.push(n.range.start..end);
                }
                XPathItem::Attribute(el, i) => o.matches.push(doc.node(*el).attributes[*i].range.clone()),
                XPathItem::Value { .. } => {}
            }
        }
    }
    o
}

/// Salto de línea con sangría: conserva la de la línea actual y añade un nivel
/// tras una etiqueta de apertura; entre `<x>` y `</x>` deja la de cierre en
/// su propia línea. Devuelve el texto y cuántos bytes antes de su final queda
/// el cursor.
fn smart_newline(src: &str, start: usize, end: usize, unit: &str) -> (String, usize) {
    let line_start = src[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let indent: String = src[line_start..start].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let before = src[..start].trim_end_matches([' ', '\t']);
    let opens_tag = before.ends_with('>') && !before.ends_with("/>") && !before.ends_with("?>") && !before.ends_with("-->") && {
        let lt = before.rfind('<').unwrap_or(0);
        let tag = &before[lt..];
        !tag.starts_with("</") && !tag.starts_with("<!") && !tag.starts_with("<?")
    };
    let closes_next = src[end..].trim_start_matches([' ', '\t']).starts_with("</");
    if opens_tag && closes_next {
        let inner = format!("\n{indent}{unit}");
        let tail = format!("\n{indent}");
        (format!("{inner}{tail}"), tail.len())
    } else if opens_tag {
        (format!("\n{indent}{unit}"), 0)
    } else {
        (format!("\n{indent}"), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::smart_newline;

    #[test]
    fn indents_new_lines() {
        let s = "<a>\n  <b>x</b>";
        assert_eq!(smart_newline(s, s.len(), s.len(), "  "), ("\n  ".to_string(), 0));
        let s = "<a>\n  <b></b>";
        let at = s.find("</b>").unwrap();
        assert_eq!(smart_newline(s, at, at, "  "), ("\n    \n  ".to_string(), 3));
        let s = "<a>\n  <c/>";
        assert_eq!(smart_newline(s, s.len(), s.len(), "  "), ("\n  ".to_string(), 0));
    }
}
