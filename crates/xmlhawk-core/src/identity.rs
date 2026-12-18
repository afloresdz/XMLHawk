//! Restricciones de identidad de XSD: `xs:unique`, `xs:key` y `xs:keyref`.
//!
//! Cada restricción tiene un `selector` (qué elementos, a partir del elemento
//! que la declara) y uno o varios `field` (qué valores forman la clave de cada
//! elemento seleccionado). Ambos usan un subconjunto de XPath:
//!
//! ```text
//! Selector ::= Ruta ( '|' Ruta )*
//! Ruta     ::= ('.//')? Paso ( '/' Paso )*
//! Paso     ::= '.' | NombreOComodín         (en el último paso de un field, también '@' NombreOComodín)
//! ```
//!
//! Los valores se comparan como texto con los espacios normalizados.

use crate::doc::{Document, NodeId, NodeKind};
use crate::i18n::q;
use crate::tr;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    Unique,
    Key,
    KeyRef,
}

impl ConstraintKind {
    pub fn keyword(self) -> &'static str {
        match self {
            ConstraintKind::Unique => "unique",
            ConstraintKind::Key => "key",
            ConstraintKind::KeyRef => "keyref",
        }
    }
}

/// Prueba de nombre de un paso: `*`, `p:*` o un nombre (con su espacio de nombres).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameTest {
    Any,
    AnyIn(Option<String>),
    Name(Option<String>, String),
}

impl NameTest {
    fn matches(&self, ns: Option<&str>, local: &str) -> bool {
        match self {
            NameTest::Any => true,
            NameTest::AnyIn(n) => n.as_deref() == ns,
            NameTest::Name(n, l) => n.as_deref() == ns && l == local,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// `.`
    SelfNode,
    Child(NameTest),
    Attribute(NameTest),
}

/// Una alternativa de la expresión: `.//` opcional y una lista de pasos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathAlt {
    pub descendants: bool,
    pub steps: Vec<Step>,
}

/// Expresión de `selector` o `field`: alternativas separadas por `|`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdPath {
    pub alts: Vec<PathAlt>,
}

/// Lo que selecciona una expresión.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Element(NodeId),
    /// Atributo `index` del elemento.
    Attribute(NodeId, usize),
}

/// Analiza una expresión. `resolve` da el espacio de nombres de un prefijo.
/// Con `field`, el último paso puede ser un atributo.
pub fn parse_path(text: &str, field: bool, resolve: &dyn Fn(&str) -> Option<String>) -> Result<IdPath, String> {
    let mut path = IdPath::default();
    for alt in text.split('|') {
        let mut s: String = alt.chars().filter(|c| !c.is_whitespace()).collect();
        if s.is_empty() {
            return Err(tr!("Expresión vacía en «{text}»", "Empty expression in “{text}”"));
        }
        let mut descendants = false;
        if let Some(rest) = s.strip_prefix(".//") {
            descendants = true;
            s = rest.to_string();
        }
        if s.starts_with('/') {
            return Err(tr!("«{text}»: las rutas deben ser relativas (empezar por un nombre, «.» o «.//»)", "“{text}”: paths must be relative (start with a name, “.” or “.//”)"));
        }
        let parts: Vec<&str> = s.split('/').collect();
        let mut steps = Vec::new();
        for (i, raw) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            if raw.is_empty() {
                return Err(tr!("«{text}»: «//» solo se admite al principio, como «.//»", "“{text}”: “//” is only allowed at the start, as “.//”"));
            }
            let step = if *raw == "." {
                Step::SelfNode
            } else if let Some(a) = raw.strip_prefix('@').or_else(|| raw.strip_prefix("attribute::")) {
                if !field || !last {
                    return Err(tr!("«{text}»: un atributo solo puede ir en el último paso de un field", "“{text}”: an attribute can only be the last step of a field"));
                }
                Step::Attribute(name_test(a, text, resolve)?)
            } else {
                let n = raw.strip_prefix("child::").unwrap_or(raw);
                Step::Child(name_test(n, text, resolve)?)
            };
            steps.push(step);
        }
        path.alts.push(PathAlt { descendants, steps });
    }
    Ok(path)
}

