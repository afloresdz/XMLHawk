//! Generación de un documento XML de ejemplo a partir de un esquema.
//!
//! Recorre el modelo de contenido desde un elemento raíz y rellena atributos
//! y textos con valores que cumplen el tipo: enumeraciones, rangos,
//! longitudes, dígitos y patrones. En las elecciones va alternando opciones
//! para que el ejemplo sea variado, y corta los tipos recursivos.

use crate::assist::{Assist, ValueInfo};
use crate::edit::{escape_attr, escape_text};
use crate::i18n::l;
use crate::tr;
use crate::validate::{occurs_of, xsd_regex_to_rust};
use crate::xsd::*;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// Espacio de nombres de los elementos inventados para los comodines `xs:any`.
const EXAMPLE_NS: &str = "urn:xmlhawk:example";

/// Opciones de generación.
#[derive(Clone, Debug)]
pub struct GenOptions {
    /// Elemento raíz (nombre local); si no se indica, el primer elemento global.
    pub root: Option<String>,
    /// Incluir los elementos opcionales (minOccurs="0").
    pub optional_elements: bool,
    /// Incluir los atributos opcionales.
    pub optional_attributes: bool,
    /// Copias de los elementos que se pueden repetir.
    pub repeat: u32,
    /// Rellenar los textos libres con datos de ejemplo. Si no, quedan vacíos
    /// (los números, fechas o patrones reciben igualmente un valor válido).
    pub sample_values: bool,
    /// Profundidad máxima (protege de los tipos recursivos).
    pub max_depth: usize,
    /// Ubicación del esquema para `xsi:noNamespaceSchemaLocation` / `xsi:schemaLocation`.
    pub schema_location: Option<String>,
}

impl Default for GenOptions {
    fn default() -> Self {
        GenOptions {
            root: None,
            optional_elements: false,
            optional_attributes: false,
            repeat: 1,
            sample_values: true,
            max_depth: 10,
            schema_location: None,
        }
    }
}

struct GenNode {
    ns: Option<String>,
    local: String,
    attrs: Vec<(Option<String>, String, String)>,
    text: Option<String>,
    children: Vec<GenNode>,
}

struct Gen<'a> {
    schema: &'a Schema,
    assist: Assist<'a>,
    opts: &'a GenOptions,
    stack: Vec<String>,
    ids: usize,
    nodes: usize,
}

/// Elementos globales que pueden hacer de raíz.
pub fn root_candidates(schema: &Schema) -> Vec<String> {
    schema.elements.iter().filter(|e| !e.is_abstract).map(|e| e.name.clone()).collect()
}

/// Genera el documento de ejemplo.
pub fn generate(schema: &Schema, opts: &GenOptions) -> Result<String, String> {
    let root = match &opts.root {
        Some(r) => schema.elements.iter().find(|e| e.name == *r && !e.is_abstract),
        None => schema.elements.iter().find(|e| !e.is_abstract),
    };
    let Some(root) = root else {
        return Err(l(
            "El esquema no declara ningún elemento global que pueda ser raíz.",
            "The schema declares no global element that can be the root.",
        )
        .to_string());
    };
    let mut g = Gen { schema, assist: Assist::new(schema), opts, stack: Vec::new(), ids: 0, nodes: 0 };
    let node = g.element(root, 0, 0);
    Ok(serialize(&node, opts))
}

