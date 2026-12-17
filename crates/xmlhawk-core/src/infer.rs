//! Inferencia de un esquema XSD a partir de uno o varios documentos XML.
//!
//! Recoge todas las apariciones de cada elemento y deduce:
//! - sus hijos y en qué orden (secuencia si el orden es coherente; si no,
//!   una elección repetible);
//! - cuáles son obligatorios (presentes siempre) y cuáles se repiten;
//! - sus atributos (obligatorios si están siempre);
//! - el tipo de los textos y valores (lógico, entero, decimal, fecha…), y
//!   enumeraciones para las listas cortas de valores que se repiten.

use crate::doc::{Document, NodeId, NodeKind};
use crate::edit::escape_attr;
use crate::i18n::l;
use crate::tr;
use std::collections::HashMap;

const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
const MAX_VALUES: usize = 2000;
/// Clave de los hijos de otro espacio de nombres (se declaran con `xs:any`).
const ANY_KEY: &str = "#any";

/// Cómo se organizan los tipos en el esquema generado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InferStyle {
    /// Tipos anónimos anidados dentro de cada elemento («muñeca rusa»).
    Nested,
    /// Un tipo complejo global con nombre por cada elemento («persiana veneciana»).
    GlobalTypes,
}

#[derive(Clone, Debug)]
pub struct InferOptions {
    pub style: InferStyle,
    /// Detectar tipos de datos (si no, todo es `xs:string`).
    pub detect_types: bool,
    /// Convertir en enumeración las listas cortas de valores que se repiten.
    pub enumerations: bool,
    /// Los elementos que se repiten admiten cualquier número de apariciones.
    pub unbounded: bool,
    /// Nombre del documento de origen, para la anotación.
    pub source_name: Option<String>,
}

impl Default for InferOptions {
    fn default() -> Self {
        InferOptions { style: InferStyle::Nested, detect_types: true, enumerations: true, unbounded: true, source_name: None }
    }
}

#[derive(Default)]
struct AttrInfo {
    local: String,
    count: usize,
    values: Vec<String>,
}

#[derive(Default)]
struct ElemInfo {
    local: String,
    /// Elemento local sin espacio de nombres dentro de un documento que sí lo tiene.
    unqualified: bool,
    instances: usize,
    attrs: Vec<AttrInfo>,
    /// Hijos (claves) de cada aparición, en orden.
    child_seqs: Vec<Vec<String>>,
    /// Texto de cada aparición sin hijos (vacío incluido).
    texts: Vec<String>,
    mixed: bool,
    foreign_attrs: bool,
}

struct Inferer<'o> {
    opts: &'o InferOptions,
    infos: Vec<ElemInfo>,
    index: HashMap<String, usize>,
    root_ns: Option<String>,
    /// Nombre del tipo global de cada elemento (estilo `GlobalTypes`).
    type_names: Vec<String>,
}

/// Infere un esquema a partir de los documentos (todos con la misma raíz).
pub fn infer_schema(docs: &[&Document], opts: &InferOptions) -> Result<String, String> {
    let roots: Vec<(&Document, NodeId)> = docs.iter().filter_map(|d| d.root_element().map(|r| (*d, r))).collect();
    let Some(&(first_doc, first_root)) = roots.first() else {
        return Err(l("El documento no tiene elemento raíz.", "The document has no root element.").to_string());
    };
    let root_name = first_doc.node(first_root).name.local.clone();
    let root_ns = first_doc.node(first_root).name.ns.clone();
    let mut inf = Inferer { opts, infos: Vec::new(), index: HashMap::new(), root_ns, type_names: Vec::new() };
    let root_key = root_name.clone();
    for (doc, r) in roots {
        let n = doc.node(r);
        if n.name.local == root_name && n.name.ns == inf.root_ns {
            inf.visit(doc, r, root_key.clone(), false);
        }
    }
    inf.name_types();
    Ok(inf.write(&root_key))
}

