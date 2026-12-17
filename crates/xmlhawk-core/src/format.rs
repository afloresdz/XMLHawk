//! Formateo con sangría ("pretty print").
//!
//! Reconstruye solo los saltos de línea y la sangría entre elementos. Las
//! etiquetas, los atributos, los comentarios y el contenido mixto se copian
//! tal cual del texto original, de modo que no se pierde nada.

use crate::doc::{Document, NodeId, NodeKind, ROOT};

pub fn pretty_print(source: &str, doc: &Document, indent: &str) -> String {
    let mut out = String::with_capacity(source.len() + source.len() / 4);
    let mut prev_end = 0;
    for &c in &doc.node(ROOT).children {
        let n = doc.node(c);
        let between = source[prev_end..n.range.start].trim();
        if !between.is_empty() {
            out.push_str(between);
            out.push('\n');
        }
        match n.kind {
            NodeKind::Element => write_element(source, doc, c, 0, indent, &mut out),
            NodeKind::Text => {}
            _ => {
                out.push_str(source[n.range.clone()].trim());
                out.push('\n');
            }
        }
        prev_end = n.range.end;
    }
    let tail = source[prev_end..].trim();
    if !tail.is_empty() {
        out.push_str(tail);
        out.push('\n');
    }
    out
}

fn preserves_space(doc: &Document, id: NodeId) -> bool {
    doc.node(id)
        .attributes
        .iter()
        .any(|a| a.name.local == "space" && a.name.prefix.as_deref() == Some("xml") && a.value == "preserve")
}

fn write_element(source: &str, doc: &Document, id: NodeId, depth: usize, indent: &str, out: &mut String) {
    let n = doc.node(id);
    let pad = indent.repeat(depth);
    out.push_str(&pad);
    let has_text = n
        .children
        .iter()
        .any(|&c| doc.node(c).kind == NodeKind::Text && !doc.node(c).is_whitespace());
    if n.self_closing || n.children.is_empty() || has_text || preserves_space(doc, id) {
        out.push_str(&source[n.range.clone()]);
        out.push('\n');
        return;
    }
    let slice = &source[n.range.clone()];
    let end_tag_start = n.range.start + slice.rfind("</").unwrap_or(slice.len());
    out.push_str(&source[n.range.start..n.start_tag_end]);
    let significant: Vec<NodeId> = doc.significant_children(id).collect();
    if significant.is_empty() {
        out.push_str(&source[end_tag_start..n.range.end]);
        out.push('\n');
        return;
    }
    out.push('\n');
    for c in significant {
        let cn = doc.node(c);
        if cn.is_element() {
            write_element(source, doc, c, depth + 1, indent, out);
        } else {
            out.push_str(&pad);
            out.push_str(indent);
            out.push_str(source[cn.range.clone()].trim());
            out.push('\n');
        }
    }
    out.push_str(&pad);
    out.push_str(&source[end_tag_start..n.range.end]);
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indents_and_keeps_mixed_content() {
        let src = "<?xml version=\"1.0\"?><!-- c --><a x='1'><b>t <i>x</i></b><c/><!--k--><d>\n</d></a>";
        let doc = Document::parse(src).unwrap();
        let out = pretty_print(src, &doc, "  ");
        assert_eq!(
            out,
            "<?xml version=\"1.0\"?>\n<!-- c -->\n<a x='1'>\n  <b>t <i>x</i></b>\n  <c/>\n  <!--k-->\n  <d></d>\n</a>\n"
        );
        Document::parse(&out).unwrap();
    }
}
