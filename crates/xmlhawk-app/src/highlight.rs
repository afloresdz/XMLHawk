//! Resaltado de sintaxis XML para la vista de texto.

use crate::theme::*;
use eframe::egui::{Color32, FontId, Stroke, TextFormat};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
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

const TOKS: [Tok; 9] = [Tok::Punct, Tok::Element, Tok::Attr, Tok::Value, Tok::Text, Tok::Comment, Tok::Pi, Tok::CData, Tok::Entity];

/// Marcas de fondo posibles: ninguna, error de formato, error de validación,
/// resultado de XPath y selección.
const MARKS: u8 = 5;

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
    /// Tramos con la misma marca de fondo, en orden: (inicio, marca), con la
    /// marca como en [`MARKS`]. El primero empieza en 0. Se calculan con un
    /// barrido de los límites de las marcas, sin comparar cada trozo de texto
    /// con todas ellas (con miles de resultados de XPath, eso era cuadrático).
    fn segments(&self) -> Vec<(usize, u8)> {
        let mut ev: Vec<(usize, usize, i32)> = Vec::new();
        let mut push = |r: &Range<usize>, cat: usize| {
            if r.start < r.end {
                ev.push((r.start, cat, 1));
                ev.push((r.end, cat, -1));
            }
        };
        self.error.iter().for_each(|r| push(r, 0));
        self.invalid.iter().for_each(|r| push(r, 1));
        self.matches.iter().for_each(|r| push(r, 2));
        self.selected.iter().for_each(|r| push(r, 3));
        ev.sort_unstable_by_key(|e| e.0);
        // Prioridad: error de formato, error de validación, resultado de XPath, selección.
        let mark = |a: &[i32; 4]| a.iter().position(|&n| n > 0).map_or(0, |k| k as u8 + 1);
        let mut active = [0i32; 4];
        let mut out = vec![(0usize, 0u8)];
        let mut i = 0;
        while i < ev.len() {
            let p = ev[i].0;
            while i < ev.len() && ev[i].0 == p {
                active[ev[i].1] += ev[i].2;
                i += 1;
            }
            let m = mark(&active);
            match out.last_mut() {
                Some(last) if last.0 == p => *last = (p, m),
                _ => out.push((p, m)),
            }
        }
        out
    }
}

/// Tramo coloreado: bytes `start..end` del texto con el estilo `style` (índice
/// en [`Highlighted::styles`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub style: u8,
}

/// Texto coloreado, en forma compacta: un `TextFormat` de egui ocupa unos 100
/// bytes y un archivo de varios megas tiene cientos de miles de tramos; así
/// ocupan 12 bytes cada uno y los formatos se comparten.
#[derive(Default)]
pub struct Highlighted {
    pub spans: Vec<Span>,
    pub styles: Vec<TextFormat>,
}

/// Colorea `text`: sintaxis XML y marcas de fondo.
pub fn highlight(text: &str, font: FontId, overlays: &Overlays) -> Highlighted {
    debug_assert!(text.len() <= u32::MAX as usize);
    let styles: Vec<TextFormat> = TOKS
        .iter()
        .flat_map(|&tok| {
            let font = font.clone();
            (0..MARKS).map(move |mark| {
                let (background, wavy) = match mark {
                    1 => (c().bg_error, true),
                    2 => (c().bg_invalid, true),
                    3 => (c().bg_match, false),
                    4 => (c().bg_selected, false),
                    _ => (Color32::TRANSPARENT, false),
                };
                TextFormat {
                    font_id: font.clone(),
                    color: color(tok),
                    background,
                    italics: tok == Tok::Comment,
                    underline: if wavy { Stroke::new(1.5, c().error) } else { Stroke::NONE },
                    ..Default::default()
                }
            })
        })
        .collect();
    let segs = overlays.segments();
    let tokens = tokenize(text);
    let mut spans: Vec<Span> = Vec::with_capacity(tokens.len() + segs.len());
    let mut si = 0;
    for (range, tok) in tokens {
        // Partir el fragmento donde cambian las marcas de fondo.
        let mut start = range.start;
        while start < range.end {
            while si + 1 < segs.len() && segs[si + 1].0 <= start {
                si += 1;
            }
            let mut end = range.end;
            let mut k = si + 1;
            while k < segs.len() && segs[k].0 < range.end {
                if segs[k].0 > start && text.is_char_boundary(segs[k].0) {
                    end = segs[k].0;
                    break;
                }
                k += 1;
            }
            let style = tok as u8 * MARKS + segs[si].1;
            match spans.last_mut() {
                Some(last) if last.style == style && last.end as usize == start => last.end = end as u32,
                _ => spans.push(Span { start: start as u32, end: end as u32, style }),
            }
            start = end;
        }
    }
    Highlighted { spans, styles }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlight_covers_text_and_splits_marks() {
        let src = "<a x=\"1\">texto</a>";
        let overlays = Overlays { matches: std::iter::once(9..14).collect(), ..Default::default() };
        let h = highlight(src, FontId::monospace(13.0), &overlays);
        assert_eq!(h.spans.first().unwrap().start, 0);
        assert_eq!(h.spans.last().unwrap().end as usize, src.len());
        assert!(h.spans.windows(2).all(|w| w[0].end == w[1].start));
        // "texto" lleva la marca de resultado de XPath (3).
        let t = h.spans.iter().find(|s| s.start == 9).unwrap();
        assert_eq!((t.end, t.style), (14, Tok::Text as u8 * MARKS + 3));
        assert_eq!(h.styles.len(), TOKS.len() * MARKS as usize);
    }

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
