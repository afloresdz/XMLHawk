//! Resaltado de sintaxis XML para la vista de texto.

use crate::theme::*;
use eframe::egui::{text::LayoutJob, Color32, FontId, Stroke, TextFormat};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    Punct,
    Element,
    Attr,
    Value,
    Text,
    Comment,
    Pi,
    CData,
    Entity,
}

fn color(t: Tok) -> Color32 {
    match t {
        Tok::Punct => c().syn_punct,
        Tok::Element => c().syn_element,
        Tok::Attr => c().syn_attr,
        Tok::Value => c().syn_value,
        Tok::Text => c().syn_text,
        Tok::Comment => c().syn_comment,
        Tok::Pi => c().syn_pi,
        Tok::CData => c().syn_cdata,
        Tok::Entity => c().syn_entity,
    }
}

fn find(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from >= b.len() {
        return None;
    }
    b[from..].windows(pat.len()).position(|w| w == pat).map(|p| p + from)
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// Divide el texto en fragmentos coloreados. Todos los cortes caen en
/// caracteres ASCII, así que son siempre límites de carácter válidos.
fn tokenize(text: &str) -> Vec<(Range<usize>, Tok)> {
    let b = text.as_bytes();
    let n = b.len();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut push = |r: Range<usize>, t: Tok| {
        if r.start < r.end {
            if let Some(last) = out.last_mut() {
                if last.1 == t && last.0.end == r.start {
                    last.0.end = r.end;
                    return;
                }
            }
            out.push((r, t));
        }
    };
    let mut i = 0;
    while i < n {
        if b[i] == b'<' {
            if b[i..].starts_with(b"<!--") {
                let end = find(b, i + 4, b"-->").map(|p| p + 3).unwrap_or(n);
                push(i..end, Tok::Comment);
                i = end;
            } else if b[i..].starts_with(b"<![CDATA[") {
                let end = find(b, i + 9, b"]]>").map(|p| p + 3).unwrap_or(n);
                push(i..end, Tok::CData);
                i = end;
            } else if b[i..].starts_with(b"<?") {
                let end = find(b, i + 2, b"?>").map(|p| p + 2).unwrap_or(n);
                push(i..end, Tok::Pi);
                i = end;
            } else if b[i..].starts_with(b"<!") {
                // DOCTYPE con posible subconjunto interno [...]
                let mut j = i + 2;
                let mut depth = 0i32;
                while j < n {
                    match b[j] {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        b'>' if depth <= 0 => {
                            j += 1;
                            break;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                push(i..j.min(n), Tok::Pi);
                i = j.min(n);
            } else {
                // Etiqueta
                let mut j = i + 1;
                if j < n && b[j] == b'/' {
                    j += 1;
                }
                push(i..j, Tok::Punct);
                let ns = j;
                while j < n && !is_ws(b[j]) && b[j] != b'>' && b[j] != b'/' && b[j] != b'<' {
                    j += 1;
                }
                push(ns..j, Tok::Element);
                loop {
                    let ws = j;
                    while j < n && is_ws(b[j]) {
                        j += 1;
                    }
                    push(ws..j, Tok::Text);
                    if j >= n {
                        break;
                    }
                    match b[j] {
                        b'>' => {
                            push(j..j + 1, Tok::Punct);
                            j += 1;
                            break;
                        }
                        b'/' => {
                            let end = if j + 1 < n && b[j + 1] == b'>' { j + 2 } else { j + 1 };
                            push(j..end, Tok::Punct);
                            j = end;
                            if end == j && b.get(j - 1) == Some(&b'>') {
                                break;
                            }
                        }
                        b'<' => break, // etiqueta sin cerrar
                        b'=' => {
                            push(j..j + 1, Tok::Punct);
                            j += 1;
                        }
                        b'"' | b'\'' => {
                            let q = b[j];
                            let end = b[j + 1..].iter().position(|&c| c == q).map(|p| j + 1 + p + 1).unwrap_or(n);
                            push(j..end, Tok::Value);
                            j = end;
                        }
                        _ => {
                            let s = j;
                            while j < n && !is_ws(b[j]) && !matches!(b[j], b'=' | b'>' | b'/' | b'<' | b'"' | b'\'') {
                                j += 1;
                            }
                            if j == s {
                                j += 1;
                            }
                            push(s..j, Tok::Attr);
                        }
                    }
                }
                i = j;
            }
        } else {
            let end = b[i..].iter().position(|&c| c == b'<').map(|p| p + i).unwrap_or(n);
            // Entidades dentro del texto
            let mut k = i;
            while k < end {
                if b[k] == b'&' {
                    let e = b[k..end].iter().position(|&c| c == b';' || is_ws(c)).map(|p| p + k);
                    match e {
                        Some(e) if b[e] == b';' => {
                            push(k..e + 1, Tok::Entity);
                            k = e + 1;
                        }
                        _ => {
                            push(k..k + 1, Tok::Text);
                            k += 1;
                        }
                    }
                } else {
                    let s = k;
                    while k < end && b[k] != b'&' {
                        k += 1;
                    }
                    push(s..k, Tok::Text);
                }
            }
            i = end;
        }
    }
    out
}

/// Marcas de fondo superpuestas al resaltado (error, coincidencias, selección).
#[derive(Clone, Debug, Default, Hash)]
pub struct Overlays {
    pub error: Option<Range<usize>>,
    /// Zonas con errores de validación.
    pub invalid: Vec<Range<usize>>,
    pub matches: Vec<Range<usize>>,
    pub selected: Option<Range<usize>>,
}

impl Overlays {
    fn background_at(&self, pos: usize) -> (Color32, bool) {
        if let Some(e) = &self.error {
            if e.contains(&pos) {
                return (c().bg_error, true);
            }
        }
        if self.invalid.iter().any(|m| m.contains(&pos)) {
            return (c().bg_invalid, true);
        }
        if self.matches.iter().any(|m| m.contains(&pos)) {
            return (c().bg_match, false);
        }
        if let Some(s) = &self.selected {
            if s.contains(&pos) {
                return (c().bg_selected, false);
            }
        }
        (Color32::TRANSPARENT, false)
    }

    /// Puntos donde puede cambiar el fondo.
    fn boundaries(&self) -> Vec<usize> {
        let mut v = Vec::new();
        for r in self.error.iter().chain(self.invalid.iter()).chain(self.matches.iter()).chain(self.selected.iter()) {
            v.push(r.start);
            v.push(r.end);
        }
        v.sort_unstable();
        v.dedup();
        v
    }
}

pub fn layout_job(text: &str, font: FontId, overlays: &Overlays) -> LayoutJob {
    let mut job = LayoutJob::default();
    let cuts = overlays.boundaries();
    for (range, tok) in tokenize(text) {
        // Partir el fragmento donde cambian las marcas de fondo.
        let mut start = range.start;
        let inner: Vec<usize> = cuts
            .iter()
            .copied()
            .filter(|&c| c > range.start && c < range.end && text.is_char_boundary(c))
            .collect();
        for end in inner.into_iter().chain(std::iter::once(range.end)) {
            let (bg, wavy) = overlays.background_at(start);
            let mut fmt = TextFormat {
                font_id: font.clone(),
                color: color(tok),
                background: bg,
                italics: tok == Tok::Comment,
                ..Default::default()
            };
            if wavy {
                fmt.underline = Stroke::new(1.5, c().error);
            }
            job.append(&text[start..end], 0.0, fmt);
            start = end;
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_whole_text() {
        let src = "<?xml version='1.0'?>\n<!DOCTYPE a [<!ENTITY e 'x'>]>\n<a x=\"1\" y='2'><!-- c --><b/>t &amp; u<![CDATA[<z>]]></a>";
        let toks = tokenize(src);
        let total: usize = toks.iter().map(|(r, _)| r.len()).sum();
        assert_eq!(total, src.len());
        assert!(toks.iter().any(|(r, t)| *t == Tok::Attr && &src[r.clone()] == "x"));
        assert!(toks.iter().any(|(r, t)| *t == Tok::Entity && &src[r.clone()] == "&amp;"));
        assert!(toks.iter().any(|(r, t)| *t == Tok::Element && &src[r.clone()] == "b"));
    }
}
