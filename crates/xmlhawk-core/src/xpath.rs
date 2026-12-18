//! Evaluación de XPath 3.1 con el motor `xee`.
//!
//! El documento se copia a un árbol `xot` (el que usa `xee`) guardando la
//! correspondencia entre nodos, para poder señalar los resultados en las
//! vistas gráficas y en el texto. La copia se prepara una vez ([`Prepared`]) y
//! sirve para todas las consultas mientras el documento no cambie.

use crate::i18n::l;
use crate::tr;
use crate::doc::{Document, NodeId, NodeKind, ROOT};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use xee_xpath::context::StaticContextBuilder;
use xee_xpath::{DocumentHandle, Documents, Item, Queries, Query};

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

/// Hash rápido para la tabla de nodos (claves pequeñas, sin riesgo de ataques).
#[derive(Default)]
struct FastHasher(u64);

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }
}

type NodeMap = HashMap<xot::Node, NodeId, BuildHasherDefault<FastHasher>>;

/// Documento copiado al árbol de `xee`, listo para evaluar expresiones.
pub struct Prepared {
    documents: Documents,
    handle: DocumentHandle,
    map: NodeMap,
    /// Prefijos declarados en el elemento raíz, disponibles en la expresión.
    namespaces: Vec<(String, String)>,
    default_ns: Option<String>,
}

impl Prepared {
    pub fn new(doc: &Document) -> Result<Prepared, String> {
        let mut documents = Documents::new();
        let mut map = NodeMap::with_capacity_and_hasher(doc.nodes.len(), Default::default());
        let root = {
            let xot = documents.xot_mut();
            let root = xot.new_document();
            map.insert(root, ROOT);
            for &c in &doc.node(ROOT).children {
                copy(xot, doc, c, root, &mut map).map_err(|e| e.to_string())?;
            }
            root
        };
        let handle = documents.documents().borrow_mut().add_root(None, root).map_err(|e| e.to_string())?;
        let scope = doc.root_element().map(|r| doc.in_scope_namespaces(r)).unwrap_or_default();
        let namespaces = scope.iter().filter_map(|(p, u)| p.clone().map(|p| (p, u.clone()))).collect();
        let default_ns = scope.into_iter().find(|(p, _)| p.is_none()).map(|(_, u)| u);
        Ok(Prepared { documents, handle, map, namespaces, default_ns })
    }

    /// Evalúa `expr` sobre `doc`, que debe ser el documento con que se preparó.
    pub fn evaluate(&mut self, doc: &Document, expr: &str) -> Result<XPathOutcome, String> {
        // Primero la forma optimizada (mismo resultado); si falla, la original,
        // para que los errores señalen la expresión tal y como se escribió.
        let fast = optimize(expr);
        if fast != expr {
            if let Ok(out) = self.run(doc, &fast) {
                return Ok(out);
            }
        }
        self.run(doc, expr)
    }