impl<'a> Gen<'a> {
    /// Un elemento abstracto se sustituye por el primer miembro concreto de su grupo.
    fn concrete(&self, d: &'a ElementDecl) -> &'a ElementDecl {
        if !d.is_abstract {
            return d;
        }
        self.schema
            .elements
            .iter()
            .find(|m| {
                !m.is_abstract
                    && m.substitution_group.as_ref().is_some_and(|h| h.local == d.name && (h.ns.is_none() || h.ns == d.ns))
            })
            .unwrap_or(d)
    }

    fn element(&mut self, decl: &ElementDecl, idx: usize, depth: usize) -> GenNode {
        self.nodes += 1;
        let d = self.concrete(self.schema.resolve_element(decl)).clone();
        let mut node = GenNode { ns: d.ns.clone(), local: d.name.clone(), attrs: Vec::new(), text: None, children: Vec::new() };
        if let Some(ct) = self.schema.complex_type_of(&d) {
            for a in self.schema.effective_attributes(ct, 0) {
                if a.use_ == Use::Prohibited || (a.use_ != Use::Required && !self.opts.optional_attributes) {
                    continue;
                }
                let local = a.reference.as_ref().map(|r| r.local.clone()).unwrap_or_else(|| a.name.clone());
                let value = match a.fixed.clone().or(a.default.clone()) {
                    Some(v) => v,
                    None => {
                        let info = self.assist.attribute_info(&a);
                        self.sample(&info, &local, idx)
                    }
                };
                node.attrs.push((a.ns.clone(), local, value));
            }
        }
        let key = d
            .type_ref
            .as_ref()
            .filter(|r| !r.builtin)
            .map(|r| format!("t:{}", r.local))
            // Tipos anónimos: cada declaración es distinta aunque se llame igual.
            .unwrap_or_else(|| format!("e:{}:{:?}", d.name, d.node));
        match self.assist.content_model(&d) {
            Some(model) => {
                let recursive = self.stack.contains(&key);
                if depth < self.opts.max_depth && !recursive && self.nodes < 5000 {
                    self.stack.push(key);
                    let mut kids = Vec::new();
                    self.particle(&model, &mut kids, depth + 1, idx, false);
                    self.stack.pop();
                    node.children = kids;
                }
            }
            None => {
                let info = self.assist.element_values(&d);
                let has_value = info.builtin.is_some() || !info.values.is_empty();
                node.text = match d.fixed.clone().or(d.default.clone()) {
                    Some(v) => Some(v),
                    None if has_value => Some(self.sample(&info, &d.name, idx)),
                    None => None,
                };
            }
        }
        node
    }

    /// Recorre una partícula del modelo y añade los elementos generados.
    fn particle(&mut self, p: &Particle, out: &mut Vec<GenNode>, depth: usize, idx: usize, forced: bool) {
        let occ = occurs_of(p);
        let min = if forced { occ.min.max(1) } else { occ.min };
        let mut count = if min == 0 { u32::from(self.opts.optional_elements) } else { min };
        if count > 0 && occ.is_repeating() {
            let max = match occ.max {
                Max::Bounded(m) => m,
                Max::Unbounded => u32::MAX,
            };
            count = count.max(self.opts.repeat.min(max));
        }
        for i in 0..count.min(50) {
            let i = i as usize + idx;
            match p {
                Particle::Element(e) => out.push(self.element(e, i, depth)),
                Particle::Compositor { kind: CompositorKind::Choice, items, .. } => {
                    if !items.is_empty() {
                        // Alternar opciones para que el ejemplo sea variado.
                        self.particle(&items[i % items.len()], out, depth, i, true);
                    }
                }
                Particle::Compositor { items, .. } => {
                    for it in items {
                        self.particle(it, out, depth, i, false);
                    }
                }
                Particle::GroupRef { reference, .. } => {
                    if let Some(c) = self.schema.group_by_ref(reference).and_then(|g| g.content.as_ref()) {
                        let c = c.clone();
                        self.particle(&c, out, depth, i, false);
                    }
                }
                // Los comodines obligatorios necesitan algún elemento.
                Particle::Any { wildcard, .. } if min > 0 => {
                    if let Some(n) = self.any_element(wildcard, i, depth) {
                        out.push(n);
                    }
                }
                Particle::Any { .. } => {}
            }
        }
    }

    /// Elemento de ejemplo para un comodín `xs:any`: una declaración global que
    /// encaje o, si no es estricto, un elemento vacío en un espacio admitido.
    fn any_element(&mut self, wildcard: &Wildcard, idx: usize, depth: usize) -> Option<GenNode> {
        let schema = self.schema;
        if let Some(decl) = schema.elements.iter().find(|e| wildcard.allows(e.ns.as_deref())) {
            if depth < self.opts.max_depth {
                return Some(self.element(decl, idx, depth));
            }
        }
        if wildcard.process == Process::Strict {
            return None;
        }
        let tns = wildcard.target_ns.clone();
        let ns = if wildcard.allows(Some(EXAMPLE_NS)) {
            Some(EXAMPLE_NS.to_string())
        } else if let Some(uri) = wildcard.namespace.split_whitespace().find(|t| !t.starts_with("##")) {
            Some(uri.to_string())
        } else if wildcard.allows(None) {
            None
        } else if tns.is_some() && wildcard.allows(tns.as_deref()) {
            tns
        } else {
            return None;
        };
        Some(GenNode { ns, local: "extension".to_string(), attrs: Vec::new(), text: None, children: Vec::new() })
    }

    fn sample(&mut self, info: &ValueInfo, name: &str, idx: usize) -> String {
        if !info.values.is_empty() {
            return info.values[idx % info.values.len()].clone();
        }
        let b = info.builtin.as_deref().unwrap_or("string");
        let free_text = matches!(b, "string" | "normalizedString" | "token" | "anySimpleType");
        let constrained = ["pattern", "length", "minLength"].iter().any(|f| facet(&info.facets, f).is_some());
        if !self.opts.sample_values && free_text && !constrained {
            return String::new();
        }
        if b == "ID" {
            self.ids += 1;
            return format!("id{}", self.ids);
        }
        sample_value(b, &info.facets, name, idx)
    }
}

fn facet<'f>(facets: &'f [(String, String)], name: &str) -> Option<&'f str> {
    facets.iter().find(|(f, _)| f == name).map(|(_, v)| v.trim())
}

