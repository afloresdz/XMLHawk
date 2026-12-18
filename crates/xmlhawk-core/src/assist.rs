//! Ayudantes de entrada: qué elementos, atributos y valores permite el
//! esquema en cada punto del documento.
//!
//! Usa el mismo autómata que el validador para saber, por ejemplo, en qué
//! posición hay que insertar un elemento para que el contenido siga siendo
//! válido.

use crate::doc::{Document, NodeId};
use crate::validate::{collect_decls, occurs_of, substitution_map, Sim, SubstMap};
use crate::xsd::*;
use std::collections::HashSet;

/// Un elemento que se puede insertar.
#[derive(Clone, Debug)]
pub struct ChildSuggestion {
    pub name: String,
    pub ns: Option<String>,
    /// Declaración (la global si era una referencia).
    pub decl: ElementDecl,
    /// Índice entre los elementos hijos donde insertarlo.
    pub position: usize,
    /// Falta contenido obligatorio y este elemento ayuda a completarlo.
    pub needed: bool,
    pub doc: Option<String>,
}

/// Un atributo declarado para un elemento.
#[derive(Clone, Debug)]
pub struct AttrSuggestion {
    /// Nombre como se escribe (con prefijo si es una referencia, p. ej. `xml:lang`).
    pub name: String,
    pub local: String,
    pub ns: Option<String>,
    pub required: bool,
    pub prohibited: bool,
    /// Índice del atributo en el elemento, si ya está.
    pub present: Option<usize>,
    pub type_label: Option<String>,
    pub default: Option<String>,
    pub fixed: Option<String>,
    pub values: Vec<String>,
    pub doc: Option<String>,
}

/// Información sobre los valores admitidos.
#[derive(Clone, Debug, Default)]
pub struct ValueInfo {
    /// Valores cerrados (enumeración, `true`/`false`).
    pub values: Vec<String>,
    /// Facetas del tipo, de la más concreta a la más general.
    pub facets: Vec<(String, String)>,
    pub type_label: Option<String>,
    /// Tipo predefinido del que deriva (p. ej. `decimal`, `date`).
    pub builtin: Option<String>,
    /// Es una lista de valores separados por espacios.
    pub list: bool,
}

enum SRef<'a> {
    Builtin(&'a str),
    User(&'a SimpleType),
}

pub struct Assist<'a> {
    schema: &'a Schema,
    subst: SubstMap<'a>,
}

/// Trabajo máximo (nombres analizados) al buscar dónde cabe un elemento: con
/// miles de hermanos, probar todas las posiciones costaría segundos.
const SEARCH_WORK: usize = 4_000_000;

/// Orden en que se prueban las posiciones de inserción: primero las fronteras
/// entre tramos de nombres distintos (el principio, el final y donde cambia el
/// nombre), de la última a la primera, que es donde suele caber un elemento;
/// después el interior de los tramos, también de atrás adelante.
fn search_order(siblings: &[(Option<&str>, &str)]) -> Vec<usize> {
let n = siblings.len();
let boundary = |p: usize| p == 0 || p == n || siblings[p - 1] != siblings[p];
let mut order: Vec<usize> = (0..=n).rev().filter(|&p| boundary(p)).collect();
order.extend((0..=n).rev().filter(|&p| !boundary(p)));
order
}

impl<'a> Assist<'a> {
    pub fn new(schema: &'a Schema) -> Self {
        Assist { schema, subst: substitution_map(schema) }
    }