    fn run(&mut self, doc: &Document, expr: &str) -> Result<XPathOutcome, String> {
        let mut builder = StaticContextBuilder::default();
        for (p, u) in &self.namespaces {
            builder.add_namespace(p, u);
        }
        if let Some(u) = self.default_ns.as_deref().filter(|u| !u.is_empty()) {
            builder.default_element_namespace(u);
        }
        let queries = Queries::new(builder);
        let query = queries.sequence(expr).map_err(|e| describe(&e, expr))?;
        let seq = query.execute(&mut self.documents, self.handle).map_err(|e| describe(&e, expr))?;

        let xot = self.documents.xot();
        let mut items = Vec::new();
        for item in seq.iter() {
            match item {
                Item::Node(n) => {
                    if let Some(&id) = self.map.get(&n) {
                        items.push(XPathItem::Node(id));
                    } else if let xot::Value::Attribute(a) = xot.value(n) {
                        let parent = xot.parent(n).and_then(|p| self.map.get(&p).copied());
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
        Ok(XPathOutcome { items, default_namespace: self.default_ns.clone().filter(|u| !u.is_empty()) })
    }
}

/// Evalúa `expr` sobre `doc` (prepara el documento solo para esta consulta).
pub fn evaluate(doc: &Document, expr: &str) -> Result<XPathOutcome, String> {
    Prepared::new(doc)?.evaluate(doc, expr)
}

// ----------------------------------------------------------------------------
// Optimización de expresiones

/// Reescribe `//nombre` como `/descendant::nombre` cuando significan lo mismo.
///
/// `//x` es `/descendant-or-self::node()/child::x`: `xee` recorre todos los
/// nodos y luego ordena el resultado intermedio (cientos de miles de nodos en
/// un archivo grande), mientras que `descendant::x` sale ya en orden. Las dos
/// dan los mismos nodos salvo si `x` lleva un predicado que depende de la
/// posición (`//x[1]` es «el primer x de cada padre»), así que solo se
/// reescribe si los predicados son comparaciones o condiciones lógicas que no
/// usan `position()` ni `last()`.
pub fn optimize(expr: &str) -> String {
    let b = expr.as_bytes();
    let mut out = String::with_capacity(expr.len() + 16);
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        if let Some(end) = skip_literal(b, i) {
            i = end;
            continue;
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            if rewritable_step(b, i + 2) {
                out.push_str(&expr[copied..i]);
                out.push_str("/descendant::");
                copied = i + 2;
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    out.push_str(&expr[copied..]);
    out
}

/// Si en `i` empieza una cadena, un comentario `(: :)` o un nombre `Q{uri}`,
/// devuelve dónde acaba (para no buscar `//` dentro).
fn skip_literal(b: &[u8], i: usize) -> Option<usize> {
    match b[i] {
        q @ (b'"' | b'\'') => {
            let mut j = i + 1;
            while j < b.len() {
                if b[j] == q {
                    if b.get(j + 1) == Some(&q) {
                        j += 2; // Comilla doblada dentro de la cadena.
                        continue;
                    }
                    return Some(j + 1);
                }
                j += 1;
            }
            Some(b.len())
        }
        b'(' if b.get(i + 1) == Some(&b':') => {
            let mut depth = 0;
            let mut j = i;
            while j + 1 < b.len() {
                if b[j] == b'(' && b[j + 1] == b':' {
                    depth += 1;
                    j += 2;
                } else if b[j] == b':' && b[j + 1] == b')' {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        return Some(j);
                    }
                } else {
                    j += 1;
                }
            }
            Some(b.len())
        }
        b'Q' if b.get(i + 1) == Some(&b'{') && (i == 0 || !is_name_byte(b[i - 1])) => {
            Some(b[i..].iter().position(|&c| c == b'}').map_or(b.len(), |p| i + p + 1))
        }
        _ => None,
    }
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn is_name_byte(c: u8) -> bool {
    is_name_start(c) || c.is_ascii_digit() || c == b'-' || c == b'.'
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Fin del nombre (NCName) que empieza en `i`, o `i` si no hay ninguno.
fn ncname_end(b: &[u8], i: usize) -> usize {
    if i >= b.len() || !is_name_start(b[i]) {
        return i;
    }
    let mut j = i + 1;
    while j < b.len() && is_name_byte(b[j]) {
        j += 1;
    }
    j
}

/// ¿Es el paso que sigue a `//` (en `i`) una prueba de nombre del eje hijo
/// abreviado con, como mucho, predicados que no dependen de la posición?
fn rewritable_step(b: &[u8], i: usize) -> bool {
    let i = skip_ws(b, i);
    // Prueba de nombre: `*`, `*:local`, `nombre`, `prefijo:nombre`, `prefijo:*`.
    let mut k = if b.get(i) == Some(&b'*') {
        if b.get(i + 1) == Some(&b':') && ncname_end(b, i + 2) > i + 2 {
            ncname_end(b, i + 2)
        } else {
            i + 1
        }
    } else {
        let e = ncname_end(b, i);
        if e == i {
            return false; // `@`, `(`, `.`, `Q{…}`…: no se toca.
        }
        if b.get(e) == Some(&b':') && b.get(e + 1) == Some(&b'*') {
            e + 2
        } else if b.get(e) == Some(&b':') && ncname_end(b, e + 1) > e + 1 {
            ncname_end(b, e + 1)
        } else {
            e
        }
    };
    loop {
        k = skip_ws(b, k);
        match b.get(k) {
            // Eje explícito, llamada a función o prueba de tipo, referencia a función.
            Some(b':' | b'(' | b'#' | b'{') => return false,
            Some(b'[') => match matching_bracket(b, k) {
                Some(end) if boolean_predicate(&b[k + 1..end]) => k = end + 1,
                _ => return false,
            },
            _ => return true,
        }
    }
}

/// ¿Acaba `before` (sin los espacios finales) en un operando: un nombre, un
/// número, una cadena o un cierre de paréntesis o corchete?
fn after_operand(before: &[u8]) -> bool {
    let t = before.trim_ascii_end();
    t.len() < before.len() && t.last().is_some_and(|&c| is_name_byte(c) || matches!(c, b')' | b']' | b'}' | b'\'' | b'"'))
}

/// ¿Es `p` una sola llamada a una función estándar que da un valor lógico,
/// como `contains(titulo, 'x')` o `not(@id)`?
fn boolean_call(p: &[u8]) -> bool {
    let start = if p.starts_with(b"fn:") { 3 } else { 0 };
    let e = ncname_end(p, start);
    let name = &p[start..e];
    let known = matches!(
        name,
        b"not" | b"exists" | b"empty" | b"contains" | b"starts-with" | b"ends-with" | b"matches" | b"boolean" | b"true" | b"false" | b"lang" | b"deep-equal" | b"has-children" | b"contains-token"
    );
    // El paréntesis que abre la llamada debe cerrarse justo al final.
    known && p.get(e) == Some(&b'(') && matching_paren(p, e) == Some(p.len() - 1)
}

/// Posición del `)` que cierra el `(` de `i`.
fn matching_paren(b: &[u8], i: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut j = i;
    while j < b.len() {
        if let Some(end) = skip_literal(b, j) {
            j = end;
            continue;
        }
        match b[j] {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return (b[j] == b')').then_some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// Posición del `]` que cierra el `[` de `i`.
fn matching_bracket(b: &[u8], i: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut j = i;
    while j < b.len() {
        if let Some(end) = skip_literal(b, j) {
            j = end;
            continue;
        }
        match b[j] {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return (b[j] == b']').then_some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// ¿Da siempre un valor lógico el predicado (nunca un número, que se
/// compararía con la posición) sin depender de la posición del nodo?
///
/// Se exige que, fuera de paréntesis, corchetes y llaves, haya una comparación,
/// `and` u `or` (que tienen menos precedencia que el resto de operadores y dan
/// un valor lógico) y no haya comas ni `if`, `for`, `let`, `some` o `every`,
/// que tienen aún menos precedencia.
fn boolean_predicate(p: &[u8]) -> bool {
    let text = String::from_utf8_lossy(p);
    if text.contains("position") || text.contains("last") {
        return false;
    }
    if boolean_call(text.trim().as_bytes()) {
        return true;
    }
    let mut boolean = false;
    let mut depth = 0i32;
    let mut j = 0;
    while j < p.len() {
        if let Some(end) = skip_literal(p, j) {
            j = end;
            continue;
        }
        let c = p[j];
        match c {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => depth -= 1,
            _ if depth > 0 => {}
            b',' => return false,
            b'=' => {
                // `=>` es el operador flecha, no una comparación.
                if p.get(j + 1) == Some(&b'>') {
                    return false;
                }
                // `:=` solo aparece en `let`.
                if j > 0 && p[j - 1] == b':' {
                    return false;
                }
                boolean = true;
            }
            b'<' | b'>' => boolean = true,
            b'!' if p.get(j + 1) == Some(&b'=') => boolean = true,
            _ if is_name_start(c) && (j == 0 || !is_name_byte(p[j - 1]) && p[j - 1] != b'$' && p[j - 1] != b':') => {
                let e = ncname_end(p, j);
                // Una palabra suelta (no un nombre con prefijo ni seguido de `:`).
                let qualified = p.get(e) == Some(&b':') && p.get(e + 1) != Some(&b'=');
                if !qualified {
                    match &p[j..e] {
                        b"if" | b"for" | b"let" | b"some" | b"every" | b"return" | b"satisfies" | b"then" | b"else" => return false,
                        // Solo es un operador si va tras un operando (`a or b`);
                        // si no, es el nombre de un elemento (`or + 1`).
                        b"and" | b"or" | b"eq" | b"ne" | b"lt" | b"le" | b"gt" | b"ge" | b"is" if after_operand(&p[..j]) => boolean = true,
                        _ => {}
                    }
                }
                j = e;
                continue;
            }
            _ => {}
        }
        j += 1;
    }
    boolean && depth == 0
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
    map: &mut NodeMap,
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

    #[test]
    fn optimizes_only_equivalent_steps() {
        let cases = [
            ("//libro", "/descendant::libro"),
            ("count(//libro)", "count(/descendant::libro)"),
            ("//libro/titulo", "/descendant::libro/titulo"),
            ("$x//a:b", "$x/descendant::a:b"),
            ("//*", "/descendant::*"),
            ("//a:*", "/descendant::a:*"),
            ("//*:t", "/descendant::*:t"),
            ("//libro[anio > 2018]/titulo", "/descendant::libro[anio > 2018]/titulo"),
            ("//libro[@id = 'a' or @id = 'b']", "/descendant::libro[@id = 'a' or @id = 'b']"),
            ("//libro[t eq 'Uno'][@id != 'x']", "/descendant::libro[t eq 'Uno'][@id != 'x']"),
            ("//t[. = '//x']", "/descendant::t[. = '//x']"),
            ("//libro[contains(titulo, 'x')]", "/descendant::libro[contains(titulo, 'x')]"),
            ("//libro[not(@id)]", "/descendant::libro[not(@id)]"),
            ("//libro[ fn:exists(t) ]", "/descendant::libro[ fn:exists(t) ]"),
            ("//libro[a or b]", "/descendant::libro[a or b]"),
            // Sin cambios: predicados posicionales o dudosos, otros ejes, cadenas…
            ("//libro[1]", "//libro[1]"),
            ("//libro[last()]", "//libro[last()]"),
            ("//libro[position() < 2]", "//libro[position() < 2]"),
            ("//libro[t]", "//libro[t]"),
            ("//libro[$n]", "//libro[$n]"),
            ("//libro[count(t) + 1]", "//libro[count(t) + 1]"),
            ("//libro[if (t = 1) then 1 else 2]", "//libro[if (t = 1) then 1 else 2]"),
            ("//libro[t => count()]", "//libro[t => count()]"),
            ("//libro[a = 1][2]", "//libro[a = 1][2]"),
            ("//libro[or + 1]", "//libro[or + 1]"),
            ("//libro[2 * or]", "//libro[2 * or]"),
            ("//libro[x/and]", "//libro[x/and]"),
            ("//libro[not(a) + 1]", "//libro[not(a) + 1]"),
            ("//libro[count(a)]", "//libro[count(a)]"),
            ("//@id", "//@id"),
            ("//text()", "//text()"),
            ("//child::a", "//child::a"),
            ("//.", "//."),
            ("'//a'", "'//a'"),
            ("(: //a :) 1", "(: //a :) 1"),
            ("//Q{urn://x}a", "//Q{urn://x}a"),
        ];
        for (expr, want) in cases {
            assert_eq!(optimize(expr), want, "{expr}");
        }
    }

    #[test]
    fn optimized_expressions_give_the_same_result() {
        let src = r#"<r xmlns:p="urn:p"><a id="1"><a id="2"><b>x</b><b>y</b></a><b>z</b></a><p:a id="3"><b>w</b></p:a><a id="4"/><!-- //a --></r>"#;
        let doc = Document::parse(src).unwrap();
        let mut prepared = Prepared::new(&doc).unwrap();
        let show = |r: Result<XPathOutcome, String>| match r {
            Ok(o) => format!("{:?}", o.items),
            Err(e) => format!("error {e}"),
        };
        for expr in [
            "//a",
            "//b",
            "//a//b",
            "//a/b",
            "count(//*)",
            "//a[@id > 1]",
            "//a[b = 'x' or @id = '4']/@id",
            "//p:a/b",
            "//*:a",
            "//p:*",
            "//a[b][@id]",
            "(//a)[2]",
            "//b[. = 'y']/..",
            "//a[contains(@id, '2')]",
            "//a[not(b)]/@id",
            "//a[b or @id = 4]",
            "//a[1]",
            "//b[last()]",
        ] {
            let fast = optimize(expr);
            assert_eq!(show(prepared.run(&doc, &fast)), show(prepared.run(&doc, expr)), "{expr} → {fast}");
        }
        // Los errores se dan sobre la expresión original.
        for bad in ["//a[", "//a[@id = ]", "//a[b = 1] +"] {
            assert_eq!(prepared.evaluate(&doc, bad).unwrap_err(), prepared.run(&doc, bad).unwrap_err());
        }
    }
}