impl Inferer<'_> {
    fn key_for(&self, parent: &str, local: &str, unqualified: bool) -> String {
        let mark = if unqualified { "~" } else { "" };
        match self.opts.style {
            InferStyle::Nested => format!("{parent}/{mark}{local}"),
            InferStyle::GlobalTypes => format!("{mark}{local}"),
        }
    }

    fn info(&mut self, key: &str, local: &str, unqualified: bool) -> usize {
        if let Some(&i) = self.index.get(key) {
            return i;
        }
        self.infos.push(ElemInfo { local: local.to_string(), unqualified, ..Default::default() });
        self.index.insert(key.to_string(), self.infos.len() - 1);
        self.infos.len() - 1
    }

    fn visit(&mut self, doc: &Document, el: NodeId, key: String, unqualified: bool) {
        let i = self.info(&key, &doc.node(el).name.local, unqualified);
        let n = doc.node(el);
        self.infos[i].instances += 1;
        for a in &n.attributes {
            match a.name.ns.as_deref() {
                Some(XSI_NS) => continue,
                // xml:lang, xml:space… y los de otros espacios: comodín.
                Some(_) => {
                    self.infos[i].foreign_attrs = true;
                    continue;
                }
                None => {}
            }
            let info = &mut self.infos[i];
            let pos = match info.attrs.iter().position(|x| x.local == a.name.local) {
                Some(p) => p,
                None => {
                    info.attrs.push(AttrInfo { local: a.name.local.clone(), ..Default::default() });
                    info.attrs.len() - 1
                }
            };
            let at = &mut info.attrs[pos];
            at.count += 1;
            if at.values.len() < MAX_VALUES {
                at.values.push(a.value.clone());
            }
        }
        let mut seq = Vec::new();
        let mut kids = Vec::new();
        for c in doc.element_children(el) {
            let cn = doc.node(c);
            // Sin espacio de nombres en un documento que lo tiene: elemento local
            // no cualificado (elementFormDefault="unqualified").
            let unq = cn.name.ns.is_none() && self.root_ns.is_some();
            if cn.name.ns != self.root_ns && !unq {
                seq.push(ANY_KEY.to_string());
                continue;
            }
            let ck = self.key_for(&key, &cn.name.local, unq);
            seq.push(ck.clone());
            kids.push((c, ck, unq));
        }
        let text: String = n
            .children
            .iter()
            .filter(|&&c| doc.node(c).kind == NodeKind::Text)
            .map(|&c| doc.node(c).text.as_str())
            .collect();
        let text = text.trim().to_string();
        let info = &mut self.infos[i];
        if !seq.is_empty() && !text.is_empty() {
            info.mixed = true;
        }
        if seq.is_empty() && info.texts.len() < MAX_VALUES {
            info.texts.push(text);
        }
        if info.child_seqs.len() < MAX_VALUES {
            info.child_seqs.push(seq);
        }
        for (c, ck, unq) in kids {
            self.visit(doc, c, ck, unq);
        }
    }

    // ------------------------------------------------------------------
    // Escritura del XSD

    /// Nombres de tipo únicos: `TipoLibro` / `LibroType`, `TipoLibro2`…
    fn name_types(&mut self) {
        let mut used: Vec<String> = Vec::new();
        for info in &self.infos {
            let mut cs = info.local.chars();
            let cap = match cs.next() {
                Some(f) => f.to_uppercase().collect::<String>() + cs.as_str(),
                None => String::new(),
            };
            let cap: String = cap.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
            let base = tr!("Tipo{}", "{}Type", cap);
            let mut name = base.clone();
            let mut n = 2;
            while used.contains(&name) {
                name = format!("{base}{n}");
                n += 1;
            }
            used.push(name.clone());
        }
        self.type_names = used;
    }

    fn write(&self, root_key: &str) -> String {
        let mut w = W::default();
        w.line("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
        let mut head = String::from("<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"");
        if let Some(ns) = &self.root_ns {
            head.push_str(&format!(
                " xmlns=\"{0}\" targetNamespace=\"{0}\" elementFormDefault=\"qualified\"",
                escape_attr(ns, '"')
            ));
        }
        head.push('>');
        w.open(&head);
        let note = match &self.opts.source_name {
            Some(s) => tr!("Esquema generado por XMLHawk a partir de {}.", "Schema generated by XMLHawk from {}.", s),
            None => l("Esquema generado por XMLHawk.", "Schema generated by XMLHawk.").to_string(),
        };
        w.open("<xs:annotation>");
        w.line(&format!("<xs:documentation>{}</xs:documentation>", crate::edit::escape_text(&note)));
        w.close("</xs:annotation>");
        let Some(&root) = self.index.get(root_key) else { return w.out };
        match self.opts.style {
            InferStyle::Nested => self.element_decl(&mut w, root, None),
            InferStyle::GlobalTypes => {
                self.element_decl(&mut w, root, None);
                // Un tipo complejo con nombre por cada elemento que lo necesite.
                for i in 0..self.infos.len() {
                    if self.needs_complex(i) {
                        self.complex_type(&mut w, i, Some(&self.type_names[i]));
                    }
                }
            }
        }
        w.close("</xs:schema>");
        w.out
    }

    fn has_children(&self, i: usize) -> bool {
        self.infos[i].child_seqs.iter().any(|s| !s.is_empty())
    }

    fn has_text(&self, i: usize) -> bool {
        self.infos[i].texts.iter().any(|t| !t.is_empty())
    }

    fn needs_complex(&self, i: usize) -> bool {
        let info = &self.infos[i];
        self.has_children(i) || !info.attrs.is_empty() || info.foreign_attrs || !self.has_text(i)
    }

    /// Declaración `xs:element` (global si `occurs` es `None`).
    fn element_decl(&self, w: &mut W, i: usize, occurs: Option<(usize, Option<usize>)>) {
        let info = &self.infos[i];
        let mut head = format!("<xs:element name=\"{}\"", info.local);
        if info.unqualified {
            head.push_str(" form=\"unqualified\"");
        }
        if let Some((min, max)) = occurs {
            if min != 1 {
                head.push_str(&format!(" minOccurs=\"{min}\""));
            }
            match max {
                None => head.push_str(" maxOccurs=\"unbounded\""),
                Some(m) if m != 1 => head.push_str(&format!(" maxOccurs=\"{m}\"")),
                _ => {}
            }
        }
        if !self.needs_complex(i) {
            // Elemento simple: solo texto.
            match self.simple_type(&info.texts) {
                Simple::Builtin(t) => w.line(&format!("{head} type=\"{t}\"/>")),
                Simple::Enum(base, values) => {
                    w.open(&format!("{head}>"));
                    write_enum(w, &base, &values);
                    w.close("</xs:element>");
                }
            }
            return;
        }
        match self.opts.style {
            InferStyle::GlobalTypes => {
                w.line(&format!("{head} type=\"{}\"/>", self.type_names[i]));
            }
            InferStyle::Nested => {
                w.open(&format!("{head}>"));
                self.complex_type(w, i, None);
                w.close("</xs:element>");
            }
        }
    }

    fn complex_type(&self, w: &mut W, i: usize, name: Option<&str>) {
        let info = &self.infos[i];
        let has_children = self.has_children(i);
        let mut head = String::from("<xs:complexType");
        if let Some(n) = name {
            head.push_str(&format!(" name=\"{n}\""));
        }
        // Mixto si alguna aparición mezcla texto e hijos, o unas llevan texto y otras hijos.
        if info.mixed || (has_children && self.has_text(i)) {
            head.push_str(" mixed=\"true\"");
        }
        if !has_children && self.has_text(i) {
            // Texto con atributos: contenido simple.
            w.open(&format!("{head}>"));
            w.open("<xs:simpleContent>");
            let base = match self.simple_type(&info.texts) {
                Simple::Builtin(t) => t,
                Simple::Enum(b, _) => b, // las enumeraciones del texto se omiten aquí
            };
            w.open(&format!("<xs:extension base=\"{base}\">"));
            self.attributes(w, i);
            w.close("</xs:extension>");
            w.close("</xs:simpleContent>");
            w.close("</xs:complexType>");
            return;
        }
        if !has_children && info.attrs.is_empty() && !info.foreign_attrs {
            w.line(&format!("{head}/>"));
            return;
        }
        w.open(&format!("{head}>"));
        if has_children {
            self.content(w, i);
        }
        self.attributes(w, i);
        w.close("</xs:complexType>");
    }

    /// Modelo de contenido: secuencia si el orden es coherente; si no, elección repetible.
    fn content(&self, w: &mut W, i: usize) {
        let info = &self.infos[i];
        // Orden combinado de los hijos.
        let mut order: Vec<String> = Vec::new();
        for seq in &info.child_seqs {
            let mut last: Option<usize> = None;
            for k in seq {
                match order.iter().position(|o| o == k) {
                    Some(p) => last = Some(p),
                    None => {
                        let at = last.map(|p| p + 1).unwrap_or(0);
                        order.insert(at, k.clone());
                        last = Some(at);
                    }
                }
            }
        }
        let consistent = info.child_seqs.iter().all(|seq| {
            let idx: Vec<usize> = seq.iter().filter_map(|k| order.iter().position(|o| o == k)).collect();
            idx.windows(2).all(|w| w[0] <= w[1])
        });
        let n = info.child_seqs.len();
        let wildcard = |w: &mut W, occurs: &str| {
            w.line(&format!("<xs:any namespace=\"##other\" processContents=\"lax\"{occurs}/>"));
        };
        if consistent {
            w.open("<xs:sequence>");
            for k in &order {
                let counts: Vec<usize> = info.child_seqs.iter().map(|s| s.iter().filter(|x| *x == k).count()).collect();
                let present_all = counts.iter().all(|&c| c > 0) && counts.len() == n;
                let max = counts.iter().copied().max().unwrap_or(1);
                let min = usize::from(present_all);
                let max = if max > 1 {
                    if self.opts.unbounded { None } else { Some(max) }
                } else {
                    Some(1)
                };
                if k == ANY_KEY {
                    let max = match max {
                        None => " maxOccurs=\"unbounded\"".to_string(),
                        Some(1) => String::new(),
                        Some(m) => format!(" maxOccurs=\"{m}\""),
                    };
                    wildcard(w, &format!("{}{max}", if min == 0 { " minOccurs=\"0\"" } else { "" }));
                    continue;
                }
                let ci = self.index[k];
                self.element_decl(w, ci, Some((min, max)));
            }
            w.close("</xs:sequence>");
        } else {
            let some_empty = info.child_seqs.iter().any(|s| s.is_empty());
            let min = if some_empty { " minOccurs=\"0\"" } else { "" };
            w.open(&format!("<xs:choice{min} maxOccurs=\"unbounded\">"));
            for k in &order {
                if k == ANY_KEY {
                    wildcard(w, "");
                    continue;
                }
                let ci = self.index[k];
                self.element_decl(w, ci, Some((1, Some(1))));
            }
            w.close("</xs:choice>");
        }
    }

    fn attributes(&self, w: &mut W, i: usize) {
        let info = &self.infos[i];
        for a in &info.attrs {
            let required = a.count == info.instances;
            let use_ = if required { " use=\"required\"" } else { "" };
            match self.simple_type(&a.values) {
                Simple::Builtin(t) => w.line(&format!("<xs:attribute name=\"{}\" type=\"{t}\"{use_}/>", a.local)),
                Simple::Enum(base, values) => {
                    w.open(&format!("<xs:attribute name=\"{}\"{use_}>", a.local));
                    write_enum(w, &base, &values);
                    w.close("</xs:attribute>");
                }
            }
        }
        if info.foreign_attrs {
            w.line("<xs:anyAttribute namespace=\"##other\" processContents=\"lax\"/>");
        }
    }

    fn simple_type(&self, values: &[String]) -> Simple {
        if !self.opts.detect_types || values.is_empty() {
            return Simple::Builtin("xs:string".into());
        }
        let ty = infer_builtin(values);
        if self.opts.enumerations && ty == "xs:string" {
            let mut distinct: Vec<String> = Vec::new();
            for v in values {
                if !distinct.contains(v) {
                    distinct.push(v.clone());
                }
            }
            let short = distinct.iter().all(|d| d.chars().count() <= 40);
            if short && distinct.len() <= 10 && values.len() >= 3 && values.len() >= 2 * distinct.len() {
                return Simple::Enum("xs:string".into(), distinct);
            }
        }
        Simple::Builtin(ty.into())
    }
}

enum Simple {
    Builtin(String),
    Enum(String, Vec<String>),
}

fn write_enum(w: &mut W, base: &str, values: &[String]) {
    w.open("<xs:simpleType>");
    w.open(&format!("<xs:restriction base=\"{base}\">"));
    for v in values {
        w.line(&format!("<xs:enumeration value=\"{}\"/>", escape_attr(v, '"')));
    }
    w.close("</xs:restriction>");
    w.close("</xs:simpleType>");
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Tipo predefinido más concreto que admite todos los valores.
pub fn infer_builtin(values: &[String]) -> &'static str {
    let vals: Vec<&str> = values.iter().map(|v| v.trim()).collect();
    if vals.is_empty() {
        return "xs:string";
    }
    if vals.iter().all(|v| *v == "true" || *v == "false") {
        return "xs:boolean";
    }
    let integer = |v: &str| {
        let body = v.strip_prefix(['+', '-']).unwrap_or(v);
        // Los códigos con ceros a la izquierda o muy largos son identificadores, no números.
        is_digits(body) && body.len() <= 10 && !(body.len() > 1 && body.starts_with('0'))
    };
    if vals.iter().all(|v| integer(v)) {
        return "xs:integer";
    }
    let decimal = |v: &str| {
        let body = v.strip_prefix(['+', '-']).unwrap_or(v);
        match body.split_once('.') {
            Some((a, b)) => (is_digits(a) || a.is_empty()) && is_digits(b) && a.len() <= 15,
            None => is_digits(body) && body.len() <= 10,
        }
    };
    if vals.iter().all(|v| decimal(v)) {
        return "xs:decimal";
    }
    let date = |v: &str| {
        let b = v.as_bytes();
        v.len() == 10 && b[4] == b'-' && b[7] == b'-' && is_digits(&v[0..4]) && is_digits(&v[5..7]) && is_digits(&v[8..10]) && {
            let m: u32 = v[5..7].parse().unwrap_or(0);
            let d: u32 = v[8..10].parse().unwrap_or(0);
            (1..=12).contains(&m) && (1..=28).contains(&d) || (1..=12).contains(&m) && d <= 30 && m != 2 || d <= 31 && matches!(m, 1 | 3 | 5 | 7 | 8 | 10 | 12)
        }
    };
    if vals.iter().all(|v| date(v)) {
        return "xs:date";
    }
    let time = |v: &str| {
        let b = v.as_bytes();
        v.len() >= 8 && b[2] == b':' && b[5] == b':' && is_digits(&v[0..2]) && is_digits(&v[3..5]) && is_digits(&v[6..8])
            && v[0..2].parse::<u32>().unwrap_or(99) < 24 && v[3..5].parse::<u32>().unwrap_or(99) < 60 && v[6..8].parse::<u32>().unwrap_or(99) < 60
            && {
                let rest = &v[8..];
                let rest = rest.strip_suffix('Z').unwrap_or(rest);
                rest.is_empty() || (rest.starts_with('.') && is_digits(&rest[1..]))
            }
    };
    if vals.iter().all(|v| v.split_once('T').is_some_and(|(d, t)| date(d) && time(t))) {
        return "xs:dateTime";
    }
    if vals.iter().all(|v| time(v)) {
        return "xs:time";
    }
    if vals.iter().all(|v| (v.starts_with("http://") || v.starts_with("https://")) && !v.contains(char::is_whitespace)) {
        return "xs:anyURI";
    }
    "xs:string"
}

#[derive(Default)]
struct W {
    out: String,
    depth: usize,
}

impl W {
    fn line(&mut self, s: &str) {
        self.out.push_str(&"  ".repeat(self.depth));
        self.out.push_str(s);
        self.out.push('\n');
    }
    fn open(&mut self, s: &str) {
        self.line(s);
        self.depth += 1;
    }
    fn close(&mut self, s: &str) {
        self.depth = self.depth.saturating_sub(1);
        self.line(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{generate, GenOptions};
    use crate::validate::{check_schema, validate};
    use crate::xsd::Schema;

    const XML: &str = include_str!("../../../samples/catalogo.xml");

    /// El esquema inferido debe validar el documento de origen y ser correcto.
    fn round_trip(xml: &str, opts: &InferOptions) -> String {
        let doc = Document::parse(xml).unwrap();
        let xsd = infer_schema(&[&doc], opts).unwrap();
        let sdoc = Document::parse(&xsd).unwrap_or_else(|e| panic!("{}\n{xsd}", e.message));
        let schema = Schema::from_document(&sdoc).unwrap();
        let problems: Vec<String> = check_schema(&schema, &schema).into_iter().map(|i| i.message).collect();
        assert!(problems.is_empty(), "{problems:#?}\n{xsd}");
        let issues: Vec<String> = validate(&doc, &schema).into_iter().map(|i| i.message).collect();
        assert!(issues.is_empty(), "{issues:#?}\n{xsd}");
        // Y un ejemplo generado desde el esquema inferido también es válido.
        let sample = generate(&schema, &GenOptions { optional_elements: true, repeat: 2, ..Default::default() }).unwrap();
        let sd = Document::parse(&sample).unwrap();
        let issues: Vec<String> = validate(&sd, &schema).into_iter().map(|i| i.message).collect();
        assert!(issues.is_empty(), "{issues:#?}\n{xsd}\n{sample}");
        xsd
    }

    #[test]
    fn catalog_round_trip_both_styles() {
        let xsd = round_trip(XML, &InferOptions::default());
        assert!(xsd.contains("<xs:element name=\"libro\" maxOccurs=\"unbounded\">"), "{xsd}");
        assert!(xsd.contains("<xs:element name=\"anio\" type=\"xs:integer\"/>"), "{xsd}");
        assert!(xsd.contains("<xs:attribute name=\"disponible\" type=\"xs:boolean\" use=\"required\"/>"), "{xsd}");
        assert!(xsd.contains("<xs:attribute name=\"actualizado\" type=\"xs:date\" use=\"required\"/>"), "{xsd}");
        assert!(xsd.contains("<xs:enumeration value=\"EUR\"/>") && xsd.contains("<xs:enumeration value=\"USD\"/>"), "{xsd}");
        assert!(xsd.contains("<xs:extension base=\"xs:decimal\">"), "{xsd}");
        // El ISBN (13 dígitos) es un identificador: texto, no número.
        assert!(xsd.contains("<xs:attribute name=\"isbn\" type=\"xs:string\" use=\"required\"/>"), "{xsd}");
        let xsd = round_trip(XML, &InferOptions { style: InferStyle::GlobalTypes, ..Default::default() });
        assert!(xsd.contains("<xs:complexType name=\"TipoLibro\">"), "{xsd}");
        assert!(xsd.contains("<xs:element name=\"libro\" maxOccurs=\"unbounded\" type=\"TipoLibro\"/>"), "{xsd}");
        let plain = round_trip(XML, &InferOptions { detect_types: false, enumerations: false, unbounded: false, ..Default::default() });
        assert!(plain.contains("<xs:element name=\"libro\" maxOccurs=\"4\">") && !plain.contains("xs:integer"), "{plain}");
    }

    #[test]
    fn irregular_order_namespaces_and_mixed() {
        let xsd = round_trip("<raiz><r><a/><b>1</b></r><r><b>2</b><a/><a/></r><r/></raiz>", &InferOptions::default());
        assert!(xsd.contains("<xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\">"), "{xsd}");
        let xsd = round_trip(r#"<p xmlns="urn:x" xmlns:o="urn:o"><q>1.5</q><o:extra/><q>2</q></p>"#, &InferOptions::default());
        assert!(xsd.contains("targetNamespace=\"urn:x\"") && xsd.contains("##other"), "{xsd}");
        let xsd = round_trip(r#"<p xmlns="urn:x" xmlns:o="urn:o" o:v="1" xml:lang="es"><q>1</q><o:extra/></p>"#, &InferOptions::default());
        assert!(xsd.contains("<xs:anyAttribute") && xsd.contains("<xs:any namespace=\"##other\" processContents=\"lax\"/>"), "{xsd}");
        // Raíz cualificada e hijos sin espacio de nombres (elementFormDefault="unqualified").
        for style in [InferStyle::Nested, InferStyle::GlobalTypes] {
            let xsd = round_trip(r#"<t:pedido xmlns:t="urn:t"><linea n="1"><cant>2</cant></linea></t:pedido>"#, &InferOptions { style, ..Default::default() });
            assert!(xsd.contains("<xs:element name=\"linea\" form=\"unqualified\""), "{xsd}");
        }
        round_trip("<texto>Hola <b>mundo</b> y <i>más</i></texto>", &InferOptions::default());
        // Elementos con el mismo nombre en contextos distintos y recursión.
        let tree = "<arbol><nodo id=\"1\"><nodo id=\"2\"><nodo id=\"3\"/></nodo></nodo><hoja><nodo>x</nodo></hoja></arbol>";
        round_trip(tree, &InferOptions::default());
        round_trip(tree, &InferOptions { style: InferStyle::GlobalTypes, ..Default::default() });
        // Un valor vacío impide los tipos numéricos.
        let xsd = round_trip("<l><v>1</v><v/><v>3</v><w a=\"\"/><w a=\"2\"/></l>", &InferOptions::default());
        assert!(xsd.contains("<xs:element name=\"v\" maxOccurs=\"unbounded\" type=\"xs:string\"/>"), "{xsd}");
        let xsd = round_trip(
            "<log><e t=\"2024-05-17T10:00:00Z\" h=\"10:30:00\" u=\"https://example.org/a\"/><e t=\"2024-05-18T11:00:00\" h=\"23:59:59\" u=\"http://x.org\"/></log>",
            &InferOptions::default(),
        );
        assert!(xsd.contains("type=\"xs:dateTime\"") && xsd.contains("type=\"xs:time\"") && xsd.contains("type=\"xs:anyURI\""), "{xsd}");
    }
}