fn is_integer_type(b: &str) -> bool {
    matches!(
        b,
        "integer" | "nonNegativeInteger" | "positiveInteger" | "nonPositiveInteger" | "negativeInteger" | "long" | "int"
            | "short" | "byte" | "unsignedLong" | "unsignedInt" | "unsignedShort" | "unsignedByte"
    )
}

/// Nombre apto para tipos de nombre XML (sin espacios ni caracteres raros).
fn name_token(name: &str) -> String {
    let mut s: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')).collect();
    if s.is_empty() || !s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
        s.insert(0, 'v');
    }
    s
}

/// Valor de ejemplo para un tipo predefinido, respetando las facetas.
pub fn sample_value(builtin: &str, facets: &[(String, String)], name: &str, idx: usize) -> String {
    let n = idx + 1;
    if let Some(p) = facet(facets, "pattern") {
        if let Some(s) = sample_from_pattern(p) {
            return s;
        }
    }
    let numeric = is_integer_type(builtin) || matches!(builtin, "decimal" | "float" | "double");
    if numeric {
        let mut v: f64 = match builtin {
            "nonPositiveInteger" => 0.0,
            "negativeInteger" => -(n as f64),
            "decimal" | "float" | "double" => 10.0 * n as f64 + 0.5,
            _ => n as f64,
        };
        let num = |k: &str| facet(facets, k).and_then(|x| x.parse::<f64>().ok());
        let step = if is_integer_type(builtin) { 1.0 } else { 0.01 };
        if let Some(m) = num("minInclusive") {
            v = v.max(m);
        }
        if let Some(m) = num("minExclusive") {
            if v <= m {
                v = m + step;
            }
        }
        if let Some(m) = num("maxInclusive") {
            v = v.min(m);
        }
        if let Some(m) = num("maxExclusive") {
            if v >= m {
                v = m - step;
            }
        }
        if is_integer_type(builtin) {
            return format!("{}", v.round() as i64);
        }
        let fd: usize = facet(facets, "fractionDigits").and_then(|x| x.parse().ok()).unwrap_or(2).min(2);
        let mut s = format!("{v:.fd$}");
        if let Some(td) = facet(facets, "totalDigits").and_then(|x| x.parse::<usize>().ok()) {
            while s.chars().filter(|c| c.is_ascii_digit()).count() > td && s.contains('.') {
                s.pop();
                if s.ends_with('.') {
                    s.pop();
                }
            }
        }
        return s;
    }
    let mut s = match builtin {
        "boolean" => "true".to_string(),
        "date" => facet(facets, "minInclusive").unwrap_or("2024-05-17").to_string(),
        "dateTime" | "dateTimeStamp" => facet(facets, "minInclusive").unwrap_or("2024-05-17T10:30:00Z").to_string(),
        "time" => facet(facets, "minInclusive").unwrap_or("10:30:00").to_string(),
        "gYear" => facet(facets, "minInclusive").unwrap_or("2024").to_string(),
        "gYearMonth" => "2024-05".to_string(),
        "gMonth" => "--05".to_string(),
        "gMonthDay" => "--05-17".to_string(),
        "gDay" => "---17".to_string(),
        "duration" | "dayTimeDuration" => "P1D".to_string(),
        "yearMonthDuration" => "P1M".to_string(),
        "hexBinary" => "0A1B".to_string(),
        "base64Binary" => "SGVsbG8=".to_string(),
        "anyURI" => "https://example.org/".to_string(),
        "language" => l("es", "en").to_string(),
        "QName" | "NCName" | "Name" | "NMTOKEN" | "ENTITY" => format!("{}{n}", name_token(name)),
        "NMTOKENS" | "ENTITIES" => format!("{0}{n} {0}{1}", name_token(name), n + 1),
        "IDREF" => "id1".to_string(),
        "IDREFS" => "id1".to_string(),
        "token" | "normalizedString" | "string" | "anySimpleType" => tr!("{} {}", "{} {}", name, n),
        _ => tr!("{} {}", "{} {}", name, n),
    };
    // Longitudes
    let len = |k: &str| facet(facets, k).and_then(|x| x.parse::<usize>().ok());
    let chars = s.chars().count();
    if let Some(exact) = len("length") {
        s = fit(&s, exact, exact);
    } else {
        let min = len("minLength").unwrap_or(0);
        let max = len("maxLength").unwrap_or(usize::MAX);
        if chars < min || chars > max {
            s = fit(&s, min, max);
        }
    }
    s
}

