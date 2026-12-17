//! Ediciones como parches de texto.
//!
//! Cada operación de las vistas gráficas se traduce en uno o varios
//! reemplazos sobre rangos del texto fuente. El resto del documento
//! (sangrías, comentarios, comillas) queda exactamente igual.

use crate::doc::{Document, NodeId, NodeKind};
use std::ops::Range;

/// Reemplazo de un rango del texto por otro texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub range: Range<usize>,
    pub text: String,
}

impl Patch {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Patch { range, text: text.into() }
    }
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Patch { range: at..at, text: text.into() }
    }
}

/// Aplica parches (en cualquier orden) al texto. Devuelve la posición del
/// primer cambio, útil para colocar el cursor.
pub fn apply(source: &mut String, mut patches: Vec<Patch>) -> Option<usize> {
    patches.sort_by_key(|p| std::cmp::Reverse(p.range.start));
    let first = patches.last().map(|p| p.range.start);
    for p in patches {
        source.replace_range(p.range, &p.text);
    }
    first
}

/// Escapa texto para contenido de elemento.
pub fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace("]]>", "]]&gt;")
}

/// Escapa texto para el valor de un atributo delimitado por `quote`.
pub fn escape_attr(s: &str, quote: char) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' if quote == '"' => out.push_str("&quot;"),
            '\'' if quote == '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(c),
        }
    }
    out
}

/// Comprueba que un nombre XML es válido (versión simplificada).
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    let mut colons = 0;
    for c in chars {
        if c == ':' {
            colons += 1;
        } else if !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')) {
            return false;
        }
    }
    colons <= 1 && !name.ends_with(':')
}

/// Cambia el valor de un atributo.
pub fn set_attribute_value(source: &str, doc: &Document, el: NodeId, attr: usize, value: &str) -> Patch {
    let a = &doc.node(el).attributes[attr];
    let quote = source[..a.value_range.start].chars().last().unwrap_or('"');
    Patch::new(a.value_range.clone(), escape_attr(value, quote))
}

/// Renombra un atributo.
pub fn rename_attribute(doc: &Document, el: NodeId, attr: usize, name: &str) -> Patch {
    let a = &doc.node(el).attributes[attr];
    Patch::new(a.name_range.clone(), name)
}

/// Cambia el texto de un nodo de texto, comentario o instrucción de procesamiento.
pub fn set_node_text(doc: &Document, id: NodeId, value: &str) -> Option<Patch> {
    let n = doc.node(id);
    match n.kind {
        NodeKind::Text => Some(Patch::new(n.range.clone(), escape_text(value))),
        NodeKind::Comment => {
            let clean = value.replace("--", "- -");
            Some(Patch::new(n.range.start + 4..n.range.end - 3, clean))
        }
        NodeKind::Pi => {
            let target_end = n.range.start + 2 + n.name.local.len();
            let clean = value.trim_start().replace("?>", "? >");
            Some(Patch::new(target_end..n.range.end - 2, format!(" {clean}")))
        }
        _ => None,
    }
}

/// Cambia el contenido de texto de un elemento simple (que solo tiene texto).
pub fn set_element_text(doc: &Document, el: NodeId, value: &str) -> Option<Patch> {
    if !doc.is_simple_element(el) {
        return None;
    }
    let n = doc.node(el);
    let escaped = escape_text(value);
    if n.self_closing {
        // <a/>  ->  <a>valor</a>
        let slash = n.start_tag_end - 2;
        Some(Patch::new(slash..n.start_tag_end, format!(">{escaped}</{}>", n.name.display())))
    } else if n.children.is_empty() {
        Some(Patch::insert(n.start_tag_end, escaped))
    } else {
        let first = doc.node(n.children[0]).range.start;
        let last = doc.node(*n.children.last().unwrap()).range.end;
        Some(Patch::new(first..last, escaped))
    }
}

/// Rango del nombre en la etiqueta de cierre de un elemento (si la tiene).
fn end_tag_name_range(source: &str, doc: &Document, el: NodeId) -> Option<Range<usize>> {
    let n = doc.node(el);
    if n.self_closing {
        return None;
    }
    let slice = &source[n.range.clone()];
    let lt = slice.rfind("</")?;
    let start = n.range.start + lt + 2;
    let len = source[start..n.range.end]
        .find(|c: char| c.is_whitespace() || c == '>')
        .unwrap_or(0);
    Some(start..start + len)
}

/// Renombra un elemento (etiqueta de apertura y de cierre).
pub fn rename_element(source: &str, doc: &Document, el: NodeId, name: &str) -> Vec<Patch> {
    let n = doc.node(el);
    let start = n.range.start + 1;
    let old_len = n.name.display().len();
    let mut patches = vec![Patch::new(start..start + old_len, name)];
    if let Some(r) = end_tag_name_range(source, doc, el) {
        patches.push(Patch::new(r, name));
    }
    patches
}

