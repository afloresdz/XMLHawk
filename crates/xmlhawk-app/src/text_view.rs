//! Vista de texto: editor con números de línea, resaltado y marcas.

use crate::highlight::{self, Overlays};
use crate::tab::DocTab;
use crate::theme::{self, c};
use eframe::egui::{self, text::CCursor, text_selection::CCursorRange, Galley, Sense};
use xmlhawk_core::xpath::XPathItem;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Resaltado ya calculado, para no volver a analizar el texto en cada fotograma.
///
/// Se guarda la descripción del texto (con sus colores), no el texto ya
/// maquetado: egui puede regenerar su atlas de glifos y un texto maquetado
/// de un fotograma anterior apuntaría a glifos que ya no existen. egui tiene
/// su propia caché de maquetación, que sí se invalida en ese caso.
#[derive(Default)]
pub struct HighlightCache {
    key: u64,
    job: Option<egui::text::LayoutJob>,
}

pub fn show(ui: &mut egui::Ui, tab: &mut DocTab, cache: &mut HighlightCache) {
    let font = theme::mono(13.0);
    let row_height = ui.fonts_mut(|f| f.row_height(&font));
    let char_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));

    let overlays = overlays_for(tab);
    let line_count = tab.source.bytes().filter(|&b| b == b'\n').count() + 1;
    let digits = line_count.to_string().len().max(3);
    let gutter_width = digits as f32 * char_width + 18.0;
    let editor_id = egui::Id::unique(("texto", tab.id));

    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| -> Arc<Galley> {
        let text = buf.as_str();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        overlays.hash(&mut h);
        ui.ctx().pixels_per_point().to_bits().hash(&mut h);
        // Los colores dependen del tema: al cambiarlo hay que volver a maquetar.
        theme::is_dark().hash(&mut h);
        let key = h.finish();
        if cache.key != key || cache.job.is_none() {
            cache.job = Some(highlight::layout_job(text, font.clone(), &overlays));
            cache.key = key;
        }
        ui.painter().layout_job(cache.job.clone().unwrap_or_default())
    };

    let jump = tab.pending_jump.take();
    let source_before_len = tab.source.len();
    let mut changed = false;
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
                    let idx = cr.primary.index.0;
                    let byte = tab.source.char_indices().nth(idx).map(|(i, _)| i).unwrap_or(tab.source.len());
                    if new_cursor.is_none() && (output.response.clicked() || output.response.changed() || byte != tab.cursor) {
                        new_cursor = Some(byte);
                    }
                }
            });
        });

    if changed || tab.source.len() != source_before_len {
        tab.text_changed();
    }
    if let Some(c) = new_cursor {
        if c != tab.cursor {
            tab.cursor = c;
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
