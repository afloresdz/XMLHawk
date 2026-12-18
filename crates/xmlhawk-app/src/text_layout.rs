//! Maquetación incremental del texto para archivos grandes.
//!
//! egui ya maqueta y guarda cada línea por separado, pero en cada cambio recorre
//! el texto entero: copia y calcula el hash de cada línea con sus tramos de
//! color para buscarla en su caché. Con un archivo de varios megas eso cuesta
//! cientos de milisegundos por pulsación.
//!
//! Aquí se guardan las líneas ya maquetadas y, al cambiar el texto, solo se
//! vuelven a maquetar las que cambian: las del principio y el final del
//! documento que no se han tocado (y siguen con los mismos colores) se reutilizan
//! tal cual. El resultado se une con [`Galley::concat`], que comparte las filas.
//!
//! El reparto en líneas es el mismo que hace egui
//! (`GalleyCache::layout_each_paragraph_individually`), para que el cursor y la
//! selección del editor cuenten los caracteres igual.

use crate::highlight::{Highlighted, Span};
use eframe::egui::{self, Galley};
use eframe::epaint::text::{ByteIndex, LayoutJob, LayoutSection};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

/// Una línea maquetada del texto anterior.
struct Line {
    /// Bytes de la línea en el texto (sin su `\n`, salvo el último del texto).
    range: Range<usize>,
    /// Primer tramo de color del texto anterior que toca la línea.
    first_span: usize,
    galley: Arc<Galley>,
}

#[derive(Default)]
pub struct IncrementalLayout {
    /// Texto de la última maquetación (el de la galería unida).
    job: Option<Arc<LayoutJob>>,
    /// Sus colores.
    highlighted: Highlighted,
    lines: Vec<Line>,
    pixels_per_point: f32,
}

/// Rangos de las líneas, como los corta egui.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(text.len() / 32);
    let mut start = 0;
    while start < bytes.len() {
        let mut end = bytes[start..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| start + i);
        if end == bytes.len() - 1 && bytes[end] == b'\n' {
            end += 1; // El último salto de línea del texto va con la última línea.
        }
        out.push(start..end);
        start = end + 1;
    }
    out
}

impl IncrementalLayout {
    /// Olvida lo maquetado (cambió el atlas de glifos, la escala…).
    pub fn clear(&mut self) {
        self.lines.clear();
        self.job = None;
        self.highlighted = Highlighted::default();
    }

    /// Maqueta `text` con sus colores reutilizando las líneas que no han
    /// cambiado desde la llamada anterior.
    pub fn layout(&mut self, ui: &egui::Ui, text: &str, highlighted: Highlighted) -> Arc<Galley> {
        let ppp = ui.ctx().pixels_per_point();
        if ppp != self.pixels_per_point || highlighted.styles != self.highlighted.styles {
            self.clear();
            self.pixels_per_point = ppp;
        }
        if text.is_empty() {
            // egui da una fila vacía (para el cursor); sin líneas no habría ninguna.
            self.clear();
            return ui.painter().layout_job(LayoutJob::default());
        }
        let old_job = self.job.take();
        let old_text = old_job.as_deref().map_or("", |j| j.text.as_str());
        let old_spans = std::mem::take(&mut self.highlighted.spans);
        let spans = &highlighted.spans;
        // Prefijo y sufijo comunes (comparación rápida de bytes).
        let max = old_text.len().min(text.len());
        let prefix = common_prefix(old_text.as_bytes(), text.as_bytes());
        let suffix = common_suffix(&old_text.as_bytes()[prefix..], &text.as_bytes()[prefix..]).min(max - prefix);
        let new_len = text.len();
        let old_len = old_text.len();

        let ranges = line_ranges(text);
        let old_count = self.lines.len();
        let new_count = ranges.len();
        let mut old_lines: Vec<Option<Line>> = std::mem::take(&mut self.lines).into_iter().map(Some).collect();
        let mut galleys: Vec<Arc<Galley>> = Vec::with_capacity(new_count);
        let mut lines: Vec<Line> = Vec::with_capacity(new_count);
        // Líneas nuevas ya maquetadas en esta llamada, por su contenido: en XML
        // se repiten muchas (`</libro>`, sangrías…) y se comparten sin crear
        // otra vez su descripción para egui.
        let mut made: HashMap<u64, usize> = HashMap::new();
        let mut first = 0usize;
        for (i, r) in ranges.iter().enumerate() {
            while first < spans.len() && spans[first].end as usize <= r.start {
                first += 1;
            }
            let new_spans = line_slice(spans, first, r.end);
            // ¿Es la misma línea que en el texto anterior? Si está entera (con el
            // salto que la separa de la anterior) en el prefijo o en el sufijo
            // común, y con los mismos colores.
            let candidate = if r.end < prefix || (r.end == new_len && new_len == prefix && old_len == new_len) {
                Some(i)
            } else if r.start > new_len - suffix || (r.start == 0 && suffix == new_len) {
                (i + old_count).checked_sub(new_count)
            } else {
                None
            };
            let reused = candidate.and_then(|j| old_lines.get_mut(j)).and_then(|slot| {
                slot.take_if(|old| {
                    old.range.len() == r.len()
                        && same_spans(line_slice(&old_spans, old.first_span, old.range.end), old.range.start, new_spans, r.start, r.len())
                })
            });
            let galley = match reused {
                Some(old) => old.galley,
                None => {
                    let key = line_key(&text[r.clone()], new_spans, r.start, r.len());
                    let same = made.get(&key).map(|&k| &lines[k]).filter(|o| {
                        text[o.range.clone()] == text[r.clone()]
                            && same_spans(line_slice(spans, o.first_span, o.range.end), o.range.start, new_spans, r.start, r.len())
                    });
                    if let Some(o) = same {
                        let g = o.galley.clone();
                        galleys.push(g.clone());
                        lines.push(Line { range: r.clone(), first_span: first, galley: g });
                        continue;
                    }
                    made.insert(key, lines.len());
                    let line_job = LayoutJob {
                        text: text[r.clone()].to_owned(),
                        sections: new_spans.iter().map(|s| section(s, &highlighted, r.start, r.end)).collect(),
                        ..Default::default()
                    };
                    ui.painter().layout_job(line_job)
                }
            };
            galleys.push(galley.clone());
            lines.push(Line { range: r.clone(), first_span: first, galley });
        }
        drop(old_lines);
        drop(old_spans);
        // El texto de la galería unida (egui lo usa para el cursor y la
        // selección). Sus tramos no se usan (cada fila ya tiene sus glifos),
        // pero egui da por vacía una galería sin ninguno y no la pinta: basta
        // uno que lo cubra todo.
        drop(old_job);
        let whole = LayoutSection::new(ByteIndex(0)..ByteIndex(text.len()), highlighted.styles.first().cloned().unwrap_or_default());
        let job = Arc::new(LayoutJob { text: text.to_owned(), sections: vec![whole], ..Default::default() });
        self.job = Some(job.clone());
        self.lines = lines;
        self.highlighted = highlighted;
        let mut galley = Galley::concat(job, &galleys, ppp);
        // egui reserva en cada fotograma sitio para todos los vértices del texto,
        // aunque solo dibuja las filas visibles: con un archivo grande eran
        // decenas de megas por fotograma. Basta con lo que cabe en pantalla.
        galley.num_vertices = galley.num_vertices.min(16 * 1024);
        galley.num_indices = galley.num_indices.min(24 * 1024);
        Arc::new(galley)
    }
}

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    // Por bloques de 16 bytes y luego byte a byte.
    let n = a.len().min(b.len());
    let mut i = 0;
    while i + 16 <= n && a[i..i + 16] == b[i..i + 16] {
        i += 16;
    }
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    let n = a.len().min(b.len());
    let (a, b) = (&a[a.len() - n..], &b[b.len() - n..]);
    let mut i = 0;
    while i + 16 <= n && a[n - i - 16..n - i] == b[n - i - 16..n - i] {
        i += 16;
    }
    while i < n && a[n - i - 1] == b[n - i - 1] {
        i += 1;
    }
    i
}