/// Sangría (espacios al principio de la línea) del nodo.
pub fn indent_of(source: &str, pos: usize) -> String {
    let line_start = source[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
    source[line_start..pos].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

/// Unidad de sangría del documento: se deduce del primer hijo sangrado.
pub fn indent_unit(source: &str, doc: &Document) -> String {
    for n in &doc.nodes {
        if n.is_element() {
            if let Some(p) = n.parent.filter(|&p| doc.node(p).is_element()) {
                let ci = indent_of(source, n.range.start);
                let pi = indent_of(source, doc.node(p).range.start);
                if ci.len() > pi.len() && ci.starts_with(&pi) {
                    return ci[pi.len()..].to_string();
                }
            }
        }
    }
    "  ".to_string()
}

/// Borra un nodo (y la línea que ocupaba si queda vacía).
pub fn delete_node(source: &str, doc: &Document, id: NodeId) -> Patch {
    let r = doc.node(id).range.clone();
    let line_start = source[..r.start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let before = &source[line_start..r.start];
    let after_end = source[r.end..].find('\n').map(|i| r.end + i).unwrap_or(source.len());
    let after = &source[r.end..after_end];
    if before.trim().is_empty() && after.trim().is_empty() && line_start > 0 {
        // Quitar la línea entera, incluido el salto anterior.
        Patch::new(line_start - 1..after_end, "")
    } else {
        Patch::new(r, "")
    }
}

/// Borra un atributo junto con el espacio que lo precede.
pub fn delete_attribute(source: &str, doc: &Document, el: NodeId, attr: usize) -> Patch {
    let r = doc.node(el).attributes[attr].range.clone();
    let ws_start = source[..r.start].trim_end().len();
    Patch::new(ws_start..r.end, "")
}

/// Añade un atributo al final de la etiqueta de apertura.
pub fn add_attribute(doc: &Document, el: NodeId, name: &str, value: &str) -> Patch {
    let n = doc.node(el);
    let pos = n
        .attributes
        .iter()
        .map(|a| a.range.end)
        .chain(n.ns_decls.iter().map(|d| d.range.end))
        .max()
        .unwrap_or(n.range.start + 1 + n.name.display().len());
    Patch::insert(pos, format!(" {name}=\"{}\"", escape_attr(value, '"')))
}

/// Prefija cada línea del fragmento, salvo la primera, con `indent`.
fn indent_lines(snippet: &str, indent: &str) -> String {
    snippet.lines().enumerate().map(|(i, l)| if i == 0 { l.to_string() } else { format!("{indent}{l}") }).collect::<Vec<_>>().join("\n")
}

/// Añade un elemento hijo vacío al final del contenido.
pub fn add_child_element(source: &str, doc: &Document, el: NodeId, name: &str) -> Patch {
    add_child_snippet(source, doc, el, &format!("<{name}/>"))
}

/// Añade un fragmento XML (quizá de varias líneas, con sangría relativa) como
/// último hijo de un elemento.
pub fn add_child_snippet(source: &str, doc: &Document, el: NodeId, snippet: &str) -> Patch {
    let n = doc.node(el);
    let indent = indent_of(source, n.range.start);
    let child_indent = format!("{indent}{}", indent_unit(source, doc));
    let body = indent_lines(snippet, &child_indent);
    if n.self_closing {
        let slash = source[..n.start_tag_end - 2].trim_end().len();
        return Patch::new(slash..n.start_tag_end, format!(">\n{child_indent}{body}\n{indent}</{}>", n.name.display()));
    }
    let end_tag_start = end_tag_name_range(source, doc, el).map(|r| r.start - 2).unwrap_or(n.range.end);
    if doc.is_simple_element(el) && !doc.simple_text(el).trim().is_empty() {
        // Contenido mixto: insertar sin saltos de línea.
        let inline: String = snippet.lines().map(str::trim).collect();
        return Patch::insert(end_tag_start, inline);
    }
    let content_end = source[..end_tag_start].trim_end().len().max(n.start_tag_end);
    Patch::insert(content_end, format!("\n{child_indent}{body}")).with_trailing_newline(source, end_tag_start, &indent, content_end)
}

impl Patch {
    /// Si la etiqueta de cierre quedaba en la misma línea, la pasa a la siguiente.
    fn with_trailing_newline(mut self, source: &str, end_tag_start: usize, indent: &str, content_end: usize) -> Self {
        if !source[content_end..end_tag_start].contains('\n') {
            self.range = content_end..end_tag_start;
            self.text.push('\n');
            self.text.push_str(indent);
        }
        self
    }
}

/// Inserta un fragmento justo antes de un nodo, en su propia línea.
pub fn insert_before_snippet(source: &str, doc: &Document, id: NodeId, snippet: &str) -> Patch {
    let n = doc.node(id);
    let line_start = source[..n.range.start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    if source[line_start..n.range.start].trim().is_empty() {
        let indent = indent_of(source, n.range.start);
        Patch::insert(n.range.start, format!("{}\n{indent}", indent_lines(snippet, &indent)))
    } else {
        let inline: String = snippet.lines().map(str::trim).collect();
        Patch::insert(n.range.start, inline)
    }
}

/// Inserta un elemento hermano vacío justo después del nodo.
pub fn add_sibling_after(source: &str, doc: &Document, id: NodeId, name: &str) -> Patch {
    add_sibling_snippet_after(source, doc, id, &format!("<{name}/>"))
}

/// Inserta un fragmento justo después de un nodo, en una línea nueva.
pub fn add_sibling_snippet_after(source: &str, doc: &Document, id: NodeId, snippet: &str) -> Patch {
    let n = doc.node(id);
    let indent = indent_of(source, n.range.start);
    Patch::insert(n.range.end, format!("\n{indent}{}", indent_lines(snippet, &indent)))
}

/// Duplica un nodo justo después de sí mismo (útil para añadir filas a una tabla).
pub fn duplicate_node(source: &str, doc: &Document, id: NodeId) -> Patch {
    let n = doc.node(id);
    let indent = indent_of(source, n.range.start);
    Patch::insert(n.range.end, format!("\n{indent}{}", &source[n.range.clone()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, f: impl Fn(&str, &Document) -> Vec<Patch>) -> String {
        let doc = Document::parse(src).unwrap();
        let mut s = src.to_string();
        let patches = f(src, &doc);
        apply(&mut s, patches);
        Document::parse(&s).expect("el resultado debe seguir bien formado");
        s
    }

    #[test]
    fn edits_attribute_preserving_quotes() {
        let out = run("<a x='1'/>", |s, d| vec![set_attribute_value(s, d, d.root_element().unwrap(), 0, "it's <b>")]);
        assert_eq!(out, "<a x='it&apos;s &lt;b>'/>");
    }

    #[test]
    fn sets_text_of_empty_element() {
        let out = run("<a><b/></a>", |_, d| {
            let b = d.element_children(d.root_element().unwrap()).next().unwrap();
            vec![set_element_text(d, b, "x & y").unwrap()]
        });
        assert_eq!(out, "<a><b>x &amp; y</b></a>");
    }

    #[test]
    fn renames_both_tags() {
        let out = run("<a>\n  <b>t</b >\n</a>", |s, d| {
            let b = d.element_children(d.root_element().unwrap()).next().unwrap();
            rename_element(s, d, b, "nuevo")
        });
        assert_eq!(out, "<a>\n  <nuevo>t</nuevo >\n</a>");
    }

    #[test]
    fn adds_child_with_indentation() {
        let out = run("<a>\n    <b/>\n</a>", |s, d| vec![add_child_element(s, d, d.root_element().unwrap(), "c")]);
        assert_eq!(out, "<a>\n    <b/>\n    <c/>\n</a>");
        let out = run("<r>\n  <a/>\n</r>", |s, d| {
            let a = d.element_children(d.root_element().unwrap()).next().unwrap();
            vec![add_child_element(s, d, a, "c")]
        });
        assert_eq!(out, "<r>\n  <a>\n    <c/>\n  </a>\n</r>");
    }

    #[test]
    fn inserts_multiline_snippets() {
        let snippet = "<libro isbn=\"\">\n  <titulo/>\n</libro>";
        let out = run("<c>\n  <x/>\n</c>", |s, d| vec![add_child_snippet(s, d, d.root_element().unwrap(), snippet)]);
        assert_eq!(out, "<c>\n  <x/>\n  <libro isbn=\"\">\n    <titulo/>\n  </libro>\n</c>");
        let out = run("<c>\n  <x/>\n</c>", |s, d| {
            let x = d.element_children(d.root_element().unwrap()).next().unwrap();
            vec![insert_before_snippet(s, d, x, snippet)]
        });
        assert_eq!(out, "<c>\n  <libro isbn=\"\">\n    <titulo/>\n  </libro>\n  <x/>\n</c>");
    }

    #[test]
    fn deletes_whole_line() {
        let out = run("<a>\n  <b/>\n  <c/>\n</a>", |s, d| {
            let b = d.element_children(d.root_element().unwrap()).next().unwrap();
            vec![delete_node(s, d, b)]
        });
        assert_eq!(out, "<a>\n  <c/>\n</a>");
    }

    #[test]
    fn adds_and_deletes_attribute() {
        let out = run("<a x=\"1\"/>", |_, d| vec![add_attribute(d, d.root_element().unwrap(), "y", "2")]);
        assert_eq!(out, "<a x=\"1\" y=\"2\"/>");
        let out = run(&out, |s, d| vec![delete_attribute(s, d, d.root_element().unwrap(), 0)]);
        assert_eq!(out, "<a y=\"2\"/>");
    }
}