fn name_test(s: &str, text: &str, resolve: &dyn Fn(&str) -> Option<String>) -> Result<NameTest, String> {
    if s == "*" {
        return Ok(NameTest::Any);
    }
    let valid = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')) && !n.starts_with(['-', '.']);
    match s.split_once(':') {
        Some((p, l)) => {
            let ns = resolve(p).ok_or_else(|| tr!("«{text}»: el prefijo «{p}» no está declarado", "“{text}”: the prefix “{p}” is not declared"))?;
            if l == "*" {
                Ok(NameTest::AnyIn(Some(ns)))
            } else if valid(l) {
                Ok(NameTest::Name(Some(ns), l.to_string()))
            } else {
                Err(tr!("«{text}»: nombre no válido «{s}»", "“{text}”: invalid name “{s}”"))
            }
        }
        // Sin prefijo: sin espacio de nombres (XPath 1.0), también en los atributos.
        None if valid(s) => Ok(NameTest::Name(None, s.to_string())),
        None => Err(tr!("«{text}»: nombre no válido «{s}»", "“{text}”: invalid name “{s}”")),
    }
}

/// Evalúa la expresión a partir del elemento `ctx`, en orden del documento.
pub fn select(doc: &Document, ctx: NodeId, path: &IdPath) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    for alt in &path.alts {
        let mut cur: Vec<NodeId> = if alt.descendants { descendants_or_self(doc, ctx) } else { vec![ctx] };
        let mut attrs: Vec<Target> = Vec::new();
        for (i, step) in alt.steps.iter().enumerate() {
            let last = i + 1 == alt.steps.len();
            match step {
                Step::SelfNode => {}
                Step::Child(t) => {
                    let mut next = Vec::new();
                    for &c in &cur {
                        for k in doc.element_children(c) {
                            let n = doc.node(k);
                            if t.matches(n.name.ns.as_deref(), &n.name.local) {
                                next.push(k);
                            }
                        }
                    }
                    cur = next;
                }
                Step::Attribute(t) if last => {
                    for &c in &cur {
                        for (ai, a) in doc.node(c).attributes.iter().enumerate() {
                            if t.matches(a.name.ns.as_deref(), &a.name.local) {
                                attrs.push(Target::Attribute(c, ai));
                            }
                        }
                    }
                    cur.clear();
                }
                Step::Attribute(_) => cur.clear(),
            }
        }
        out.extend(cur.into_iter().map(Target::Element));
        out.extend(attrs);
    }
    // Sin repetidos y en orden del documento (las alternativas pueden solaparse).
    let mut seen = HashSet::new();
    out.retain(|t| seen.insert(*t));
    out.sort_by_key(|t| match t {
        Target::Element(n) => (*n, 0),
        Target::Attribute(n, a) => (*n, a + 1),
    });
    out
}

fn descendants_or_self(doc: &Document, id: NodeId) -> Vec<NodeId> {
    let mut out = vec![id];
    let mut i = 0;
    while i < out.len() {
        let kids: Vec<NodeId> = doc.element_children(out[i]).collect();
        out.extend(kids);
        i += 1;
    }
    out.sort_unstable();
    out
}

/// Restricción de identidad declarada en un elemento.
#[derive(Clone, Debug)]
pub struct IdentityConstraint {
    pub kind: ConstraintKind,
    pub name: String,
    /// Espacio de nombres del esquema que la declara.
    pub ns: Option<String>,
    /// Para `keyref`: la `key` o `unique` a la que se refiere (espacio de nombres, nombre).
    pub refer: Option<(Option<String>, String)>,
    pub selector: IdPath,
    pub fields: Vec<IdPath>,
    /// Texto original de `selector` y de cada `field`, para mostrar.
    pub selector_text: String,
    pub field_texts: Vec<String>,
    /// Error de sintaxis en las expresiones, si lo hay.
    pub error: Option<String>,
    pub doc: Option<String>,
    pub src: u16,
    pub node: NodeId,
}

