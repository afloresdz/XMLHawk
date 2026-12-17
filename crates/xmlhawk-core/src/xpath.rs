//! Evaluación de XPath 3.1 con el motor `xee`.
//!
//! El documento se copia a un árbol `xot` (el que usa `xee`) guardando la
//! correspondencia entre nodos, para poder señalar los resultados en las
//! vistas gráficas y en el texto.

use crate::i18n::l;
use crate::tr;
use crate::doc::{Document, NodeId, NodeKind, ROOT};
use std::collections::HashMap;
use xee_xpath::context::StaticContextBuilder;
use xee_xpath::{Documents, Item, Queries, Query};

/// Un elemento del resultado de una expresión XPath.
#[derive(Clone, Debug)]
pub enum XPathItem {
    /// Un nodo del documento.
    Node(NodeId),
    /// Un atributo: elemento e índice del atributo.
    Attribute(NodeId, usize),
    /// Un valor atómico (cadena, número, fecha…), ya convertido en texto,
    /// con el nombre de su tipo (`xs:double`, `xs:string`…).
    Value { text: String, type_name: String },
}

#[derive(Clone, Debug)]
pub struct XPathOutcome {
    pub items: Vec<XPathItem>,
    /// Espacio de nombres por defecto aplicado a los nombres sin prefijo, si lo hay.
    pub default_namespace: Option<String>,
}

pub fn evaluate(doc: &Document, expr: &str) -> Result<XPathOutcome, String> {
    let mut documents = Documents::new();
    let mut map: HashMap<xot::Node, NodeId> = HashMap::new();
    let root = {
        let xot = documents.xot_mut();
        let root = xot.new_document();
        map.insert(root, ROOT);
        for &c in &doc.node(ROOT).children {
            copy(xot, doc, c, root, &mut map).map_err(|e| e.to_string())?;
        }
        root
    };
    let handle = documents
        .documents()
        .borrow_mut()
        .add_root(None, root)
        .map_err(|e| e.to_string())?;

    // Prefijos declarados en el elemento raíz, disponibles en la expresión.
    let namespaces: Vec<(String, String)> = doc
        .root_element()
        .map(|r| doc.in_scope_namespaces(r))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(p, u)| p.map(|p| (p, u)))
        .collect();
    let default_ns: Option<String> = doc.root_element().and_then(|r| {
        doc.in_scope_namespaces(r).into_iter().find(|(p, _)| p.is_none()).map(|(_, u)| u)
    });
    let mut builder = StaticContextBuilder::default();
    for (p, u) in &namespaces {
        builder.add_namespace(p, u);
    }
    if let Some(u) = default_ns.as_deref().filter(|u| !u.is_empty()) {
        builder.default_element_namespace(u);
    }
    let queries = Queries::new(builder);
    let query = queries.sequence(expr).map_err(|e| describe(&e, expr))?;
    let seq = query.execute(&mut documents, handle).map_err(|e| describe(&e, expr))?;

    let xot = documents.xot();
    let mut items = Vec::new();
    for item in seq.iter() {
        match item {
            Item::Node(n) => {
                if let Some(&id) = map.get(&n) {
                    items.push(XPathItem::Node(id));
                } else if let xot::Value::Attribute(a) = xot.value(n) {
                    let parent = xot.parent(n).and_then(|p| map.get(&p).copied());
                    let (local, ns) = xot.name_ns_str(a.name());
                    let found = parent.and_then(|el| {
                        doc.node(el)
                            .attributes
                            .iter()
                            .position(|at| at.name.local == local && at.name.ns.as_deref().unwrap_or("") == ns)
                            .map(|i| (el, i))
                    });
                    match found {
                        Some((el, i)) => items.push(XPathItem::Attribute(el, i)),
                        None => items.push(XPathItem::Value { text: a.value().to_string(), type_name: l("atributo", "attribute").into() }),
                    }
                } else {
                    let s = item.string_value(xot).unwrap_or_default();
                    items.push(XPathItem::Value { text: s, type_name: l("nodo", "node").into() });
                }
            }
            Item::Atomic(ref a) => {
                let text = item.string_value(xot).unwrap_or_default();
                let shown = format!("{a}");
                let ty = shown.split(' ').next().unwrap_or("");
                items.push(XPathItem::Value { text, type_name: type_name(ty) });
            }
            Item::Function(_) => {
                items.push(XPathItem::Value { text: l("(función)", "(function)").into(), type_name: l("función", "function").into() })
            }
        }
    }
    Ok(XPathOutcome { items, default_namespace: default_ns.filter(|u| !u.is_empty()) })
}