/// Ajusta un texto a una longitud entre `min` y `max` caracteres.
fn fit(s: &str, min: usize, max: usize) -> String {
    let mut out: String = s.chars().filter(|c| !c.is_whitespace()).take(max).collect();
    while out.chars().count() < min {
        out.push('x');
    }
    out
}

/// Texto que encaja con un patrón XSD sencillo (clases, cuantificadores,
/// grupos y alternativas). Se comprueba con el propio patrón: si no encaja,
/// devuelve `None`.
pub fn sample_from_pattern(pattern: &str) -> Option<String> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let s = alternatives(&chars, &mut i, 0)?;
    let re = regex::Regex::new(&xsd_regex_to_rust(pattern)).ok()?;
    re.is_match(&s).then_some(s)
}

fn alternatives(c: &[char], i: &mut usize, depth: usize) -> Option<String> {
    if depth > 20 {
        return None;
    }
    let first = sequence(c, i, depth)?;
    // Saltar las demás alternativas.
    while *i < c.len() && c[*i] == '|' {
        *i += 1;
        sequence(c, i, depth)?;
    }
    Some(first)
}

fn sequence(c: &[char], i: &mut usize, depth: usize) -> Option<String> {
    let mut out = String::new();
    while *i < c.len() && c[*i] != '|' && c[*i] != ')' {
        let atom = match c[*i] {
            '(' => {
                *i += 1;
                if c.get(*i) == Some(&'?') {
                    return None;
                }
                let s = alternatives(c, i, depth + 1)?;
                if c.get(*i) != Some(&')') {
                    return None;
                }
                *i += 1;
                s
            }
            '[' => {
                let ch = class_char(c, i)?;
                ch.to_string()
            }
            '\\' => {
                let e = *c.get(*i + 1)?;
                *i += 2;
                match e {
                    'p' => category_char(c, *i).to_string(),
                    'd' | 'P' => "1".into(),
                    'w' | 'i' | 'c' | 'D' | 'S' => "a".into(),
                    's' => " ".into(),
                    'W' => "-".into(),
                    'n' => "\n".into(),
                    't' => "\t".into(),
                    other => other.to_string(),
                }
                .to_string()
                .tap_skip_braces(c, i, e)
            }
            '.' => {
                *i += 1;
                "a".into()
            }
            ch => {
                *i += 1;
                ch.to_string()
            }
        };
        let (min, _) = quantifier(c, i)?;
        for _ in 0..min {
            out.push_str(&atom);
        }
    }
    Some(out)
}