/// Huella del contenido de una línea: su texto y sus tramos relativos.
fn line_key(line: &str, spans: &[Span], start: usize, len: usize) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    line.hash(&mut h);
    for s in spans {
        ((s.start as usize).saturating_sub(start), (s.end as usize).saturating_sub(start).min(len), s.style).hash(&mut h);
    }
    h.finish()
}

/// Tramos que tocan una línea que acaba en `end`, desde `first` (como los
/// reparte egui: los que empiezan como mucho en `end`).
fn line_slice(all: &[Span], first: usize, end: usize) -> &[Span] {
    let first = first.min(all.len());
    let n = all[first..].iter().take_while(|s| s.start as usize <= end).count();
    &all[first..first + n]
}

/// Tramo `s` recortado a la línea `start..end` y rebasado a su inicio, como lo
/// hace egui.
fn section(s: &Span, h: &Highlighted, start: usize, end: usize) -> LayoutSection {
    let (s_start, s_end) = (s.start as usize, s.end as usize);
    LayoutSection::new(ByteIndex(s_start.saturating_sub(start))..ByteIndex(s_end.min(end).saturating_sub(start)), h.styles[s.style as usize].clone())
}

/// ¿Dan los mismos tramos recortados dos líneas de `len` bytes, que empiezan en
/// `a_start` y `b_start` de sus textos?
fn same_spans(a: &[Span], a_start: usize, b: &[Span], b_start: usize, len: usize) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.style == y.style
                && (x.start as usize).saturating_sub(a_start) == (y.start as usize).saturating_sub(b_start)
                && (x.end as usize).saturating_sub(a_start).min(len) == (y.end as usize).saturating_sub(b_start).min(len)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(start: u32, end: u32, style: u8) -> Span {
        Span { start, end, style }
    }

    #[test]
    fn compares_clipped_spans() {
        // "ab\ncd": un tramo que cruza la línea y otro en la segunda.
        let a = [sp(0, 4, 1), sp(4, 5, 2)];
        // La misma segunda línea "cd" desplazada 3 bytes, con el primer tramo
        // más largo (empieza antes): recortado es igual.
        let b = [sp(0, 7, 1), sp(7, 8, 2)];
        assert!(same_spans(&a, 3, &b, 6, 2));
        let c = [sp(0, 7, 1), sp(7, 8, 3)];
        assert!(!same_spans(&a, 3, &c, 6, 2));
    }

    #[test]
    fn common_ends() {
        let a = b"0123456789abcdefghijXYZ0123456789abcdefghij";
        let b = b"0123456789abcdefghijXZ0123456789abcdefghij";
        let p = common_prefix(a, b);
        assert_eq!(p, 21);
        assert_eq!(common_suffix(&a[p..], &b[p..]), 21);
        assert_eq!(common_prefix(b"abc", b"abc"), 3);
        assert_eq!(common_suffix(b"", b"abc"), 0);
    }

    #[test]
    fn splits_like_egui() {
        assert_eq!(line_ranges("a\nbc\n"), vec![0..1, 2..5]);
        assert_eq!(line_ranges("a\n\nb"), vec![0..1, 2..2, 3..4]);
        assert_eq!(line_ranges("abc"), vec![0..3]);
        assert!(line_ranges("").is_empty());
    }
}