/// `Double` -> `xs:double`, `DateTime` -> `xs:dateTime`.
fn type_name(debug: &str) -> String {
    let mut chars = debug.chars();
    match chars.next() {
        Some(c) => format!("xs:{}{}", c.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

fn describe(e: &xee_xpath::error::Error, expr: &str) -> String {
    let code = format!("{:?}", e.error);
    let code = code.split(['(', ' ']).next().unwrap_or("").to_string();
    let mut msg = format!("{code}: {}", e.error.message());
    if let Some(span) = e.span {
        let r = span.range();
        if r.start < expr.len() {
            let end = r.end.min(expr.len()).max(r.start);
            msg.push_str(&tr!(" — en «{}» (posición {})", " — at “{}” (position {})", &expr[r.start..end], r.start + 1));
        }
    }
    msg
}

fn copy(
    xot: &mut xot::Xot,
    doc: &Document,
    id: NodeId,
    parent: xot::Node,
    map: &mut HashMap<xot::Node, NodeId>,
) -> Result<(), xot::Error> {
    let n = doc.node(id);
    let new = match n.kind {
        NodeKind::Element => {
            let ns = xot.add_namespace(n.name.ns.as_deref().unwrap_or(""));
            let name = xot.add_name_ns(&n.name.local, ns);
            let el = xot.new_element(name);
            for d in &n.ns_decls {
                let prefix = match &d.prefix {
                    Some(p) => xot.add_prefix(p),
                    None => xot.empty_prefix(),
                };
                let uri = xot.add_namespace(&d.uri);
                xot.namespaces_mut(el).insert(prefix, uri);
            }
            for a in &n.attributes {
                let ns = xot.add_namespace(a.name.ns.as_deref().unwrap_or(""));
                let name = xot.add_name_ns(&a.name.local, ns);
                xot.attributes_mut(el).insert(name, a.value.clone());
            }
            el
        }
        NodeKind::Text => xot.new_text(&n.text),
        NodeKind::Comment => xot.new_comment(&n.text),
        NodeKind::Pi => {
            let target = xot.add_name(&n.name.local);
            let data = if n.text.is_empty() { None } else { Some(n.text.as_str()) };
            xot.new_processing_instruction(target, data)
        }
        NodeKind::Root => return Ok(()),
    };
    xot.append(parent, new)?;
    map.insert(new, id);
    for &c in &n.children {
        copy(xot, doc, c, new, map)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_nodes_attributes_and_values() {
        let src = r#"<lib xmlns="urn:lib" xmlns:x="urn:x"><libro id="a"><t>Uno</t></libro><libro id="b"><t>Dos</t><x:n>3</x:n></libro></lib>"#;
        let doc = Document::parse(src).unwrap();
        let out = evaluate(&doc, "//libro").unwrap();
        assert_eq!(out.items.len(), 2);
        assert_eq!(out.default_namespace.as_deref(), Some("urn:lib"));
        let out = evaluate(&doc, "//libro/@id").unwrap();
        assert!(matches!(out.items[1], XPathItem::Attribute(_, 0)));
        let out = evaluate(&doc, "count(//t) + sum(//x:n)").unwrap();
        match &out.items[0] {
            XPathItem::Value { text, type_name } => {
                assert_eq!(text, "5");
                assert_eq!(type_name, "xs:double");
            }
            other => panic!("{other:?}"),
        }
        let out = evaluate(&doc, "string-join(//t, ', ')").unwrap();
        match &out.items[0] {
            XPathItem::Value { text, .. } => assert_eq!(text, "Uno, Dos"),
            other => panic!("{other:?}"),
        }
        assert!(evaluate(&doc, "//libro[").is_err());
    }
}