trait SkipBraces {
    fn tap_skip_braces(self, c: &[char], i: &mut usize, escape: char) -> Self;
}

impl SkipBraces for String {
    /// `\p{…}` y `\P{…}` llevan un nombre entre llaves que hay que saltar.
    fn tap_skip_braces(self, c: &[char], i: &mut usize, escape: char) -> Self {
        if (escape == 'p' || escape == 'P') && c.get(*i) == Some(&'{') {
            while *i < c.len() && c[*i] != '}' {
                *i += 1;
            }
            *i += 1;
        }
        self
    }
}

/// Un carácter de la categoría Unicode de `\p{…}` que empieza en `c[i]` (`{`).
fn category_char(c: &[char], i: usize) -> char {
    let end = c[i..].iter().position(|&x| x == '}').map(|p| p + i).unwrap_or(c.len());
    let name: String = c.get(i + 1..end).map(|s| s.iter().collect()).unwrap_or_default();
    match name.as_str() {
        "Lu" | "Lt" => 'A',
        n if n.starts_with('N') => '1',
        n if n.starts_with('P') => '.',
        n if n.starts_with('Z') => ' ',
        "IsBasicLatin" => 'a',
        _ => 'a',
    }
}

/// Un carácter que pertenece a la clase `[...]` (el primero que se puede).
fn class_char(c: &[char], i: &mut usize) -> Option<char> {
    *i += 1; // '['
    let negated = c.get(*i) == Some(&'^');
    if negated {
        *i += 1;
    }
    let mut first: Option<char> = None;
    let mut excluded = Vec::new();
    let mut depth = 1;
    while *i < c.len() && depth > 0 {
        match c[*i] {
            ']' => {
                depth -= 1;
                *i += 1;
            }
            '[' => {
                depth += 1;
                *i += 1;
            }
            '\\' => {
                let e = *c.get(*i + 1)?;
                *i += 2;
                let ch = match e {
                    'd' => '1',
                    'w' | 'i' | 'c' => 'a',
                    's' => ' ',
                    'n' => '\n',
                    't' => '\t',
                    'p' | 'P' => {
                        let ch = if e == 'p' { category_char(c, *i) } else { '1' };
                        while *i < c.len() && c[*i] != '}' {
                            *i += 1;
                        }
                        *i += 1;
                        ch
                    }
                    other => other,
                };
                if depth == 1 {
                    first.get_or_insert(ch);
                    excluded.push(ch);
                }
            }
            ch => {
                *i += 1;
                if depth == 1 {
                    // Un rango a-z aporta su primer carácter.
                    first.get_or_insert(ch);
                    excluded.push(ch);
                    if c.get(*i) == Some(&'-') && c.get(*i + 1).is_some_and(|n| *n != '[' && *n != ']') {
                        *i += 2;
                    }
                }
            }
        }
    }
    if negated {
        ['x', 'a', '1', 'Z'].into_iter().find(|ch| !excluded.contains(ch))
    } else {
        first
    }
}

/// Cuantificador tras un átomo: devuelve (mínimo, máximo).
fn quantifier(c: &[char], i: &mut usize) -> Option<(usize, Option<usize>)> {
    match c.get(*i) {
        Some('?') => {
            *i += 1;
            Some((0, Some(1)))
        }
        Some('*') => {
            *i += 1;
            Some((0, None))
        }
        Some('+') => {
            *i += 1;
            Some((1, None))
        }
        Some('{') => {
            let end = c[*i..].iter().position(|&x| x == '}')? + *i;
            let inner: String = c[*i + 1..end].iter().collect();
            *i = end + 1;
            let (a, b) = match inner.split_once(',') {
                Some((a, b)) => (a.trim().parse().ok()?, b.trim().parse().ok()),
                None => {
                    let n = inner.trim().parse().ok()?;
                    (n, Some(n))
                }
            };
            Some((a, b))
        }
        _ => Some((1, Some(1))),
    }
}