impl IdentityConstraint {
    /// Resumen de una línea: `key «k»: libro → @isbn`.
    pub fn summary(&self) -> String {
        format!("{} {}: {} → {}", self.kind.keyword(), q(&self.name), self.selector_text, self.field_texts.join(", "))
    }
}

/// Un problema encontrado al comprobar las restricciones.
pub(crate) struct Problem {
    pub node: NodeId,
    pub attr: Option<usize>,
    pub message: String,
}

/// Valor de un campo: texto del atributo o del elemento, con los espacios normalizados.
fn field_value(doc: &Document, t: Target) -> Result<String, String> {
    let raw = match t {
        Target::Attribute(n, a) => doc.node(n).attributes[a].value.clone(),
        Target::Element(n) => {
            let node = doc.node(n);
            if doc.element_children(n).next().is_some() {
                return Err(tr!("«{}» tiene elementos hijos y no puede ser el valor de un campo", "“{}” has child elements and cannot be the value of a field", node.name.display()));
            }
            node.children
                .iter()
                .filter(|&&c| matches!(doc.node(c).kind, NodeKind::Text))
                .map(|&c| doc.node(c).text.as_str())
                .collect::<String>()
        }
    };
    Ok(raw.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn target_pos(t: Target) -> (NodeId, Option<usize>) {
    match t {
        Target::Element(n) => (n, None),
        Target::Attribute(n, a) => (n, Some(a)),
    }
}

fn show(values: &[String]) -> String {
    if values.len() == 1 {
        q(&values[0])
    } else {
        format!("({})", values.iter().map(|v| q(v)).collect::<Vec<_>>().join(", "))
    }
}

/// Valores de los campos de un elemento seleccionado y dónde marcar un problema.
type Row = (Vec<String>, Target);

/// Comprueba las restricciones. `scopes` tiene, en orden del documento, cada
/// elemento del documento con las restricciones que declara su declaración.
pub(crate) fn check(doc: &Document, scopes: &[(NodeId, Vec<IdentityConstraint>)]) -> Vec<Problem> {
    let mut problems = Vec::new();
    // Tablas de claves: (elemento, espacio de nombres, nombre) → valores.
    let mut tables: HashMap<(NodeId, Option<String>, String), HashSet<Vec<String>>> = HashMap::new();
    let mut keyrefs: Vec<(NodeId, &IdentityConstraint, Vec<Row>)> = Vec::new();
    for (scope, constraints) in scopes {
        for c in constraints {
            if c.error.is_some() {
                continue;
            }
            let mut rows: Vec<Row> = Vec::new();
            'targets: for t in select(doc, *scope, &c.selector) {
                let Target::Element(el) = t else { continue };
                let mut values = Vec::new();
                let mut complete = true;
                for (fi, f) in c.fields.iter().enumerate() {
                    let found = select(doc, el, f);
                    match found.as_slice() {
                        [] => {
                            complete = false;
                            if c.kind == ConstraintKind::Key {
                                problems.push(Problem {
                                    node: el,
                                    attr: None,
                                    message: tr!("Falta el campo {} de la clave {} en «{}»", "The field {} of the key {} is missing in “{}”",
                                        q(&c.field_texts[fi]),
                                        q(&c.name),
                                        doc.node(el).name.display()
                                    ),
                                });
                            }
                        }
                        [one] => match field_value(doc, *one) {
                            Ok(v) => values.push(v),
                            Err(m) => {
                                let (n, a) = target_pos(*one);
                                problems.push(Problem { node: n, attr: a, message: m });
                                continue 'targets;
                            }
                        },
                        [first, ..] => {
                            let (n, a) = target_pos(*first);
                            problems.push(Problem {
                                node: n,
                                attr: a,
                                message: tr!("El campo {} de {} selecciona más de un valor en «{}»", "The field {} of {} selects more than one value in “{}”",
                                    q(&c.field_texts[fi]),
                                    q(&c.name),
                                    doc.node(el).name.display()
                                ),
                            });
                            continue 'targets;
                        }
                    }
                }
                if complete {
                    // Dónde marcar el problema: el propio campo si la clave tiene uno solo.
                    let mark = match select(doc, el, &c.fields[0]).first() {
                        Some(t) if c.fields.len() == 1 => *t,
                        _ => Target::Element(el),
                    };
                    rows.push((values, mark));
                }
            }
            match c.kind {
                ConstraintKind::Unique | ConstraintKind::Key => {
                    let mut seen: HashSet<Vec<String>> = HashSet::new();
                    for (values, mark) in &rows {
                        if !seen.insert(values.clone()) {
                            let (n, a) = target_pos(*mark);
                            let what = if c.kind == ConstraintKind::Key { "clave" } else { "restricción única" };
                            let what_en = if c.kind == ConstraintKind::Key { "key" } else { "unique constraint" };
                            problems.push(Problem {
                                node: n,
                                attr: a,
                                message: tr!("Valor repetido {} para la {} {}", "Duplicate value {} for the {} {}", show(values), crate::i18n::l(what, what_en), q(&c.name)),
                            });
                        }
                    }
                    tables.entry((*scope, c.ns.clone(), c.name.clone())).or_default().extend(seen);
                }
                ConstraintKind::KeyRef => keyrefs.push((*scope, c, rows)),
            }
        }
    }
    // Cada keyref busca sus valores en la clave a la que se refiere, declarada en
    // el mismo elemento o en sus descendientes.
    for (scope, c, rows) in keyrefs {
        let Some((rns, rname)) = &c.refer else { continue };
        let mut known: HashSet<&Vec<String>> = HashSet::new();
        for ((el, ns, name), vals) in &tables {
            if ns == rns && name == rname && (*el == scope || is_ancestor(doc, scope, *el)) {
                known.extend(vals.iter());
            }
        }
        for (values, mark) in &rows {
            if !known.contains(values) {
                let (n, a) = target_pos(*mark);
                problems.push(Problem {
                    node: n,
                    attr: a,
                    message: tr!("El valor {} de {} no corresponde a ninguna clave {}", "The value {} of {} does not match any key {}", show(values), q(&c.name), q(rname)),
                });
            }
        }
    }
    problems
}

fn is_ancestor(doc: &Document, anc: NodeId, mut n: NodeId) -> bool {
    while let Some(p) = doc.node(n).parent {
        if p == anc {
            return true;
        }
        n = p;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolver(prefix: &str) -> Option<String> {
        (prefix == "t").then(|| "urn:t".to_string())
    }

    #[test]
    fn parses_and_selects() {
        let doc = Document::parse(r#"<r xmlns:t="urn:t"><a id="1"><b>x</b></a><t:a id="2"/><c><a id="3"/></c></r>"#).unwrap();
        let root = doc.root_element().unwrap();
        let count = |p: &str, field: bool| select(&doc, root, &parse_path(p, field, &resolver).unwrap()).len();
        assert_eq!(count("a", false), 1);
        assert_eq!(count("t:a", false), 1);
        assert_eq!(count(".//a", false), 2);
        assert_eq!(count("a | t:a | c/a", false), 3);
        assert_eq!(count("*", false), 3);
        assert_eq!(count("t:*", false), 1);
        assert_eq!(count("a/@id", true), 1);
        assert_eq!(count(".//@id", true), 3);
        assert_eq!(count("./a/b", false), 1);
        assert!(parse_path("a/@id", false, &resolver).is_err());
        assert!(parse_path("/r/a", false, &resolver).is_err());
        assert!(parse_path("x:a", false, &resolver).is_err());
        assert!(parse_path("a//b", false, &resolver).is_err());
    }
}