    pub fn schema(&self) -> &'a Schema {
        self.schema
    }

    /// Elementos globales que pueden ser raíz.
    pub fn roots(&self) -> Vec<&'a ElementDecl> {
        self.schema.elements.iter().filter(|e| !e.is_abstract).collect()
    }

    /// Declaración del elemento al que lleva una ruta de nombres desde la raíz.
    pub fn decl_for_path(&self, path: &[(Option<&str>, &str)]) -> Option<ElementDecl> {
        let (&(ns, local), rest) = path.split_first()?;
        let mut decl = self.schema.global_element(ns, local).or_else(|| self.schema.find_element(local))?.clone();
        for &(ns, local) in rest {
            let model = self.content_model(&decl)?;
            let mut map = std::collections::HashMap::new();
            let mut wildcards = Vec::new();
            collect_decls(&model, self.schema, &self.subst, &mut map, &mut wildcards, 0);
            let found = map
                .get(&(ns, local))
                .copied()
                .or_else(|| map.iter().find(|((_, l), _)| *l == local).map(|(_, d)| *d))
                .cloned()
                .or_else(|| {
                    wildcards
                        .iter()
                        .any(|w| w.allows(ns))
                        .then(|| self.schema.global_element(ns, local).cloned())
                        .flatten()
                });
            decl = found?;
        }
        Some(decl)
    }

    /// Declaración de un elemento del documento.
    pub fn decl_for_node(&self, doc: &Document, el: NodeId) -> Option<ElementDecl> {
        let mut chain = Vec::new();
        let mut cur = Some(el);
        while let Some(c) = cur {
            let n = doc.node(c);
            if n.is_element() {
                chain.push(c);
            }
            cur = n.parent;
        }
        chain.reverse();
        let path: Vec<(Option<&str>, &str)> =
            chain.iter().map(|&c| (doc.node(c).name.ns.as_deref(), doc.node(c).name.local.as_str())).collect();
        self.decl_for_path(&path)
    }

    /// Modelo de contenido del tipo de un elemento (si admite elementos hijos).
    pub fn content_model(&self, decl: &ElementDecl) -> Option<Particle> {
        let ct = self.schema.complex_type_of(decl)?;
        if ct.simple_content {
            return None;
        }
        self.schema.effective_content(ct, 0)
    }

    /// ¿Admite el elemento hijos?
    pub fn allows_children(&self, decl: &ElementDecl) -> bool {
        self.content_model(decl).is_some()
    }

    /// Declaraciones de elemento del modelo, en el orden del esquema.
    fn ordered_candidates(&self, p: &Particle, out: &mut Vec<ElementDecl>, seen: &mut HashSet<(Option<String>, String)>, depth: usize) {
        if depth > 40 {
            return;
        }
        match p {
            Particle::Element(e) => {
                let d = self.schema.resolve_element(e);
                let mut push = |d: &ElementDecl| {
                    if !d.is_abstract && seen.insert((d.ns.clone(), d.name.clone())) {
                        out.push(d.clone());
                    }
                };
                push(d);
                if let Some(ms) = self.subst.get(&(d.ns.clone(), d.name.clone())) {
                    for m in ms {
                        push(m);
                    }
                }
            }
            Particle::Compositor { items, .. } => {
                for i in items {
                    self.ordered_candidates(i, out, seen, depth + 1);
                }
            }
            Particle::GroupRef { reference, .. } => {
                if let Some(c) = self.schema.group_by_ref(reference).and_then(|g| g.content.as_ref()) {
                    self.ordered_candidates(c, out, seen, depth + 1);
                }
            }
            Particle::Any { .. } => {}
        }
    }

    /// ¿Acepta el modelo esta secuencia completa?
    fn accepts(&self, p: &Particle, names: &[(Option<&str>, &str)]) -> bool {
        Sim::new(names, self.schema, &self.subst).accepts(p)
    }

    /// Máximo de veces que el modelo admite un elemento (`None`: sin límite).
    fn max_count(&self, p: &Particle, ns: Option<&str>, name: &str, depth: usize) -> Option<u64> {
        if depth > 40 {
            return None;
        }
        let times = |occ: crate::xsd::Occurs, inner: Option<u64>| -> Option<u64> {
            match (occ.max, inner) {
                (_, Some(0)) => Some(0),
                (Max::Unbounded, _) | (_, None) => None,
                (Max::Bounded(m), Some(i)) => Some(u64::from(m).saturating_mul(i)),
            }
        };
        match p {
            Particle::Element(e) => {
                let d = self.schema.resolve_element(e);
                let matches = (d.name == name && d.ns.as_deref() == ns)
                    || self.subst.get(&(d.ns.clone(), d.name.clone())).is_some_and(|ms| ms.iter().any(|m| m.name == name && m.ns.as_deref() == ns));
                times(e.occurs, Some(u64::from(matches)))
            }
            Particle::Any { occurs, wildcard, .. } => times(*occurs, Some(u64::from(wildcard.allows(ns)))),
            Particle::GroupRef { reference, occurs, .. } => {
                let inner = match self.schema.group_by_ref(reference).and_then(|g| g.content.as_ref()) {
                    Some(c) => self.max_count(c, ns, name, depth + 1),
                    None => Some(0),
                };
                times(*occurs, inner)
            }
            Particle::Compositor { kind, items, occurs, .. } => {
                let mut acc: Option<u64> = Some(0);
                for it in items {
                    let c = self.max_count(it, ns, name, depth + 1);
                    acc = match (acc, c, kind) {
                        (None, _, _) | (_, None, _) => None,
                        (Some(a), Some(b), CompositorKind::Choice) => Some(a.max(b)),
                        (Some(a), Some(b), _) => Some(a.saturating_add(b)),
                    };
                }
                times(*occurs, acc)
            }
        }
    }

    /// ¿Se puede consumir la secuencia hasta el final (aunque falte algo después)?
    fn prefix_ok(&self, p: &Particle, names: &[(Option<&str>, &str)]) -> bool {
        if names.is_empty() {
            return true;
        }
        let mut sim = Sim::new(names, self.schema, &self.subst);
        sim.accepts(p);
        sim.max_pos >= names.len() || sim.budget == 0
    }

    /// Elementos que se pueden añadir como hijos, cada uno con la posición en
    /// la que queda válido. Si el contenido actual ya es incorrecto, basta con
    /// que lo anterior a la posición siga siendo válido.
    pub fn children(&self, decl: &ElementDecl, siblings: &[(Option<&str>, &str)]) -> Vec<ChildSuggestion> {
        let Some(model) = self.content_model(decl) else { return Vec::new() };
        let mut cands = Vec::new();
        self.ordered_candidates(&model, &mut cands, &mut HashSet::new(), 0);
        let complete = self.accepts(&model, siblings);
        // Cuántas veces es obligatorio cada nombre (en una elección cuenta la primera opción).
        let mut required = Vec::new();
        self.required_children(&model, &mut required, 0);
        let mut out = Vec::new();
        for c in cands {
            let me = (c.ns.as_deref(), c.name.as_str());
            // Si ya está tantas veces como admite el modelo, no cabe en ningún
            // sitio: no hace falta probar cada posición (con miles de hermanos,
            // eso es lo caro).
            let have = siblings.iter().filter(|(ns, l)| *l == c.name && *ns == c.ns.as_deref()).count() as u64;
            if self.max_count(&model, c.ns.as_deref(), &c.name, 0).is_some_and(|m| have >= m) {
                continue;
            }
            let with_at = |p: usize| -> Vec<(Option<&str>, &str)> {
                let mut seq: Vec<(Option<&str>, &str)> = siblings[..p].to_vec();
                seq.push(me);
                seq.extend_from_slice(&siblings[p..]);
                seq
            };
            // 1) Una posición en la que todo el contenido quede válido.
            let order = search_order(siblings);
            let mut work = 0usize;
            let mut position = order.iter().copied().find(|&p| {
                work += siblings.len() + 1;
                work <= SEARCH_WORK && self.accepts(&model, &with_at(p))
            });
            // 2) Si el contenido está incompleto o mal, la última posición en la
            //    que lo anterior más el elemento siguen siendo válidos.
            if position.is_none() && !complete {
                let mut work = 0usize;
                position = order.iter().copied().find(|&p| {
                    work += p + 1;
                    work <= SEARCH_WORK && self.prefix_ok(&model, &with_at(p)[..p + 1])
                });
            }
            let Some(position) = position else { continue };
            let need = required.iter().filter(|r| r.name == c.name && r.ns == c.ns).count() as u64;
            out.push(ChildSuggestion {
                name: c.name.clone(),
                ns: c.ns.clone(),
                position,
                needed: !complete && have < need,
                doc: c.doc.clone(),
                decl: c,
            });
        }
        out
    }

    /// Elementos que se pueden insertar en la posición `pos` entre los hijos.
    /// Si el contenido es válido, la inserción debe mantenerlo válido; si no,
    /// basta con que lo anterior más el elemento lo sea (así funciona también
    /// mientras se escribe, cuando solo se conoce el texto anterior al cursor).
    pub fn insertable_at(&self, decl: &ElementDecl, siblings: &[(Option<&str>, &str)], pos: usize) -> Vec<ChildSuggestion> {
        let Some(model) = self.content_model(decl) else { return Vec::new() };
        let pos = pos.min(siblings.len());
        let mut cands = Vec::new();
        self.ordered_candidates(&model, &mut cands, &mut HashSet::new(), 0);
        let complete = self.accepts(&model, siblings);
        let mut required = Vec::new();
        self.required_children(&model, &mut required, 0);
        let mut out = Vec::new();
        for c in cands {
            let mut seq: Vec<(Option<&str>, &str)> = siblings[..pos].to_vec();
            seq.push((c.ns.as_deref(), c.name.as_str()));
            seq.extend_from_slice(&siblings[pos..]);
            let ok = if complete { self.accepts(&model, &seq) } else { self.prefix_ok(&model, &seq[..pos + 1]) };
            if ok {
                let need = required.iter().filter(|r| r.name == c.name && r.ns == c.ns).count();
                let have = siblings.iter().filter(|(ns, l)| *l == c.name && *ns == c.ns.as_deref()).count();
                out.push(ChildSuggestion {
                    name: c.name.clone(),
                    ns: c.ns.clone(),
                    position: pos,
                    needed: !complete && have < need,
                    doc: c.doc.clone(),
                    decl: c,
                });
            }
        }
        out
    }

    /// ¿Hay comodines (`xs:any`) en el modelo?
    pub fn allows_any(&self, decl: &ElementDecl) -> bool {
        let Some(model) = self.content_model(decl) else { return false };
        let mut map = std::collections::HashMap::new();
        let mut wildcards = Vec::new();
        collect_decls(&model, self.schema, &self.subst, &mut map, &mut wildcards, 0);
        !wildcards.is_empty()
    }

    /// Atributos declarados para un elemento, marcando los que ya tiene.
    pub fn attributes(&self, decl: &ElementDecl, present: &[(Option<&str>, &str)]) -> Vec<AttrSuggestion> {
        let Some(ct) = self.schema.complex_type_of(decl) else { return Vec::new() };
        let mut out = Vec::new();
        for a in self.schema.effective_attributes(ct, 0) {
            let local = a.reference.as_ref().map(|r| r.local.clone()).unwrap_or_else(|| a.name.clone());
            let idx = present.iter().position(|(ns, l)| *l == local && *ns == a.ns.as_deref());
            let info = self.attribute_info(&a);
            out.push(AttrSuggestion {
                name: a.name.clone(),
                local,
                ns: a.ns.clone(),
                required: a.use_ == Use::Required,
                prohibited: a.use_ == Use::Prohibited,
                present: idx,
                type_label: info.type_label,
                default: a.default.clone(),
                fixed: a.fixed.clone(),
                values: info.values,
                doc: a.doc.clone(),
            });
        }
        out
    }

    /// Valores admitidos por un atributo declarado.
    pub fn attribute_info(&self, a: &AttributeDecl) -> ValueInfo {
        match (&a.inline, &a.type_ref) {
            (Some(s), _) => self.value_info(SRef::User(s), None),
            (None, Some(r)) => match self.sref(r) {
                Some(s) => self.value_info(s, Some(r.display.clone())),
                None => ValueInfo { type_label: Some(r.display.clone()), ..Default::default() },
            },
            (None, None) => ValueInfo::default(),
        }
    }

    /// Valores admitidos en un atributo de un elemento.
    pub fn attribute_values(&self, decl: &ElementDecl, local: &str, ns: Option<&str>) -> ValueInfo {
        let Some(ct) = self.schema.complex_type_of(decl) else { return ValueInfo::default() };
        self.schema
            .effective_attributes(ct, 0)
            .iter()
            .find(|a| a.reference.as_ref().map(|r| r.local.as_str()).unwrap_or(&a.name) == local && a.ns.as_deref() == ns)
            .map(|a| self.attribute_info(a))
            .unwrap_or_default()
    }

    /// Valores admitidos como texto de un elemento.
    pub fn element_values(&self, decl: &ElementDecl) -> ValueInfo {
        let d = self.schema.resolve_element(decl);
        if let Some(t) = d.inline.as_deref() {
            return match t {
                TypeDef::Simple(s) => self.value_info(SRef::User(s), None),
                TypeDef::Complex(c) => self.simple_content_info(c),
            };
        }
        if let Some(r) = &d.type_ref {
            if let Some(c) = self.schema.complex_by_ref(r) {
                return self.simple_content_info(c);
            }
            if let Some(s) = self.sref(r) {
                return self.value_info(s, Some(r.display.clone()));
            }
        }
        ValueInfo::default()
    }

    fn simple_content_info(&self, c: &'a ComplexType) -> ValueInfo {
        if let Some(sr) = &c.simple_restriction {
            return self.value_info(SRef::User(sr), None);
        }
        if c.simple_content {
            if let Some(b) = &c.base {
                if let Some(s) = self.sref(b) {
                    return self.value_info(s, Some(b.display.clone()));
                }
                if let Some(bc) = self.schema.complex_by_ref(b) {
                    return self.simple_content_info(bc);
                }
            }
        }
        ValueInfo::default()
    }

    fn sref(&self, r: &'a Ref) -> Option<SRef<'a>> {
        if r.builtin {
            return Some(SRef::Builtin(&r.local));
        }
        self.schema.simple_by_ref(r).map(SRef::User)
    }

    fn value_info(&self, s: SRef<'a>, label: Option<String>) -> ValueInfo {
        let mut info = ValueInfo { type_label: label, ..Default::default() };
        self.collect_values(s, &mut info, 0);
        info
    }

    fn collect_values(&self, s: SRef<'a>, info: &mut ValueInfo, depth: usize) {
        if depth > 20 {
            return;
        }
        match s {
            SRef::Builtin(b) => {
                if info.type_label.is_none() {
                    info.type_label = Some(format!("xs:{b}"));
                }
                if info.builtin.is_none() {
                    info.builtin = Some(b.to_string());
                }
                if b == "boolean" && info.values.is_empty() {
                    info.values = vec!["true".into(), "false".into()];
                }
            }
            SRef::User(u) => {
                if info.type_label.is_none() {
                    info.type_label = u.name.clone();
                }
                match u.variety {
                    SimpleVariety::Restriction => {
                        if info.values.is_empty() && !u.enumeration.is_empty() {
                            info.values = u.enumeration.clone();
                        }
                        for f in &u.facets {
                            if !info.facets.iter().any(|(n, _)| *n == f.0) {
                                info.facets.push(f.clone());
                            }
                        }
                        let base = u.inline.first().map(SRef::User).or_else(|| u.base.first().and_then(|b| self.sref(b)));
                        if let Some(b) = base {
                            let had = info.values.len();
                            self.collect_values(b, info, depth + 1);
                            // Las enumeraciones de un tipo derivado restringen las de su base.
                            if had > 0 {
                                info.values.truncate(had);
                            }
                        }
                    }
                    SimpleVariety::Union => {
                        let mut members: Vec<SRef> = u.base.iter().filter_map(|b| self.sref(b)).collect();
                        members.extend(u.inline.iter().map(SRef::User));
                        for m in members {
                            let mut sub = ValueInfo::default();
                            self.collect_values(m, &mut sub, depth + 1);
                            if info.builtin.is_none() {
                                info.builtin = sub.builtin.clone();
                                info.facets.extend(sub.facets.clone());
                            }
                            for v in sub.values {
                                if !info.values.contains(&v) {
                                    info.values.push(v);
                                }
                            }
                        }
                    }
                    SimpleVariety::List => {
                        info.list = true;
                        let item = u.inline.first().map(SRef::User).or_else(|| u.base.first().and_then(|b| self.sref(b)));
                        if let Some(it) = item {
                            let mut sub = ValueInfo::default();
                            self.collect_values(it, &mut sub, depth + 1);
                            if info.builtin.is_none() {
                                info.builtin = sub.builtin;
                            }
                            if info.values.is_empty() {
                                info.values = sub.values;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Elemento con sus atributos y elementos hijos obligatorios, listo para
    /// insertar. Las líneas interiores llevan sangría relativa con `indent`.
    pub fn skeleton(&self, decl: &ElementDecl, qname: &str, indent: &str) -> String {
        let mut stack = Vec::new();
        self.skeleton_inner(decl, qname, indent, &mut stack)
    }

    fn skeleton_inner(&self, decl: &ElementDecl, qname: &str, indent: &str, stack: &mut Vec<String>) -> String {
        let d = self.schema.resolve_element(decl);
        let mut attrs = String::new();
        for a in self.attributes(d, &[]) {
            if a.required {
                let v = a.fixed.clone().or(a.default.clone()).or_else(|| a.values.first().cloned()).unwrap_or_default();
                attrs.push_str(&format!(" {}=\"{}\"", a.name, crate::edit::escape_attr(&v, '"')));
            }
        }
        let key = format!("{:?}:{}", d.ns, d.name);
        let mut children = Vec::new();
        if stack.len() < 4 && !stack.contains(&key) {
            if let Some(model) = self.content_model(d) {
                stack.push(key);
                let mut req = Vec::new();
                self.required_children(&model, &mut req, 0);
                for c in req.iter().take(30) {
                    // Los hijos llevan el mismo prefijo que el padre, si lo tiene.
                    let child_q = match qname.split_once(':') {
                        Some((p, _)) if c.ns.is_some() => format!("{p}:{}", c.name),
                        _ => c.name.clone(),
                    };
                    children.push(self.skeleton_inner(c, &child_q, indent, stack));
                }
                stack.pop();
            }
        }
        if children.is_empty() {
            let fixed = d.fixed.clone().or(d.default.clone());
            return match fixed {
                Some(v) => format!("<{qname}{attrs}>{}</{qname}>", crate::edit::escape_text(&v)),
                None => format!("<{qname}{attrs}/>"),
            };
        }
        let mut s = format!("<{qname}{attrs}>");
        for c in children {
            for line in c.lines() {
                s.push('\n');
                s.push_str(indent);
                s.push_str(line);
            }
        }
        s.push_str(&format!("\n</{qname}>"));
        s
    }

    /// Elementos obligatorios de un modelo, en orden (en una elección, el primero).
    fn required_children(&self, p: &Particle, out: &mut Vec<ElementDecl>, depth: usize) {
        if depth > 30 || occurs_of(p).min == 0 {
            return;
        }
        let times = occurs_of(p).min.min(3);
        for _ in 0..times {
            match p {
                Particle::Element(e) => {
                    let d = self.schema.resolve_element(e);
                    let d = if d.is_abstract {
                        // Un elemento abstracto se sustituye por su primer miembro.
                        self.subst.get(&(d.ns.clone(), d.name.clone())).and_then(|m| m.iter().find(|m| !m.is_abstract)).copied().unwrap_or(d)
                    } else {
                        d
                    };
                    out.push(d.clone());
                }
                Particle::Compositor { kind: CompositorKind::Choice, items, .. } => {
                    if let Some(first) = items.first() {
                        let mut tmp = Vec::new();
                        self.required_children(&self.force_once(first), &mut tmp, depth + 1);
                        out.extend(tmp);
                    }
                }
                Particle::Compositor { items, .. } => {
                    for i in items {
                        self.required_children(i, out, depth + 1);
                    }
                }
                Particle::GroupRef { reference, .. } => {
                    if let Some(c) = self.schema.group_by_ref(reference).and_then(|g| g.content.as_ref()) {
                        self.required_children(c, out, depth + 1);
                    }
                }
                Particle::Any { .. } => {}
            }
        }
    }

    /// La primera opción de una elección se genera aunque sea opcional.
    fn force_once(&self, p: &Particle) -> Particle {
        let mut p = p.clone();
        let one = Occurs { min: 1, max: Max::Bounded(1) };
        match &mut p {
            Particle::Element(e) => e.occurs = one,
            Particle::Compositor { occurs, .. } | Particle::GroupRef { occurs, .. } | Particle::Any { occurs, .. } => *occurs = one,
        }
        p
    }
}

// ---------------------------------------------------------------------------
// Contexto del cursor en el texto

/// Dónde está el cursor, visto solo desde el texto anterior a él (que puede
/// estar a medio escribir y no ser XML bien formado).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextContext {
    /// En el contenido de un elemento, o escribiendo el nombre tras `<`.
    Content {
        /// Nombres (tal como están escritos) de los elementos abiertos.
        path: Vec<String>,
        /// Hermanos anteriores dentro del elemento abierto.
        siblings: Vec<String>,
        /// Lo escrito del nombre, si se está escribiendo uno tras `<`.
        partial: String,
        partial_start: usize,
        after_lt: bool,
    },
    /// Dentro de una etiqueta de apertura, donde va un nombre de atributo.
    AttrName { path: Vec<String>, present: Vec<String>, partial: String, partial_start: usize },
    /// Dentro del valor de un atributo.
    AttrValue { path: Vec<String>, attr: String, partial: String, partial_start: usize },
    /// En un comentario, una instrucción, una etiqueta de cierre…
    None,
}

/// Espacios de nombres declarados en las etiquetas abiertas (de dentro a fuera).
pub type NsScope = Vec<(Option<String>, String)>;

/// Contexto del cursor y espacios de nombres visibles en él.
pub fn text_context(text: &str, cursor: usize) -> (TextContext, NsScope) {
    let cursor = cursor.min(text.len());
    let t = &text[..cursor];
    let b = t.as_bytes();
    let n = b.len();
    struct Frame {
        name: String,
        ns: NsScope,
        children: Vec<String>,
    }
    let mut stack: Vec<Frame> = Vec::new();
    let mut top_children: Vec<String> = Vec::new();
    let scope = |stack: &Vec<Frame>| -> NsScope { stack.iter().rev().flat_map(|f| f.ns.iter().cloned()).collect() };
    let find = |from: usize, pat: &str| t[from..].find(pat).map(|p| p + from);
    let is_name = |c: u8| !(c.is_ascii_whitespace() || matches!(c, b'<' | b'>' | b'/' | b'=' | b'"' | b'\''));
    let mut i = 0;
    while i < n {
        if b[i] != b'<' {
            i = t[i..].find('<').map(|p| p + i).unwrap_or(n);
            continue;
        }
        let rest = &t[i..];
        if rest.starts_with("<!--") {
            match find(i + 4, "-->") {
                Some(e) => i = e + 3,
                None => return (TextContext::None, scope(&stack)),
            }
        } else if rest.starts_with("<![CDATA[") {
            match find(i + 9, "]]>") {
                Some(e) => i = e + 3,
                None => return (TextContext::None, scope(&stack)),
            }
        } else if rest.starts_with("<?") {
            match find(i + 2, "?>") {
                Some(e) => i = e + 2,
                None => return (TextContext::None, scope(&stack)),
            }
        } else if rest.starts_with("<!") {
            let mut depth = 0i32;
            let mut j = i + 2;
            let mut closed = false;
            while j < n {
                match b[j] {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    b'>' if depth <= 0 => {
                        closed = true;
                        break;
                    }
                    _ => {}
                }
                j += 1;
            }
            if !closed {
                return (TextContext::None, scope(&stack));
            }
            i = j + 1;
        } else if rest.starts_with("</") {
            let Some(e) = find(i, ">") else { return (TextContext::None, scope(&stack)) };
            let name = t[i + 2..e].trim();
            if let Some(pos) = stack.iter().rposition(|f| f.name == name) {
                stack.truncate(pos);
            }
            i = e + 1;
        } else {
            // Etiqueta de apertura
            let ns_start = i + 1;
            let mut j = ns_start;
            while j < n && is_name(b[j]) {
                j += 1;
            }
            let name = t[ns_start..j].to_string();
            if j == n {
                // Escribiendo el nombre del elemento.
                let path = stack.iter().map(|f| f.name.clone()).collect();
                let siblings = stack.last().map(|f| f.children.clone()).unwrap_or_else(|| top_children.clone());
                return (
                    TextContext::Content { path, siblings, partial: name, partial_start: ns_start, after_lt: true },
                    scope(&stack),
                );
            }
            let mut attrs: Vec<(String, String)> = Vec::new();
            let mut closed = None;
            loop {
                while j < n && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= n {
                    break;
                }
                match b[j] {
                    b'>' => {
                        closed = Some(false);
                        j += 1;
                        break;
                    }
                    b'/' => {
                        j += 1;
                        if j < n && b[j] == b'>' {
                            closed = Some(true);
                            j += 1;
                            break;
                        }
                    }
                    _ => {
                        let s = j;
                        while j < n && is_name(b[j]) {
                            j += 1;
                        }
                        let aname = t[s..j].to_string();
                        if j >= n {
                            // Escribiendo un nombre de atributo.
                            let mut path: Vec<String> = stack.iter().map(|f| f.name.clone()).collect();
                            path.push(name);
                            let present = attrs.into_iter().map(|(a, _)| a).collect();
                            let mut sc = scope(&stack);
                            sc.splice(0..0, Vec::new());
                            return (TextContext::AttrName { path, present, partial: aname, partial_start: s }, sc);
                        }
                        while j < n && (b[j].is_ascii_whitespace() || b[j] == b'=') {
                            j += 1;
                        }
                        if j < n && (b[j] == b'"' || b[j] == b'\'') {
                            let q = b[j];
                            let vs = j + 1;
                            match t[vs..].find(q as char) {
                                Some(p) => {
                                    attrs.push((aname, t[vs..vs + p].to_string()));
                                    j = vs + p + 1;
                                }
                                None => {
                                    // Dentro del valor de un atributo.
                                    let mut path: Vec<String> = stack.iter().map(|f| f.name.clone()).collect();
                                    path.push(name);
                                    return (
                                        TextContext::AttrValue { path, attr: aname, partial: t[vs..].to_string(), partial_start: vs },
                                        scope(&stack),
                                    );
                                }
                            }
                        } else if j >= n {
                            return (TextContext::None, scope(&stack));
                        } else if j == s {
                            j += 1;
                        }
                    }
                }
            }
            match closed {
                None => {
                    // Dentro de la etiqueta, tras un espacio: nombre de atributo nuevo.
                    let mut path: Vec<String> = stack.iter().map(|f| f.name.clone()).collect();
                    path.push(name);
                    let present = attrs.into_iter().map(|(a, _)| a).collect();
                    return (TextContext::AttrName { path, present, partial: String::new(), partial_start: n }, scope(&stack));
                }
                Some(self_closing) => {
                    let ns: NsScope = attrs
                        .iter()
                        .filter_map(|(a, v)| {
                            if a == "xmlns" {
                                Some((None, v.clone()))
                            } else {
                                a.strip_prefix("xmlns:").map(|p| (Some(p.to_string()), v.clone()))
                            }
                        })
                        .collect();
                    match stack.last_mut() {
                        Some(f) => f.children.push(name.clone()),
                        None => top_children.push(name.clone()),
                    }
                    if !self_closing {
                        stack.push(Frame { name, ns, children: Vec::new() });
                    }
                    i = j;
                }
            }
        }
    }
    let path = stack.iter().map(|f| f.name.clone()).collect();
    let siblings = stack.last().map(|f| f.children.clone()).unwrap_or(top_children);
    (TextContext::Content { path, siblings, partial: String::new(), partial_start: n, after_lt: false }, scope(&stack))
}

/// Resuelve un nombre escrito (`p:local`) con los espacios de nombres visibles.
/// Para atributos sin prefijo no hay espacio de nombres.
pub fn resolve_qname<'s>(raw: &'s str, scope: &'s NsScope, is_attr: bool) -> (Option<&'s str>, &'s str) {
    match raw.split_once(':') {
        Some((p, l)) => (scope.iter().find(|(q, _)| q.as_deref() == Some(p)).map(|(_, u)| u.as_str()), l),
        None if is_attr => (None, raw),
        None => (scope.iter().find(|(q, _)| q.is_none()).map(|(_, u)| u.as_str()).filter(|u| !u.is_empty()), raw),
    }
}

/// Nombre con el que escribir un elemento de `ns` donde rigen `scope`.
pub fn qualify(ns: Option<&str>, local: &str, scope: &NsScope) -> String {
    let default = scope.iter().find(|(p, _)| p.is_none()).map(|(_, u)| u.as_str()).filter(|u| !u.is_empty());
    if ns == default {
        return local.to_string();
    }
    match ns.and_then(|ns| scope.iter().find(|(p, u)| p.is_some() && u == ns)) {
        Some((Some(p), _)) => format!("{p}:{local}"),
        _ => local.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XSD: &str = include_str!("../../../samples/catalogo.xsd");

    fn schema() -> Schema {
        Schema::from_document(&Document::parse(XSD).unwrap()).unwrap()
    }

    #[test]
    fn finds_declarations_and_children() {
        let s = schema();
        let a = Assist::new(&s);
        let libro = a.decl_for_path(&[(None, "catalogo"), (None, "libro")]).unwrap();
        // Libro vacío: titulo es lo primero y es necesario.
        let kids = a.children(&libro, &[]);
        assert_eq!(kids[0].name, "titulo");
        assert!(kids[0].needed);
        // Con autor ya puesto, titulo debe ir delante (posición 0).
        let kids = a.children(&libro, &[(None, "autor")]);
        let titulo = kids.iter().find(|k| k.name == "titulo").unwrap();
        assert_eq!(titulo.position, 0);
        // Un libro completo admite más autores y las categorías, no otro título.
        // Mientras se escribe (solo se conoce lo anterior): tras «titulo» va «autor».
        let next: Vec<String> = a.insertable_at(&libro, &[(None, "titulo")], 1).into_iter().map(|k| k.name).collect();
        assert_eq!(next, vec!["autor".to_string()]);
        let full = [(None, "titulo"), (None, "autor"), (None, "anio"), (None, "precio")];
        let names: Vec<String> = a.children(&libro, &full).into_iter().map(|k| k.name).collect();
        assert!(names.contains(&"autor".to_string()) && names.contains(&"categorias".to_string()), "{names:?}");
        assert!(!names.contains(&"titulo".to_string()), "{names:?}");
    }

    #[test]
    fn attributes_values_and_skeleton() {
        let s = schema();
        let a = Assist::new(&s);
        let libro = a.decl_for_path(&[(None, "catalogo"), (None, "libro")]).unwrap();
        let attrs = a.attributes(&libro, &[(None, "idioma")]);
        let isbn = attrs.iter().find(|x| x.name == "isbn").unwrap();
        assert!(isbn.required && isbn.present.is_none());
        let disp = attrs.iter().find(|x| x.name == "disponible").unwrap();
        assert_eq!(disp.values, vec!["true", "false"]);
        assert_eq!(attrs.iter().find(|x| x.name == "idioma").unwrap().present, Some(0));
        let precio = a.decl_for_path(&[(None, "catalogo"), (None, "libro"), (None, "precio")]).unwrap();
        assert_eq!(a.attribute_values(&precio, "moneda", None).values, vec!["EUR", "USD", "GBP"]);
        let sk = a.skeleton(&libro, "libro", "  ");
        assert_eq!(sk, "<libro isbn=\"\">\n  <titulo/>\n  <autor/>\n  <anio/>\n  <precio/>\n</libro>");
    }

    #[test]
    fn text_contexts() {
        let x = "<catalogo xmlns:x=\"urn:x\"><editorial id=\"e\"/><libro isbn=\"1\" ";
        let (c, _) = text_context(x, x.len());
        assert_eq!(
            c,
            TextContext::AttrName {
                path: vec!["catalogo".into(), "libro".into()],
                present: vec!["isbn".into()],
                partial: String::new(),
                partial_start: x.len()
            }
        );
        let x = "<catalogo><editorial/><!-- <b> --><li";
        let (c, _) = text_context(x, x.len());
        match c {
            TextContext::Content { path, siblings, partial, after_lt, .. } => {
                assert_eq!(path, vec!["catalogo"]);
                assert_eq!(siblings, vec!["editorial"]);
                assert_eq!(partial, "li");
                assert!(after_lt);
            }
            other => panic!("{other:?}"),
        }
        let x = "<c><precio moneda=\"E";
        let (c, _) = text_context(x, x.len());
        assert!(matches!(c, TextContext::AttrValue { ref attr, ref partial, .. } if attr == "moneda" && partial == "E"));
        let x = "<c><a>texto</a>";
        let (c, sc) = text_context(x, x.len());
        assert!(matches!(c, TextContext::Content { ref siblings, after_lt: false, .. } if siblings == &vec!["a".to_string()]));
        assert!(sc.is_empty());
        assert_eq!(text_context("<c><!-- a", 9).0, TextContext::None);
    }

    #[test]
    fn qualifies_names() {
        let scope: NsScope = vec![(Some("t".into()), "urn:t".into()), (None, "urn:d".into())];
        assert_eq!(qualify(Some("urn:t"), "x", &scope), "t:x");
        assert_eq!(qualify(Some("urn:d"), "x", &scope), "x");
        assert_eq!(resolve_qname("t:x", &scope, false), (Some("urn:t"), "x"));
        assert_eq!(resolve_qname("x", &scope, false), (Some("urn:d"), "x"));
        assert_eq!(resolve_qname("x", &scope, true), (None, "x"));
    }
}