fn serialize(root: &GenNode, opts: &GenOptions) -> String {
    // Espacios de nombres usados, en orden de aparición.
    let mut nss: Vec<String> = Vec::new();
    let mut unqualified = false;
    fn walk(n: &GenNode, is_root: bool, nss: &mut Vec<String>, unq: &mut bool) {
        match &n.ns {
            Some(ns) if !nss.contains(ns) => nss.push(ns.clone()),
            None if !is_root => *unq = true,
            _ => {}
        }
        for (ns, _, _) in &n.attrs {
            if let Some(ns) = ns {
                if ns != XML_NS && !nss.contains(ns) {
                    nss.push(ns.clone());
                }
            }
        }
        for c in &n.children {
            walk(c, false, nss, unq);
        }
    }
    walk(root, true, &mut nss, &mut unqualified);
    let default_ns = root.ns.clone().filter(|_| !unqualified);
    let mut prefixes: Vec<(String, String)> = Vec::new();
    for (i, ns) in nss.iter().filter(|ns| Some(*ns) != default_ns.as_ref()).enumerate() {
        prefixes.push((ns.clone(), format!("ns{}", i + 1)));
    }
    let qname = |ns: &Option<String>, local: &str, is_attr: bool| -> String {
        match ns {
            None => local.to_string(),
            Some(ns) if ns == XML_NS => format!("xml:{local}"),
            Some(ns) if !is_attr && Some(ns) == default_ns.as_ref() => local.to_string(),
            Some(ns) => match prefixes.iter().find(|(u, _)| u == ns) {
                Some((_, p)) => format!("{p}:{local}"),
                None => local.to_string(),
            },
        }
    };
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<!-- {} -->\n",
        l("Documento de ejemplo generado por XMLHawk", "Sample document generated by XMLHawk")
    ));
    let mut root_extra = String::new();
    if let Some(ns) = &default_ns {
        root_extra.push_str(&format!(" xmlns=\"{}\"", escape_attr(ns, '"')));
    }
    for (ns, p) in &prefixes {
        root_extra.push_str(&format!(" xmlns:{p}=\"{}\"", escape_attr(ns, '"')));
    }
    if let Some(loc) = &opts.schema_location {
        root_extra.push_str(&format!(" xmlns:xsi=\"{XSI_NS}\""));
        match &root.ns {
            Some(ns) => root_extra.push_str(&format!(" xsi:schemaLocation=\"{} {}\"", escape_attr(ns, '"'), escape_attr(loc, '"'))),
            None => root_extra.push_str(&format!(" xsi:noNamespaceSchemaLocation=\"{}\"", escape_attr(loc, '"'))),
        }
    }
    fn write(
        n: &GenNode,
        depth: usize,
        extra: &str,
        out: &mut String,
        qname: &dyn Fn(&Option<String>, &str, bool) -> String,
    ) {
        let pad = "  ".repeat(depth);
        let q = qname(&n.ns, &n.local, false);
        out.push_str(&pad);
        out.push('<');
        out.push_str(&q);
        out.push_str(extra);
        for (ns, local, v) in &n.attrs {
            out.push_str(&format!(" {}=\"{}\"", qname(ns, local, true), escape_attr(v, '"')));
        }
        if !n.children.is_empty() {
            out.push_str(">\n");
            for c in &n.children {
                write(c, depth + 1, "", out, qname);
            }
            out.push_str(&format!("{pad}</{q}>\n"));
        } else if let Some(t) = &n.text {
            out.push_str(&format!(">{}</{q}>\n", escape_text(t)));
        } else {
            out.push_str("/>\n");
        }
    }
    write(root, 0, &root_extra, &mut out, &qname);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Document;
    use crate::validate::validate;

    const XSD: &str = include_str!("../../../samples/catalogo.xsd");

    fn check(xsd: &str, opts: &GenOptions) -> String {
        let schema = Schema::from_document(&Document::parse(xsd).unwrap()).unwrap();
        let xml = generate(&schema, opts).unwrap();
        let doc = Document::parse(&xml).unwrap_or_else(|e| panic!("{}\n{xml}", e.message));
        let issues: Vec<String> = validate(&doc, &schema).into_iter().map(|i| i.message).collect();
        assert!(issues.is_empty(), "{issues:#?}\n{xml}");
        xml
    }

    #[test]
    fn catalog_sample_is_valid() {
        let xml = check(XSD, &GenOptions { schema_location: Some("catalogo.xsd".into()), ..Default::default() });
        assert!(xml.contains("xsi:noNamespaceSchemaLocation=\"catalogo.xsd\""), "{xml}");
        assert!(xml.contains("<libro isbn=\"978"), "{xml}");
        let full = check(
            XSD,
            &GenOptions { optional_elements: true, optional_attributes: true, repeat: 2, ..Default::default() },
        );
        // Con dos repeticiones, la elección alterna libro y revista.
        assert!(full.contains("<libro") && full.contains("<revista"), "{full}");
        assert!(full.contains("<editorial id=\"id1\">") && full.contains("<editorial id=\"id2\">"), "{full}");
        // Sin datos de ejemplo: los textos libres quedan vacíos, pero el resto sigue siendo válido.
        let empty = check(XSD, &GenOptions { sample_values: false, ..Default::default() });
        assert!(empty.contains("<titulo></titulo>") && empty.contains("<anio>2024</anio>"), "{empty}");
    }

    #[test]
    fn namespaced_and_facets() {
        let xsd = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:t="urn:t" targetNamespace="urn:t" elementFormDefault="qualified">
          <xs:element name="pedido"><xs:complexType><xs:sequence>
            <xs:element name="codigo"><xs:simpleType><xs:restriction base="xs:string"><xs:pattern value="[A-Z]{2}-\d{4}"/></xs:restriction></xs:simpleType></xs:element>
            <xs:element name="cantidad"><xs:simpleType><xs:restriction base="xs:int"><xs:minInclusive value="5"/><xs:maxInclusive value="9"/></xs:restriction></xs:simpleType></xs:element>
            <xs:element name="nota" minOccurs="0" type="xs:string"/>
            <xs:element name="ref"><xs:simpleType><xs:restriction base="xs:string"><xs:length value="6"/></xs:restriction></xs:simpleType></xs:element>
            <xs:element name="hijo" type="t:Arbol"/>
          </xs:sequence><xs:attribute name="fecha" type="xs:date" use="required"/></xs:complexType></xs:element>
          <xs:complexType name="Arbol"><xs:sequence><xs:element name="hijo" type="t:Arbol" minOccurs="0"/></xs:sequence></xs:complexType>
        </xs:schema>"#;
        let xml = check(xsd, &GenOptions { optional_elements: true, ..Default::default() });
        assert!(xml.contains("<pedido xmlns=\"urn:t\" fecha=\"2024-05-17\">"), "{xml}");
        assert!(xml.contains("<codigo>AA-1111</codigo>"), "{xml}");
        assert!(xml.contains("<cantidad>5</cantidad>"), "{xml}");
    }

    #[test]
    fn patterns() {
        for p in [r"97[89][0-9]{10}", r"[A-Z]{2}-\d{3}", r"(abc|def)+x?", r"\p{Lu}[a-z]*", r"[^0-9]{3}", r"\d{1,3}(\.\d{1,3}){3}"] {
            let s = sample_from_pattern(p).unwrap_or_else(|| panic!("sin muestra para {p}"));
            let re = regex::Regex::new(&xsd_regex_to_rust(p)).unwrap();
            assert!(re.is_match(&s), "{p} -> {s}");
        }
    }
}
