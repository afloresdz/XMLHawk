//! Validación de documentos XML contra un esquema XSD (XML Schema 1.0).
//!
//! Cubre lo que se usa en la práctica:
//! - modelos de contenido (`sequence`, `choice`, `all`, grupos, `any`,
//!   grupos de sustitución) con cardinalidades;
//! - atributos obligatorios, prohibidos y no declarados, `anyAttribute`;
//! - tipos simples: predefinidos, restricciones con facetas, listas y uniones;
//! - `xsi:type`, `xsi:nil`, elementos y tipos abstractos, valores fijos;
//! - unicidad de `xs:ID` y referencias `xs:IDREF(S)`.
//!
//! Queda fuera por ahora: restricciones de identidad (`key`, `keyref`,
//! `unique`), comprobación de derivaciones bloqueadas y XSD 1.1.

use crate::doc::{Document, NodeId, NodeKind};
use crate::i18n::{l, q};
use crate::tr;
use crate::xsd::*;
use regex::Regex;
use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

pub const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const MAX_ISSUES: usize = 500;

/// Un problema de validación, asociado a un elemento (y quizá a uno de sus atributos).
#[derive(Clone, Debug)]
pub struct Issue {
    pub message: String,
    pub node: NodeId,
    pub attr: Option<usize>,
}

/// Valida el documento. Devuelve la lista de problemas (vacía si es válido).
pub fn validate(doc: &Document, schema: &Schema) -> Vec<Issue> {
    let Some(root) = doc.root_element() else { return Vec::new() };
    let mut v = V::new(doc, schema);
    let n = doc.node(root);
    match schema.global_element(n.name.ns.as_deref(), &n.name.local) {
        Some(decl) => v.element(root, decl, 0),
        None => {
            let msg = match schema.find_element(&n.name.local) {
                Some(d) => tr!("El elemento raíz «{}» no está en el espacio de nombres del esquema: se esperaba {}", "The root element “{}” is not in the schema's namespace: expected {}",
                    n.name.display(),
                    ns_label(d.ns.as_deref())
                ),
                None => {
                    let names: Vec<String> = schema.elements.iter().take(8).map(|e| q(&e.name)).collect();
                    if names.is_empty() {
                        tr!("El esquema no declara ningún elemento global; «{}» no se puede validar", "The schema declares no global elements; “{}” cannot be validated", n.name.display())
                    } else {
                        tr!("El elemento raíz «{}» no está declarado en el esquema. Elementos globales: {}", "The root element “{}” is not declared in the schema. Global elements: {}",
                            n.name.display(),
                            names.join(", ")
                        )
                    }
                }
            };
            v.issue(root, None, msg);
        }
    }
    v.finish()
}

fn ns_label(ns: Option<&str>) -> String {
    match ns {
        Some(u) => q(u),
        None => l("sin espacio de nombres", "no namespace").to_string(),
    }
}

/// Tipo efectivo de un elemento.
#[derive(Clone, Copy)]
enum Ty<'x> {
    Complex(&'x ComplexType),
    Simple(St<'x>),
    AnyType,
}

/// Tipo simple: predefinido o definido en el esquema.
#[derive(Clone, Copy)]
enum St<'x> {
    Builtin(&'x str),
    User(&'x SimpleType),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ws {
    Preserve,
    Replace,
    Collapse,
}

fn normalize(v: &str, ws: Ws) -> String {
    match ws {
        Ws::Preserve => v.to_string(),
        Ws::Replace => v.replace(['\t', '\n', '\r'], " "),
        Ws::Collapse => v.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

struct V<'a> {
    doc: &'a Document,
    schema: &'a Schema,
    issues: Vec<Issue>,
    regexes: RefCell<HashMap<String, Option<Rc<Regex>>>>,
    content_cache: HashMap<usize, Rc<Option<Particle>>>,
    /// Atributos declarados (con los heredados) y comodín de cada tipo complejo.
    attr_cache: HashMap<usize, Rc<AttrInfo>>,
    ids: HashMap<String, NodeId>,
    idrefs: Vec<(String, NodeId, Option<usize>)>,
    reported: HashSet<String>,
    /// Miembros de cada grupo de sustitución (cabeza → elementos globales).
    subst: Rc<SubstMap<'a>>,
    /// Elementos que declaran restricciones de identidad, en orden del documento.
    identity: Vec<(NodeId, Vec<crate::identity::IdentityConstraint>)>,
}

/// Atributos declarados de un tipo complejo (con los heredados) y su comodín.
type AttrInfo = (Vec<AttributeDecl>, Option<Wildcard>);

pub(crate) type SubstMap<'a> = HashMap<(Option<String>, String), Vec<&'a ElementDecl>>;

/// Miembros de cada grupo de sustitución (cabeza → elementos globales),
/// incluidos los miembros de los miembros.
pub(crate) fn substitution_map(schema: &Schema) -> SubstMap<'_> {
    let mut subst: SubstMap = HashMap::new();
    for e in &schema.elements {
        let mut head = e.substitution_group.clone();
        let mut guard = 0;
        while let Some(h) = head {
            guard += 1;
            if guard > 16 {
                break;
            }
            let key = match schema.element_by_ref(&h) {
                Some(hd) => (hd.ns.clone(), hd.name.clone()),
                None => (h.ns.clone(), h.local.clone()),
            };
            subst.entry(key).or_default().push(e);
            head = schema.element_by_ref(&h).and_then(|hd| hd.substitution_group.clone());
        }
    }
    subst
}

impl<'a> V<'a> {
    fn new(doc: &'a Document, schema: &'a Schema) -> Self {
        let subst = substitution_map(schema);
        V {
            doc,
            schema,
            issues: Vec::new(),
            regexes: RefCell::new(HashMap::new()),
            content_cache: HashMap::new(),
            attr_cache: HashMap::new(),
            ids: HashMap::new(),
            idrefs: Vec::new(),
            reported: HashSet::new(),
            subst: Rc::new(subst),
            identity: Vec::new(),
        }
    }

    fn issue(&mut self, node: NodeId, attr: Option<usize>, message: String) {
        if self.issues.len() < MAX_ISSUES {
            self.issues.push(Issue { message, node, attr });
        }
    }

    fn finish(mut self) -> Vec<Issue> {
        let scopes = std::mem::take(&mut self.identity);
        for p in crate::identity::check(self.doc, &scopes) {
            self.issue(p.node, p.attr, p.message);
        }
        let refs = std::mem::take(&mut self.idrefs);
        for (r, node, attr) in refs {
            if !self.ids.contains_key(&r) {
                self.issue(node, attr, tr!("La referencia «{r}» no corresponde a ningún ID del documento", "The reference “{r}” does not match any ID in the document"));
            }
        }
        self.issues
    }

    /// Nombre del elemento tal y como se escribió (sin copiarlo si no lleva prefijo).
    fn name_of(&self, el: NodeId) -> Cow<'a, str> {
        let doc: &'a Document = self.doc;
        let name = &doc.node(el).name;
        match &name.prefix {
            Some(p) if !p.is_empty() => Cow::Owned(format!("{p}:{}", name.local)),
            _ => Cow::Borrowed(name.local.as_str()),
        }
    }

    fn xsi_attr(&self, el: NodeId, local: &str) -> Option<&'a str> {
        self.doc
            .node(el)
            .attributes
            .iter()
            .find(|a| a.name.local == local && a.name.ns.as_deref() == Some(XSI_NS))
            .map(|a| a.value.as_str())
    }

    /// ¿Tiene el elemento texto directo que no sea solo espacio en blanco?
    fn has_text(&self, el: NodeId) -> bool {
        let doc: &'a Document = self.doc;
        doc.node(el).children.iter().map(|&c| doc.node(c)).any(|n| n.kind == NodeKind::Text && !n.text.trim().is_empty())
    }

    /// Texto directo del elemento (sin copiarlo si es un solo nodo de texto).
    fn text_of(&self, el: NodeId) -> Cow<'a, str> {
        let doc: &'a Document = self.doc;
        let mut texts = doc.node(el).children.iter().map(|&c| doc.node(c)).filter(|n| n.kind == NodeKind::Text);
        match (texts.next(), texts.next()) {
            (None, _) => Cow::Borrowed(""),
            (Some(a), None) => Cow::Borrowed(a.text.as_str()),
            (Some(a), Some(b)) => {
                let mut s = String::with_capacity(a.text.len() + b.text.len());
                s.push_str(&a.text);
                s.push_str(&b.text);
                texts.for_each(|n| s.push_str(&n.text));
                Cow::Owned(s)
            }
        }
    }

    // ------------------------------------------------------------------
    // Resolución de tipos

    fn ref_type<'x>(&self, r: &'x Ref) -> Option<Ty<'x>>
    where
        'a: 'x,
    {
        let schema: &'x Schema = self.schema;
        if r.builtin {
            return Some(if r.local == "anyType" { Ty::AnyType } else { Ty::Simple(St::Builtin(&r.local)) });
        }
        if let Some(c) = schema.complex_by_ref(r) {
            return Some(Ty::Complex(c));
        }
        schema.simple_by_ref(r).map(|s| Ty::Simple(St::User(s)))
    }

    /// Tipo del valor de un tipo simple referenciado (o del contenido simple de un tipo complejo).
    fn value_type<'x>(&self, r: &'x Ref, depth: usize) -> Option<St<'x>>
    where
        'a: 'x,
    {
        match self.ref_type(r)? {
            Ty::Simple(s) => Some(s),
            Ty::Complex(c) => self.simple_content_type(c, depth + 1),
            Ty::AnyType => Some(St::Builtin("anySimpleType")),
        }
    }

    fn simple_content_type<'x>(&self, ct: &'x ComplexType, depth: usize) -> Option<St<'x>>
    where
        'a: 'x,
    {
        if depth > 20 {
            return None;
        }
        if let Some(sr) = &ct.simple_restriction {
            return Some(St::User(sr));
        }
        if ct.simple_content {
            return ct.base.as_ref().and_then(|b| self.value_type(b, depth + 1));
        }
        None
    }

    fn decl_type<'x>(&mut self, decl: &'x ElementDecl, el: NodeId) -> Ty<'x>
    where
        'a: 'x,
    {
        if let Some(t) = &decl.inline {
            return match t.as_ref() {
                TypeDef::Complex(c) => Ty::Complex(c),
                TypeDef::Simple(s) => Ty::Simple(St::User(s)),
            };
        }
        if let Some(r) = &decl.type_ref {
            if let Some(t) = self.ref_type(r) {
                return t;
            }
            if self.reported.insert(format!("tipo:{}", r.display)) {
                self.issue(el, None, tr!("El esquema usa el tipo «{}», que no está definido", "The schema uses the type “{}”, which is not defined", r.display));
            }
            return Ty::AnyType;
        }
        // Sin tipo: toma el de la cabeza de su grupo de sustitución.
        if let Some(h) = &decl.substitution_group {
            let schema: &'x Schema = self.schema;
            if let Some(head) = schema.element_by_ref(h) {
                if !std::ptr::eq(head, decl) {
                    return self.decl_type(head, el);
                }
            }
        }
        Ty::AnyType
    }

    fn content_model(&mut self, ct: &ComplexType) -> Rc<Option<Particle>> {
        let key = ct as *const ComplexType as usize;
        if let Some(c) = self.content_cache.get(&key) {
            return c.clone();
        }
        let c = Rc::new(self.schema.effective_content(ct, 0));
        self.content_cache.insert(key, c.clone());
        c
    }

    // ------------------------------------------------------------------
    // Elementos

    fn element(&mut self, el: NodeId, decl: &ElementDecl, depth: usize) {
        if self.issues.len() >= MAX_ISSUES || depth > 300 {
            return;
        }
        let name = self.name_of(el);
        let constraints = &self.schema.resolve_element(decl).constraints;
        if !constraints.is_empty() {
            self.identity.push((el, constraints.clone()));
        }
        if decl.is_abstract {
            self.issue(el, None, tr!("«{name}» está declarado como abstracto: usa uno de los elementos que lo sustituyen", "“{name}” is declared abstract: use one of the elements that substitute it"));
        }
        let mut ty = self.decl_type(decl, el);
        let mut has_xsi_type = false;
        if let Some(xt) = self.xsi_attr(el, "type") {
            has_xsi_type = true;
            let r = self.instance_qname(el, xt);
            match self.xsi_type(&r) {
                Some(t) => ty = t,
                None => {
                    let i = self.attr_index(el, XSI_NS, "type");
                    self.issue(el, i, tr!("xsi:type indica «{xt}», que no está definido en el esquema", "xsi:type refers to “{xt}”, which is not defined in the schema"));
                }
            }
        }
        let nil = matches!(self.xsi_attr(el, "nil").map(str::trim), Some("true") | Some("1"));
        if nil {
            if !decl.nillable {
                let i = self.attr_index(el, XSI_NS, "nil");
                self.issue(el, i, tr!("«{name}» no admite xsi:nil (no está declarado como nillable)", "“{name}” does not allow xsi:nil (it is not declared nillable)"));
            } else if self.doc.element_children(el).next().is_some() || self.has_text(el) {
                self.issue(el, None, tr!("«{name}» tiene xsi:nil=\"true\" y por tanto debe estar vacío", "“{name}” has xsi:nil=\"true\" and must therefore be empty"));
            }
        }
        match ty {
            Ty::AnyType => self.lax_children(el, depth),
            Ty::Simple(st) => {
                let n = self.doc.node(el);
                for (i, a) in n.attributes.iter().enumerate() {
                    if a.name.ns.as_deref() != Some(XSI_NS) && a.name.ns.as_deref() != Some(XML_NS) {
                        self.issue(el, Some(i), tr!("«{name}» es de tipo simple y no admite atributos («{}»)", "“{name}” has a simple type and does not allow attributes (“{}”)", a.name.display()));
                    }
                }
                if let Some(c) = self.doc.element_children(el).next() {
                    self.issue(c, None, tr!("«{name}» es de tipo simple y no puede contener elementos", "“{name}” has a simple type and cannot contain elements"));
                } else if !nil {
                    self.simple_value(el, None, st, decl, &name);
                }
            }
            Ty::Complex(ct) => {
                if ct.is_abstract && !has_xsi_type {
                    self.issue(
                        el,
                        None,
                        tr!("El tipo «{}» de «{name}» es abstracto: indica un tipo concreto con xsi:type", "The type “{}” of “{name}” is abstract: specify a concrete type with xsi:type",
                            ct.name.clone().unwrap_or_default()
                        ),
                    );
                }
                self.attributes(el, ct);
                if nil {
                    return;
                }
                if let Some(st) = self.simple_content_type(ct, 0) {
                    if let Some(c) = self.doc.element_children(el).next() {
                        self.issue(c, None, tr!("«{name}» solo admite texto, no elementos", "“{name}” only allows text, not elements"));
                    } else {
                        self.simple_value(el, None, st, decl, &name);
                    }
                    return;
                }
                if ct.simple_content {
                    return;
                }
                if !ct.mixed && self.has_text(el) {
                    let t: String = self.text_of(el).trim().chars().take(30).collect();
                    self.issue(el, None, tr!("«{name}» solo admite elementos; sobra el texto «{t}»", "“{name}” only allows elements; unexpected text “{t}”"));
                }
                let model = self.content_model(ct);
                self.content(el, (*model).as_ref(), depth);
            }
        }
    }

    /// Tipo indicado con xsi:type.
    fn xsi_type(&self, r: &Ref) -> Option<Ty<'a>> {
        let schema: &'a Schema = self.schema;
        if r.builtin {
            if r.local == "anyType" {
                return Some(Ty::AnyType);
            }
            return static_builtin(&r.local).map(|b| Ty::Simple(St::Builtin(b)));
        }
        if let Some(c) = schema.complex_by_ref(r) {
            return Some(Ty::Complex(c));
        }
        schema.simple_by_ref(r).map(|s| Ty::Simple(St::User(s)))
    }

    /// Copia un `Ref` resuelto con los espacios de nombres del documento.
    fn instance_qname(&self, el: NodeId, v: &str) -> Ref {
        let v = v.trim();
        let (prefix, local) = match v.split_once(':') {
            Some((p, l)) => (Some(p.to_string()), l.to_string()),
            None => (None, v.to_string()),
        };
        let ns = self.doc.in_scope_namespaces(el).into_iter().find(|(p, _)| *p == prefix).map(|(_, u)| u);
        Ref { display: v.to_string(), local, builtin: ns.as_deref() == Some(XSD_NS), ns }
    }

    fn attr_index(&self, el: NodeId, ns: &str, local: &str) -> Option<usize> {
        self.doc
            .node(el)
            .attributes
            .iter()
            .position(|a| a.name.local == local && a.name.ns.as_deref() == Some(ns))
    }

    /// Valida el texto de un elemento de contenido simple.
    fn simple_value(&mut self, el: NodeId, attr: Option<usize>, st: St, decl: &ElementDecl, name: &str) {
        let mut text = self.text_of(el);
        if text.is_empty() {
            if let Some(d) = &decl.default {
                text = Cow::Owned(d.clone());
            }
        }
        if let Some(f) = &decl.fixed {
            if normalize(&text, Ws::Collapse) != normalize(f, Ws::Collapse) {
                self.issue(el, attr, tr!("«{name}» tiene un valor fijo «{f}» y contiene «{}»", "“{name}” has the fixed value “{f}” but contains “{}”", text.trim()));
                return;
            }
        }
        if let Err(e) = self.check_simple(st, &text, el, 0) {
            self.issue(el, attr, tr!("Valor no válido en «{name}»: {e}", "Invalid value in “{name}”: {e}"));
        } else {
            self.track_ids(st, &text, el, attr);
        }
    }

    /// Hijos de un elemento de tipo `anyType`: se validan los que tengan declaración global.
    fn lax_children(&mut self, el: NodeId, depth: usize) {
        let schema = self.schema;
        let kids: Vec<NodeId> = self.doc.element_children(el).collect();
        for c in kids {
            let n = self.doc.node(c);
            if let Some(d) = schema.global_element(n.name.ns.as_deref(), &n.name.local) {
                self.element(c, d, depth + 1);
            } else {
                self.lax_children(c, depth + 1);
            }
        }
    }

    // ------------------------------------------------------------------
    // Atributos

    fn any_attribute(&self, ct: &ComplexType, depth: usize) -> Option<Wildcard> {
        if depth > 16 {
            return None;
        }
        fn from_uses(s: &Schema, uses: &[AttrUse], depth: usize) -> Option<Wildcard> {
            for u in uses {
                match u {
                    AttrUse::Any(w) => return Some(w.clone()),
                    AttrUse::GroupRef(r) if depth < 16 => {
                        if let Some(g) = s.attribute_group_by_ref(r) {
                            if let Some(w) = from_uses(s, &g.attributes, depth + 1) {
                                return Some(w);
                            }
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        if let Some(w) = from_uses(self.schema, &ct.attributes, 0) {
            return Some(w);
        }
        if ct.derivation == Some(Derivation::Extension) {
            if let Some(base) = ct.base.as_ref().and_then(|b| self.schema.complex_by_ref(b)) {
                return self.any_attribute(base, depth + 1);
            }
        }
        None
    }

    fn attributes(&mut self, el: NodeId, ct: &ComplexType) {
        let key = ct as *const ComplexType as usize;
        let info = match self.attr_cache.get(&key) {
            Some(info) => info.clone(),
            None => {
                let info = Rc::new((self.schema.effective_attributes(ct, 0), self.any_attribute(ct, 0)));
                self.attr_cache.insert(key, info.clone());
                info
            }
        };
        let (decls, wildcard) = (&info.0, &info.1);
        let doc: &'a Document = self.doc;
        let attrs = &doc.node(el).attributes;
        if attrs.is_empty() && decls.iter().all(|d| d.use_ != Use::Required) {
            return;
        }
        let name = self.name_of(el);
        let decl_local = |d: &AttributeDecl| d.reference.as_ref().map(|r| r.local.clone()).unwrap_or_else(|| d.name.clone());
        for (i, a) in attrs.iter().enumerate() {
            let ans = a.name.ns.as_deref();
            if ans == Some(XSI_NS) {
                continue;
            }
            let found = decls.iter().find(|d| decl_local(d) == a.name.local && d.ns.as_deref() == ans);
            match found {
                Some(d) if d.use_ == Use::Prohibited => {
                    self.issue(el, Some(i), tr!("El atributo «{}» está prohibido en «{name}»", "The attribute “{}” is prohibited on “{name}”", a.name.display()));
                }
                Some(d) => {
                    if let Some(f) = &d.fixed {
                        if normalize(&a.value, Ws::Collapse) != normalize(f, Ws::Collapse) {
                            self.issue(el, Some(i), tr!("El atributo «{}» tiene el valor fijo «{f}»", "The attribute “{}” has the fixed value “{f}”", a.name.display()));
                            continue;
                        }
                    }
                    let st = match (&d.inline, &d.type_ref) {
                        (Some(s), _) => Some(St::User(s)),
                        (None, Some(r)) => self.value_type(r, 0),
                        (None, None) => None,
                    };
                    if let Some(st) = st {
                        if let Err(e) = self.check_simple(st, &a.value, el, 0) {
                            self.issue(el, Some(i), tr!("Valor no válido en el atributo «{}»: {e}", "Invalid value in the attribute “{}”: {e}", a.name.display()));
                        } else {
                            self.track_ids(st, &a.value, el, Some(i));
                        }
                    } else if let Some(r) = &d.type_ref {
                        if self.reported.insert(format!("tipo:{}", r.display)) {
                            self.issue(el, Some(i), tr!("El esquema usa el tipo «{}», que no está definido", "The schema uses the type “{}”, which is not defined", r.display));
                        }
                    }
                }
                None => {
                    if ans == Some(XML_NS) {
                        continue; // xml:lang, xml:space… siempre se aceptan
                    }
                    let allowed = wildcard.as_ref().is_some_and(|w| w.allows(ans));
                    if !allowed {
                        let mut msg = tr!("El atributo «{}» no está permitido en «{name}»", "The attribute “{}” is not allowed on “{name}”", a.name.display());
                        let names: Vec<String> = decls
                            .iter()
                            .filter(|d| d.use_ != Use::Prohibited)
                            .take(10)
                            .map(|d| q(&d.name))
                            .collect();
                        if !names.is_empty() {
                            msg.push_str(&tr!(". Atributos posibles: {}", ". Allowed attributes: {}", names.join(", ")));
                        }
                        self.issue(el, Some(i), msg);
                    }
                }
            }
        }
        for d in decls {
            if d.use_ == Use::Required {
                let local = decl_local(d);
                let present = attrs.iter().any(|a| a.name.local == local && a.name.ns.as_deref() == d.ns.as_deref());
                if !present {
                    self.issue(el, None, tr!("Falta el atributo obligatorio «{}» en «{name}»", "The required attribute “{}” is missing on “{name}”", d.name));
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Contenido

    fn content(&mut self, el: NodeId, model: Option<&Particle>, depth: usize) {
        let doc = self.doc;
        let schema = self.schema;
        let subst = self.subst.clone();
        let kids: Vec<NodeId> = doc.element_children(el).collect();
        let name = self.name_of(el);
        let Some(p) = model else {
            if let Some(&c) = kids.first() {
                self.issue(c, None, tr!("«{name}» debe estar vacío y contiene el elemento «{}»", "“{name}” must be empty but contains the element “{}”", self.name_of(c)));
            }
            return;
        };
        let names: Vec<(Option<&str>, &str)> = kids
            .iter()
            .map(|&c| (doc.node(c).name.ns.as_deref(), doc.node(c).name.local.as_str()))
            .collect();
        // Primero sin anotar los nombres esperados (lo habitual es que el
        // contenido sea válido); si no lo es, se repite anotándolos.
        let mut sim = Sim::new(&names, schema, &subst);
        let start: BTreeSet<usize> = [0].into_iter().collect();
        let end = sim.step(p, &start);
        let structural_ok = end.contains(&kids.len()) || sim.budget == 0;
        if !structural_ok {
            let mut sim = Sim { record: true, ..Sim::new(&names, schema, &subst) };
            sim.step(p, &start);
            let k = sim.max_pos.min(kids.len());
            let expected = sim.expected.get(&k).map(expected_list).unwrap_or_default();
            if k < kids.len() {
                let msg = tr!("No se esperaba el elemento «{}» aquí.{expected}", "The element “{}” is not expected here.{expected}", self.name_of(kids[k]));
                self.issue(kids[k], None, msg);
            } else {
                self.issue(el, None, tr!("Al contenido de «{name}» le falta algún elemento.{expected}", "The content of “{name}” is incomplete.{expected}"));
            }
        }

        // Cada hijo se valida con la declaración de su nombre en el modelo.
        let mut decls: HashMap<(Option<&str>, &str), &ElementDecl> = HashMap::new();
        let mut wildcards: Vec<&Wildcard> = Vec::new();
        collect_decls(p, schema, &subst, &mut decls, &mut wildcards, 0);
        for (i, &c) in kids.iter().enumerate() {
            if let Some(d) = decls.get(&names[i]).copied() {
                self.element(c, d, depth + 1);
                continue;
            }
            let ns = names[i].0;
            if let Some(w) = wildcards.iter().find(|w| w.allows(ns)) {
                match w.process {
                    Process::Skip => {}
                    Process::Lax | Process::Strict => match schema.global_element(ns, names[i].1) {
                        Some(d) => self.element(c, d, depth + 1),
                        None if w.process == Process::Strict && structural_ok => {
                            self.issue(c, None, tr!("No hay ninguna declaración global para «{}» (comodín estricto)", "There is no global declaration for “{}” (strict wildcard)", self.name_of(c)));
                        }
                        None => {}
                    },
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Tipos simples

    fn track_ids(&mut self, st: St, value: &str, el: NodeId, attr: Option<usize>) {
        match self.builtin_root(st, 0) {
            Some("ID") => {
                let v = value.trim().to_string();
                if let std::collections::hash_map::Entry::Vacant(e) = self.ids.entry(v.clone()) {
                    e.insert(el);
                } else {
                    self.issue(el, attr, tr!("El ID «{v}» está repetido en el documento", "The ID “{v}” is duplicated in the document"));
                }
            }
            Some("IDREF") => self.idrefs.push((value.trim().to_string(), el, attr)),
            Some("IDREFS") => {
                for t in value.split_whitespace() {
                    self.idrefs.push((t.to_string(), el, attr));
                }
            }
            _ => {}
        }
    }

    /// Tipo predefinido del que deriva (por restricción) un tipo simple.
    fn builtin_root<'x>(&self, st: St<'x>, depth: usize) -> Option<&'x str>
    where
        'a: 'x,
    {
        if depth > 30 {
            return None;
        }
        match st {
            St::Builtin(b) => Some(b),
            St::User(u) if u.variety == SimpleVariety::Restriction => {
                let base = self.base_of(u)?;
                self.builtin_root(base, depth + 1)
            }
            St::User(_) => None,
        }
    }

    fn base_of<'x>(&self, u: &'x SimpleType) -> Option<St<'x>>
    where
        'a: 'x,
    {
        u.inline.first().map(St::User).or_else(|| u.base.first().and_then(|b| self.value_type(b, 0)))
    }

    fn whitespace_of(&self, st: St, depth: usize) -> Ws {
        if depth > 30 {
            return Ws::Collapse;
        }
        match st {
            St::Builtin("string") | St::Builtin("anySimpleType") => Ws::Preserve,
            St::Builtin("normalizedString") => Ws::Replace,
            St::Builtin(_) => Ws::Collapse,
            St::User(u) => {
                if u.variety != SimpleVariety::Restriction {
                    return Ws::Collapse;
                }
                if let Some((_, v)) = u.facets.iter().find(|(f, _)| f == "whiteSpace") {
                    return match v.as_str() {
                        "preserve" => Ws::Preserve,
                        "replace" => Ws::Replace,
                        _ => Ws::Collapse,
                    };
                }
                self.base_of(u).map(|b| self.whitespace_of(b, depth + 1)).unwrap_or(Ws::Preserve)
            }
        }
    }

    fn is_list(&self, st: St, depth: usize) -> bool {
        match st {
            St::Builtin(b) => matches!(b, "NMTOKENS" | "IDREFS" | "ENTITIES"),
            St::User(u) => match u.variety {
                SimpleVariety::List => true,
                SimpleVariety::Union => false,
                SimpleVariety::Restriction => depth < 30 && self.base_of(u).is_some_and(|b| self.is_list(b, depth + 1)),
            },
        }
    }

    fn check_simple(&self, st: St, raw: &str, ctx: NodeId, depth: usize) -> Result<(), String> {
        if depth > 30 {
            return Ok(());
        }
        match st {
            St::Builtin(b) => {
                let v = normalize(raw, self.whitespace_of(st, 0));
                check_builtin(b, &v, self.doc, ctx)
            }
            St::User(u) => match u.variety {
                SimpleVariety::Restriction => {
                    if let Some(base) = self.base_of(u) {
                        self.check_simple(base, raw, ctx, depth + 1)?;
                    } else if let Some(b) = u.base.first() {
                        return Err(tr!("el tipo base «{}» no está definido", "the base type “{}” is not defined", b.display));
                    }
                    let ws = self.whitespace_of(st, 0);
                    let v = normalize(raw, ws);
                    let prim = self.builtin_root(st, 0).unwrap_or("string");
                    self.check_facets(u, &v, prim, ws, self.is_list(st, 0))
                }
                SimpleVariety::List => {
                    let item = self.base_of(u);
                    for tok in raw.split_whitespace() {
                        if let Some(it) = item {
                            self.check_simple(it, tok, ctx, depth + 1).map_err(|e| tr!("en el elemento de la lista «{tok}»: {e}", "in the list item “{tok}”: {e}"))?;
                        }
                    }
                    Ok(())
                }
                SimpleVariety::Union => {
                    let mut members: Vec<St> = u.base.iter().filter_map(|b| self.value_type(b, 0)).collect();
                    members.extend(u.inline.iter().map(St::User));
                    if members.is_empty() || members.iter().any(|m| self.check_simple(*m, raw, ctx, depth + 1).is_ok()) {
                        Ok(())
                    } else {
                        let names: Vec<String> = u.base.iter().map(|b| b.display.clone()).collect();
                        let names = if names.is_empty() { l("tipos en línea", "inline types").to_string() } else { names.join(", ") };
                        Err(tr!("«{}» no es válido para ninguno de los tipos de la unión ({names})", "“{}” is not valid for any of the union's member types ({names})", raw.trim()))
                    }
                }
            },
        }
    }

    fn regex(&self, pattern: &str) -> Option<Rc<Regex>> {
        if let Some(r) = self.regexes.borrow().get(pattern) {
            return r.clone();
        }
        let compiled = Regex::new(&xsd_regex_to_rust(pattern)).ok().map(Rc::new);
        self.regexes.borrow_mut().insert(pattern.to_string(), compiled.clone());
        compiled
    }

    fn check_facets(&self, u: &SimpleType, v: &str, prim: &str, ws: Ws, list: bool) -> Result<(), String> {
        let patterns: Vec<&str> = u.facets.iter().filter(|(f, _)| f == "pattern").map(|(_, p)| p.as_str()).collect();
        if !patterns.is_empty() {
            let mut any_compiled = false;
            let mut ok = false;
            for p in &patterns {
                if let Some(re) = self.regex(p) {
                    any_compiled = true;
                    if re.is_match(v) {
                        ok = true;
                        break;
                    }
                }
            }
            if any_compiled && !ok {
                return Err(tr!("«{v}» no cumple el patrón {}", "“{v}” does not match the pattern {}", patterns.join(" | ")));
            }
        }
        if !u.enumeration.is_empty() && !u.enumeration.iter().any(|e| same_value(prim, &normalize(e, ws), v)) {
            let mut list: Vec<String> = u.enumeration.iter().take(12).map(|e| q(e)).collect();
            if u.enumeration.len() > 12 {
                list.push("…".into());
            }
            return Err(tr!("«{v}» no es uno de los valores permitidos: {}", "“{v}” is not one of the allowed values: {}", list.join(", ")));
        }
        for (f, fv) in &u.facets {
            let len = || -> usize {
                if list {
                    v.split_whitespace().count()
                } else if prim == "hexBinary" {
                    v.len() / 2
                } else if prim == "base64Binary" {
                    let n = v.chars().filter(|c| !c.is_whitespace()).count();
                    n / 4 * 3 - v.matches('=').count()
                } else {
                    v.chars().count()
                }
            };
            let unit = if list { l("elementos", "items") } else { l("caracteres", "characters") };
            match f.as_str() {
                "length" => {
                    if let Ok(n) = fv.trim().parse::<usize>() {
                        if len() != n {
                            return Err(tr!("debe tener exactamente {n} {unit} y tiene {}", "must have exactly {n} {unit} and has {}", len()));
                        }
                    }
                }
                "minLength" => {
                    if let Ok(n) = fv.trim().parse::<usize>() {
                        if len() < n {
                            return Err(tr!("debe tener al menos {n} {unit} y tiene {}", "must have at least {n} {unit} and has {}", len()));
                        }
                    }
                }
                "maxLength" => {
                    if let Ok(n) = fv.trim().parse::<usize>() {
                        if len() > n {
                            return Err(tr!("debe tener como mucho {n} {unit} y tiene {}", "must have at most {n} {unit} and has {}", len()));
                        }
                    }
                }
                "minInclusive" | "maxInclusive" | "minExclusive" | "maxExclusive" => {
                    if let Some(ord) = compare(prim, v, fv.trim()) {
                        let bad = match f.as_str() {
                            "minInclusive" => ord == Ordering::Less,
                            "maxInclusive" => ord == Ordering::Greater,
                            "minExclusive" => ord != Ordering::Greater,
                            _ => ord != Ordering::Less,
                        };
                        if bad {
                            let what = match f.as_str() {
                                "minInclusive" => tr!("debe ser mayor o igual que {fv}", "must be greater than or equal to {fv}"),
                                "maxInclusive" => tr!("debe ser menor o igual que {fv}", "must be less than or equal to {fv}"),
                                "minExclusive" => tr!("debe ser mayor que {fv}", "must be greater than {fv}"),
                                _ => tr!("debe ser menor que {fv}", "must be less than {fv}"),
                            };
                            return Err(tr!("«{v}» {what}", "“{v}” {what}"));
                        }
                    }
                }
                "totalDigits" => {
                    if let Ok(n) = fv.trim().parse::<usize>() {
                        let (int, frac) = digits(v);
                        let total = int.trim_start_matches('0').len() + frac.trim_end_matches('0').len();
                        if total > n {
                            return Err(tr!("«{v}» tiene más de {n} dígitos", "“{v}” has more than {n} digits"));
                        }
                    }
                }
                "fractionDigits" => {
                    if let Ok(n) = fv.trim().parse::<usize>() {
                        let (_, frac) = digits(v);
                        if frac.trim_end_matches('0').len() > n {
                            return Err(tr!("«{v}» tiene más de {n} decimales", "“{v}” has more than {n} decimal places"));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Nombre predefinido con vida estática (para tipos indicados con xsi:type).
fn static_builtin(name: &str) -> Option<&'static str> {
    const NAMES: &[&str] = &[
        "anySimpleType", "anyAtomicType", "string", "normalizedString", "token", "language", "Name", "NCName", "ID",
        "IDREF", "IDREFS", "ENTITY", "ENTITIES", "NMTOKEN", "NMTOKENS", "boolean", "decimal", "integer",
        "nonNegativeInteger", "positiveInteger", "nonPositiveInteger", "negativeInteger", "long", "int", "short",
        "byte", "unsignedLong", "unsignedInt", "unsignedShort", "unsignedByte", "float", "double", "date",
        "dateTime", "dateTimeStamp", "time", "gYear", "gYearMonth", "gMonth", "gMonthDay", "gDay", "duration",
        "dayTimeDuration", "yearMonthDuration", "hexBinary", "base64Binary", "anyURI", "QName", "NOTATION",
    ];
    NAMES.iter().copied().find(|n| *n == name)
}

fn expected_list(set: &BTreeSet<String>) -> String {
    if set.is_empty() {
        return String::new();
    }
    let items: Vec<String> = set.iter().take(10).map(|s| q(s)).collect();
    let mut s = match items.len() {
        1 => tr!(" Se esperaba {}", " Expected {}", items[0]),
        _ => tr!(" Se esperaba uno de: {}", " Expected one of: {}", items.join(", ")),
    };
    if set.len() > 10 {
        s.push_str(", …");
    }
    s.push('.');
    s
}

/// Declaraciones de elemento alcanzables en un modelo de contenido, por nombre.
pub(crate) fn collect_decls<'p>(
    p: &'p Particle,
    schema: &'p Schema,
    subst: &'p HashMap<(Option<String>, String), Vec<&'p ElementDecl>>,
    out: &mut HashMap<(Option<&'p str>, &'p str), &'p ElementDecl>,
    wildcards: &mut Vec<&'p Wildcard>,
    depth: usize,
) {
    if depth > 40 {
        return;
    }
    match p {
        Particle::Element(e) => {
            let d = schema.resolve_element(e);
            out.entry((d.ns.as_deref(), d.name.as_str())).or_insert(d);
            if let Some(members) = subst.get(&(d.ns.clone(), d.name.clone())) {
                for m in members {
                    out.entry((m.ns.as_deref(), m.name.as_str())).or_insert(m);
                }
            }
        }
        Particle::Compositor { items, .. } => {
            for i in items {
                collect_decls(i, schema, subst, out, wildcards, depth + 1);
            }
        }
        Particle::GroupRef { reference, .. } => {
            if let Some(c) = schema.group_by_ref(reference).and_then(|g| g.content.as_ref()) {
                collect_decls(c, schema, subst, out, wildcards, depth + 1);
            }
        }
        Particle::Any { wildcard, .. } => wildcards.push(wildcard),
    }
}

/// Simulación del modelo de contenido sobre la secuencia de hijos, como un
/// autómata: cada paso transforma el conjunto de posiciones alcanzables.
pub(crate) struct Sim<'p> {
    pub(crate) names: &'p [(Option<&'p str>, &'p str)],
    pub(crate) schema: &'p Schema,
    pub(crate) subst: &'p HashMap<(Option<String>, String), Vec<&'p ElementDecl>>,
    /// Nombres que se intentaron en cada posición (para los mensajes). Solo
    /// cuenta la posición más lejana, así que no se anotan las anteriores.
    pub(crate) expected: BTreeMap<usize, BTreeSet<String>>,
    /// Anotar `expected` (la validación sí; los ayudantes no lo necesitan).
    pub(crate) record: bool,
    /// Posición más lejana alcanzada.
    pub(crate) max_pos: usize,
    pub(crate) budget: usize,
    pub(crate) depth: usize,
}

impl<'p> Sim<'p> {
    pub(crate) fn new(names: &'p [(Option<&'p str>, &'p str)], schema: &'p Schema, subst: &'p SubstMap<'p>) -> Self {
        Sim { names, schema, subst, expected: BTreeMap::new(), record: false, max_pos: 0, budget: 200_000, depth: 0 }
    }

    /// ¿Acepta el modelo la secuencia completa de nombres?
    pub(crate) fn accepts(&mut self, p: &Particle) -> bool {
        let start: BTreeSet<usize> = [0].into_iter().collect();
        let end = self.step(p, &start);
        end.contains(&self.names.len()) || self.budget == 0
    }
}

pub(crate) fn occurs_of(p: &Particle) -> Occurs {
    match p {
        Particle::Element(e) => e.occurs,
        Particle::Compositor { occurs, .. } | Particle::GroupRef { occurs, .. } | Particle::Any { occurs, .. } => *occurs,
    }
}

impl Sim<'_> {
    pub(crate) fn step(&mut self, p: &Particle, starts: &BTreeSet<usize>) -> BTreeSet<usize> {
        let occ = occurs_of(p);
        let mut result = BTreeSet::new();
        if occ.min == 0 {
            result.extend(starts.iter().copied());
        }
        let max = match occ.max {
            Max::Bounded(m) => m as usize,
            Max::Unbounded => usize::MAX,
        };
        let mut cur = starts.clone();
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut i = 0usize;
        while i < max && !cur.is_empty() && self.budget > 0 {
            i += 1;
            cur = self.once(p, &cur);
            if i >= occ.min as usize {
                result.extend(cur.iter().copied());
                // Repetición sin límite: seguir solo desde posiciones nuevas.
                let fresh: BTreeSet<usize> = cur.difference(&seen).copied().collect();
                seen.extend(cur.iter().copied());
                cur = fresh;
            }
        }
        result
    }

    fn once(&mut self, p: &Particle, starts: &BTreeSet<usize>) -> BTreeSet<usize> {
        self.budget = self.budget.saturating_sub(starts.len().max(1));
        let n = self.names.len();
        let mut out = BTreeSet::new();
        match p {
            Particle::Element(e) => {
                let d = self.schema.resolve_element(e);
                // Sin grupos de sustitución (lo habitual) no hace falta buscar.
                let members = if self.subst.is_empty() { None } else { self.subst.get(&(d.ns.clone(), d.name.clone())) };
                for &pos in starts {
                    if self.record && pos >= self.max_pos {
                        let set = self.expected.entry(pos).or_default();
                        if !set.contains(&d.name) {
                            set.insert(d.name.clone());
                        }
                    }
                    if pos < n {
                        let (cns, cl) = self.names[pos];
                        let hit = (cl == d.name && cns == d.ns.as_deref())
                            || members.is_some_and(|ms| ms.iter().any(|m| m.name == cl && m.ns.as_deref() == cns));
                        if hit {
                            out.insert(pos + 1);
                            self.max_pos = self.max_pos.max(pos + 1);
                        }
                    }
                }
            }
            Particle::Any { wildcard, .. } => {
                for &pos in starts {
                    if self.record && pos >= self.max_pos {
                        self.expected.entry(pos).or_default().insert(l("cualquier elemento", "any element").into());
                    }
                    if pos < n && wildcard.allows(self.names[pos].0) {
                        out.insert(pos + 1);
                        self.max_pos = self.max_pos.max(pos + 1);
                    }
                }
            }
            Particle::GroupRef { reference, .. } => {
                if self.depth < 40 {
                    if let Some(c) = self.schema.group_by_ref(reference).and_then(|g| g.content.as_ref()) {
                        self.depth += 1;
                        out = self.step(c, starts);
                        self.depth -= 1;
                    }
                }
            }
            Particle::Compositor { kind, items, .. } => match kind {
                CompositorKind::Sequence => {
                    let mut cur = starts.clone();
                    for it in items {
                        cur = self.step(it, &cur);
                        if cur.is_empty() {
                            break;
                        }
                    }
                    out = cur;
                }
                CompositorKind::Choice => {
                    for it in items {
                        let r = self.step(it, starts);
                        out.extend(r);
                    }
                }
                CompositorKind::All => {
                    let items: Vec<&Particle> = items.iter().take(64).collect();
                    let required: u64 = items
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| occurs_of(p).min > 0)
                        .fold(0, |m, (i, _)| m | (1 << i));
                    let mut states: BTreeSet<(usize, u64)> = starts.iter().map(|&p| (p, 0)).collect();
                    let mut frontier: Vec<(usize, u64)> = states.iter().copied().collect();
                    while let Some((pos, mask)) = frontier.pop() {
                        if self.budget == 0 {
                            break;
                        }
                        for (i, it) in items.iter().enumerate() {
                            if mask & (1 << i) != 0 {
                                continue;
                            }
                            let single: BTreeSet<usize> = [pos].into_iter().collect();
                            for e in self.once(it, &single) {
                                let st = (e, mask | (1 << i));
                                if states.insert(st) {
                                    frontier.push(st);
                                }
                            }
                        }
                    }
                    out = states.into_iter().filter(|(_, m)| m & required == required).map(|(p, _)| p).collect();
                }
            },
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Tipos predefinidos

fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '·') || ('\u{300}'..='\u{36F}').contains(&c)
}

fn is_ncname(s: &str) -> bool {
    let mut cs = s.chars();
    matches!(cs.next(), Some(c) if is_name_start(c)) && cs.all(is_name_char)
}

fn is_name(s: &str) -> bool {
    let mut cs = s.chars();
    matches!(cs.next(), Some(c) if is_name_start(c) || c == ':') && cs.all(|c| is_name_char(c) || c == ':')
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Parte entera y decimal de un número decimal (sin signo).
fn digits(v: &str) -> (&str, &str) {
    let v = v.trim_start_matches(['+', '-']);
    match v.split_once('.') {
        Some((a, b)) => (a, b),
        None => (v, ""),
    }
}

fn is_decimal(v: &str) -> bool {
    let (int, frac) = digits(v);
    let body = v.trim_start_matches(['+', '-']);
    if v.len() - body.len() > 1 {
        return false;
    }
    (!int.is_empty() || !frac.is_empty())
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.bytes().all(|b| b.is_ascii_digit())
        && (body.contains('.') || !int.is_empty())
}

fn is_integer(v: &str) -> bool {
    let body = v.strip_prefix(['+', '-']).unwrap_or(v);
    is_digits(body)
}

fn parse_float(v: &str) -> Option<f64> {
    match v {
        "INF" | "+INF" => Some(f64::INFINITY),
        "-INF" => Some(f64::NEG_INFINITY),
        "NaN" => Some(f64::NAN),
        _ => {
            let ok = !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'));
            if ok { v.parse().ok() } else { None }
        }
    }
}

fn tz_ok(tz: &str) -> bool {
    if tz.is_empty() || tz == "Z" {
        return true;
    }
    let b = tz.as_bytes();
    tz.len() == 6 && (b[0] == b'+' || b[0] == b'-') && b[3] == b':' && is_digits(&tz[1..3]) && is_digits(&tz[4..6]) && {
        let h: u32 = tz[1..3].parse().unwrap_or(99);
        let m: u32 = tz[4..6].parse().unwrap_or(99);
        h < 14 && m < 60 || (h == 14 && m == 0)
    }
}

/// Separa la zona horaria del final (`Z`, `+01:00`).
fn split_tz(v: &str) -> (&str, &str) {
    if let Some(s) = v.strip_suffix('Z') {
        return (s, "Z");
    }
    if v.len() > 6 {
        let (a, b) = v.split_at(v.len() - 6);
        if (b.starts_with('+') || b.starts_with('-')) && b.as_bytes()[3] == b':' {
            return (a, b);
        }
    }
    (v, "")
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn year_ok(y: &str) -> Option<i64> {
    let body = y.strip_prefix('-').unwrap_or(y);
    if body.len() < 4 || !is_digits(body) || (body.len() > 4 && body.starts_with('0')) {
        return None;
    }
    y.parse().ok()
}

fn date_ok(v: &str) -> bool {
    let neg = v.starts_with('-');
    let body = if neg { &v[1..] } else { v };
    let parts: Vec<&str> = body.split('-').collect();
    if parts.len() != 3 || parts[1].len() != 2 || parts[2].len() != 2 || !is_digits(parts[1]) || !is_digits(parts[2]) {
        return false;
    }
    let y = match year_ok(&format!("{}{}", if neg { "-" } else { "" }, parts[0])) {
        Some(y) => y,
        None => return false,
    };
    let m: u32 = parts[1].parse().unwrap_or(0);
    let d: u32 = parts[2].parse().unwrap_or(0);
    (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)
}

fn time_ok(v: &str) -> bool {
    let b = v.as_bytes();
    if v.len() < 8 || b[2] != b':' || b[5] != b':' || !is_digits(&v[0..2]) || !is_digits(&v[3..5]) || !is_digits(&v[6..8]) {
        return false;
    }
    let frac = &v[8..];
    if !frac.is_empty() && !(frac.starts_with('.') && is_digits(&frac[1..])) {
        return false;
    }
    let h: u32 = v[0..2].parse().unwrap_or(99);
    let m: u32 = v[3..5].parse().unwrap_or(99);
    let s: u32 = v[6..8].parse().unwrap_or(99);
    (h < 24 && m < 60 && s < 60) || (h == 24 && m == 0 && s == 0 && frac.trim_start_matches('.').trim_matches('0').is_empty())
}

fn duration_ok(v: &str) -> bool {
    let body = v.strip_prefix('-').unwrap_or(v);
    let Some(rest) = body.strip_prefix('P') else { return false };
    if rest.is_empty() || rest.ends_with('T') {
        return false;
    }
    let (date, time) = match rest.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };
    fn parts(s: &str, order: &[char], last_frac: bool) -> bool {
        let mut idx = 0;
        let mut num = String::new();
        for c in s.chars() {
            if c.is_ascii_digit() || (c == '.' && last_frac) {
                num.push(c);
                continue;
            }
            let Some(pos) = order[idx..].iter().position(|&o| o == c) else { return false };
            if num.is_empty() || (num.contains('.') && c != *order.last().unwrap()) {
                return false;
            }
            idx += pos + 1;
            num.clear();
        }
        num.is_empty()
    }
    parts(date, &['Y', 'M', 'D'], false) && time.is_none_or(|t| !t.is_empty() && parts(t, &['H', 'M', 'S'], true))
}

/// Comprueba un valor (ya normalizado) contra un tipo predefinido.
fn check_builtin(name: &str, v: &str, doc: &Document, ctx: NodeId) -> Result<(), String> {
    let bad = |what: &str| Err(tr!("«{v}» no es {what}", "“{v}” is not {what}"));
    let int_range = |lo: i128, hi: i128, what: &str| -> Result<(), String> {
        if !is_integer(v) {
            return Err(tr!("«{v}» no es {what}", "“{v}” is not {what}"));
        }
        match v.trim_start_matches('+').parse::<i128>() {
            Ok(n) if n >= lo && n <= hi => Ok(()),
            _ => Err(tr!("«{v}» no es {what} (fuera de rango)", "“{v}” is not {what} (out of range)")),
        }
    };
    match name {
        "string" | "anySimpleType" | "anyType" | "anyURI" | "anyAtomicType" => Ok(()),
        "normalizedString" => {
            if v.contains(['\t', '\n', '\r']) { bad(l("una cadena normalizada (sin tabuladores ni saltos de línea)", "a normalized string (no tabs or line breaks)")) } else { Ok(()) }
        }
        "token" => Ok(()),
        "boolean" => {
            if matches!(v, "true" | "false" | "1" | "0") { Ok(()) } else { bad(l("un valor lógico (true, false, 1 o 0)", "a boolean (true, false, 1 or 0)")) }
        }
        "decimal" => {
            if is_decimal(v) { Ok(()) } else { bad(l("un número decimal", "a decimal number")) }
        }
        "integer" => {
            if is_integer(v) { Ok(()) } else { bad(l("un número entero", "an integer")) }
        }
        "nonNegativeInteger" => int_range(0, i128::MAX, l("un entero mayor o igual que 0", "an integer greater than or equal to 0")),
        "positiveInteger" => int_range(1, i128::MAX, l("un entero mayor que 0", "an integer greater than 0")),
        "nonPositiveInteger" => int_range(i128::MIN, 0, l("un entero menor o igual que 0", "an integer less than or equal to 0")),
        "negativeInteger" => int_range(i128::MIN, -1, l("un entero menor que 0", "an integer less than 0")),
        "long" => int_range(i64::MIN as i128, i64::MAX as i128, l("un entero «long»", "a “long” integer")),
        "int" => int_range(i32::MIN as i128, i32::MAX as i128, l("un entero «int»", "an “int” integer")),
        "short" => int_range(i16::MIN as i128, i16::MAX as i128, l("un entero «short»", "a “short” integer")),
        "byte" => int_range(i8::MIN as i128, i8::MAX as i128, l("un entero «byte»", "a “byte” integer")),
        "unsignedLong" => int_range(0, u64::MAX as i128, l("un entero sin signo «unsignedLong»", "an “unsignedLong” integer")),
        "unsignedInt" => int_range(0, u32::MAX as i128, l("un entero sin signo «unsignedInt»", "an “unsignedInt” integer")),
        "unsignedShort" => int_range(0, u16::MAX as i128, l("un entero sin signo «unsignedShort»", "an “unsignedShort” integer")),
        "unsignedByte" => int_range(0, u8::MAX as i128, l("un entero sin signo «unsignedByte»", "an “unsignedByte” integer")),
        "float" | "double" => {
            if parse_float(v).is_some() { Ok(()) } else { bad(l("un número en coma flotante", "a floating-point number")) }
        }
        "date" => {
            let (d, tz) = split_tz(v);
            if date_ok(d) && tz_ok(tz) { Ok(()) } else { bad(l("una fecha (AAAA-MM-DD)", "a date (YYYY-MM-DD)")) }
        }
        "dateTime" | "dateTimeStamp" => {
            let (dt, tz) = split_tz(v);
            let ok = dt.split_once('T').is_some_and(|(d, t)| date_ok(d) && time_ok(t)) && tz_ok(tz);
            if ok && (name == "dateTime" || !tz.is_empty()) { Ok(()) } else { bad(l("una fecha y hora (AAAA-MM-DDThh:mm:ss)", "a date and time (YYYY-MM-DDThh:mm:ss)")) }
        }
        "time" => {
            let (t, tz) = split_tz(v);
            if time_ok(t) && tz_ok(tz) { Ok(()) } else { bad(l("una hora (hh:mm:ss)", "a time (hh:mm:ss)")) }
        }
        "gYear" => {
            let (y, tz) = split_tz(v);
            if year_ok(y).is_some() && tz_ok(tz) { Ok(()) } else { bad(l("un año (AAAA)", "a year (YYYY)")) }
        }
        "gYearMonth" => {
            let (ym, tz) = split_tz(v);
            let ok = ym.rsplit_once('-').is_some_and(|(y, m)| {
                year_ok(y).is_some() && m.len() == 2 && is_digits(m) && (1..=12).contains(&m.parse::<u32>().unwrap_or(0))
            });
            if ok && tz_ok(tz) { Ok(()) } else { bad(l("un año y mes (AAAA-MM)", "a year and month (YYYY-MM)")) }
        }
        "gMonth" => {
            let (m, tz) = split_tz(v);
            let ok = m.strip_prefix("--").is_some_and(|m| m.len() == 2 && (1..=12).contains(&m.parse::<u32>().unwrap_or(0)));
            if ok && tz_ok(tz) { Ok(()) } else { bad(l("un mes (--MM)", "a month (--MM)")) }
        }
        "gMonthDay" => {
            let (md, tz) = split_tz(v);
            let ok = md.strip_prefix("--").and_then(|r| r.split_once('-')).is_some_and(|(m, d)| {
                let m: u32 = m.parse().unwrap_or(0);
                let d: u32 = d.parse().unwrap_or(0);
                (1..=12).contains(&m) && d >= 1 && d <= days_in_month(2000, m)
            });
            if ok && tz_ok(tz) { Ok(()) } else { bad(l("un mes y día (--MM-DD)", "a month and day (--MM-DD)")) }
        }
        "gDay" => {
            let (d, tz) = split_tz(v);
            let ok = d.strip_prefix("---").is_some_and(|d| d.len() == 2 && (1..=31).contains(&d.parse::<u32>().unwrap_or(0)));
            if ok && tz_ok(tz) { Ok(()) } else { bad(l("un día (---DD)", "a day (---DD)")) }
        }
        "duration" => {
            if duration_ok(v) { Ok(()) } else { bad(l("una duración (p. ej. P1Y2M3DT4H5M6S)", "a duration (e.g. P1Y2M3DT4H5M6S)")) }
        }
        "hexBinary" => {
            if v.len().is_multiple_of(2) && v.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(()) } else { bad(l("un valor hexadecimal", "a hexadecimal value")) }
        }
        "base64Binary" => {
            let s: String = v.chars().filter(|c| !c.is_whitespace()).collect();
            let ok = s.len().is_multiple_of(4) && s.trim_end_matches('=').chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/') && s.len() - s.trim_end_matches('=').len() <= 2;
            if ok { Ok(()) } else { bad(l("un valor en base64", "a base64 value")) }
        }
        "language" => {
            let ok = !v.is_empty()
                && v.split('-').enumerate().all(|(i, p)| {
                    !p.is_empty() && p.len() <= 8 && if i == 0 { p.chars().all(|c| c.is_ascii_alphabetic()) } else { p.chars().all(|c| c.is_ascii_alphanumeric()) }
                });
            if ok { Ok(()) } else { bad(l("un código de idioma (p. ej. es, en-GB)", "a language code (e.g. es, en-GB)")) }
        }
        "Name" => {
            if is_name(v) { Ok(()) } else { bad(l("un nombre XML válido", "a valid XML name")) }
        }
        "NCName" | "ID" | "IDREF" | "ENTITY" => {
            if is_ncname(v) { Ok(()) } else { bad(l("un nombre sin «:» válido (NCName)", "a valid name without “:” (NCName)")) }
        }
        "NMTOKEN" => {
            if !v.is_empty() && v.chars().all(|c| is_name_char(c) || c == ':') { Ok(()) } else { bad(l("un NMTOKEN", "an NMTOKEN")) }
        }
        "NMTOKENS" => {
            if !v.is_empty() && v.split(' ').all(|t| !t.is_empty() && t.chars().all(|c| is_name_char(c) || c == ':')) { Ok(()) } else { bad(l("una lista de NMTOKEN", "a list of NMTOKENs")) }
        }
        "IDREFS" | "ENTITIES" => {
            if !v.is_empty() && v.split(' ').all(is_ncname) { Ok(()) } else { bad(l("una lista de nombres", "a list of names")) }
        }
        "QName" | "NOTATION" => {
            let (prefix, local) = match v.split_once(':') {
                Some((p, l)) => (Some(p), l),
                None => (None, v),
            };
            if !is_ncname(local) || prefix.is_some_and(|p| !is_ncname(p)) {
                return bad(l("un nombre cualificado (prefijo:nombre)", "a qualified name (prefix:name)"));
            }
            if let Some(p) = prefix {
                if p != "xml" && !doc.in_scope_namespaces(ctx).iter().any(|(q, _)| q.as_deref() == Some(p)) {
                    return Err(tr!("el prefijo «{p}» de «{v}» no está declarado", "the prefix “{p}” of “{v}” is not declared"));
                }
            }
            Ok(())
        }
        _ => Ok(()), // tipo desconocido: lo señala la comprobación del esquema
    }
}

/// Tipos predefinidos de XML Schema 1.0 (y alguno de 1.1).
pub fn is_known_builtin(name: &str) -> bool {
    matches!(
        name,
        "anyType" | "anySimpleType" | "anyAtomicType" | "string" | "normalizedString" | "token" | "language" | "Name"
            | "NCName" | "ID" | "IDREF" | "IDREFS" | "ENTITY" | "ENTITIES" | "NMTOKEN" | "NMTOKENS" | "boolean"
            | "decimal" | "integer" | "nonNegativeInteger" | "positiveInteger" | "nonPositiveInteger"
            | "negativeInteger" | "long" | "int" | "short" | "byte" | "unsignedLong" | "unsignedInt"
            | "unsignedShort" | "unsignedByte" | "float" | "double" | "date" | "dateTime" | "dateTimeStamp"
            | "time" | "gYear" | "gYearMonth" | "gMonth" | "gMonthDay" | "gDay" | "duration"
            | "dayTimeDuration" | "yearMonthDuration" | "hexBinary" | "base64Binary" | "anyURI" | "QName"
            | "NOTATION"
    )
}

fn is_numeric(prim: &str) -> bool {
    matches!(
        prim,
        "decimal" | "integer" | "nonNegativeInteger" | "positiveInteger" | "nonPositiveInteger" | "negativeInteger"
            | "long" | "int" | "short" | "byte" | "unsignedLong" | "unsignedInt" | "unsignedShort" | "unsignedByte"
            | "float" | "double"
    )
}

fn compare(prim: &str, a: &str, b: &str) -> Option<Ordering> {
    if is_numeric(prim) {
        let x = parse_float(a)?;
        let y = parse_float(b)?;
        return x.partial_cmp(&y);
    }
    if matches!(prim, "date" | "dateTime" | "time" | "gYear" | "gYearMonth" | "gMonth" | "gMonthDay" | "gDay") {
        let (x, _) = split_tz(a);
        let (y, _) = split_tz(b);
        if x.len() == y.len() {
            return Some(x.cmp(y));
        }
    }
    None
}

fn same_value(prim: &str, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if is_numeric(prim) {
        if let (Some(x), Some(y)) = (parse_float(a), parse_float(b)) {
            return x == y;
        }
    }
    false
}

/// Traduce una expresión regular de XML Schema a la sintaxis de `regex`.
/// Las de XSD están ancladas implícitamente y `^`/`$` son caracteres normales.
pub fn xsd_regex_to_rust(p: &str) -> String {
    let mut out = String::from("^(?:");
    let chars: Vec<char> = p.chars().collect();
    let mut i = 0;
    let mut in_class = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' if i + 1 < chars.len() => {
                let n = chars[i + 1];
                i += 2;
                match n {
                    'i' => out.push_str(if in_class > 0 { r"\p{L}_:" } else { r"[\p{L}_:]" }),
                    'I' => out.push_str(r"[^\p{L}_:]"),
                    'c' => out.push_str(if in_class > 0 { r"\p{L}\p{Nd}._:\-\p{Mn}\p{Mc}" } else { r"[\p{L}\p{Nd}._:\-\p{Mn}\p{Mc}]" }),
                    'C' => out.push_str(r"[^\p{L}\p{Nd}._:\-\p{Mn}\p{Mc}]"),
                    'p' | 'P' if i < chars.len() && chars[i] == '{' => {
                        let end = chars[i..].iter().position(|&c| c == '}').map(|e| i + e).unwrap_or(chars.len() - 1);
                        let name: String = chars[i + 1..end].iter().collect();
                        i = end + 1;
                        let mapped = match name.as_str() {
                            "IsBasicLatin" => Some(r"\x00-\x7F"),
                            "IsLatin-1Supplement" => Some(r"\x80-\xFF"),
                            "IsLatinExtended-A" => Some(r"\x{100}-\x{17F}"),
                            "IsLatinExtended-B" => Some(r"\x{180}-\x{24F}"),
                            "IsGreek" => Some(r"\x{370}-\x{3FF}"),
                            "IsCyrillic" => Some(r"\x{400}-\x{4FF}"),
                            _ => None,
                        };
                        match mapped {
                            Some(range) if in_class > 0 => out.push_str(range),
                            Some(range) => {
                                out.push_str(if n == 'P' { "[^" } else { "[" });
                                out.push_str(range);
                                out.push(']');
                            }
                            None => {
                                out.push('\\');
                                out.push(n);
                                out.push('{');
                                out.push_str(&name);
                                out.push('}');
                            }
                        }
                    }
                    _ => {
                        out.push('\\');
                        out.push(n);
                    }
                }
                continue;
            }
            '[' => {
                // Resta de clases: [a-z-[aeiou]] -> [a-z--[aeiou]]
                if in_class > 0 && out.ends_with('-') {
                    out.push('-');
                }
                in_class += 1;
                out.push('[');
                if i + 1 < chars.len() && chars[i + 1] == '^' {
                    out.push('^');
                    i += 1;
                }
            }
            ']' if in_class > 0 => {
                in_class -= 1;
                out.push(']');
            }
            '^' | '$' if in_class == 0 => {
                out.push('\\');
                out.push(c);
            }
            '&' | '~' if in_class > 0 => {
                // Caracteres con significado especial en clases de `regex`.
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out.push_str(")$");
    out
}

// ---------------------------------------------------------------------------
// Comprobación de un esquema

type CheckType<'f> = dyn Fn(&Ref, NodeId, &mut dyn FnMut(NodeId, String)) + 'f;

/// Problema encontrado en un esquema (en el nodo indicado del documento XSD).
#[derive(Clone, Debug)]
pub struct SchemaIssue {
    pub node: NodeId,
    pub message: String,
}

/// Comprueba que las referencias del esquema principal se resuelven en
/// `all` (el principal más los incluidos e importados).
pub fn check_schema(main: &Schema, all: &Schema) -> Vec<SchemaIssue> {
    let mut out = Vec::new();
    let mut push = |node: NodeId, message: String| {
        if out.len() < MAX_ISSUES {
            out.push(SchemaIssue { node, message });
        }
    };
    let check_type = |r: &Ref, node: NodeId, push: &mut dyn FnMut(NodeId, String)| {
        if r.builtin {
            if !is_known_builtin(&r.local) {
                push(node, tr!("«{}» no es un tipo predefinido de XML Schema", "“{}” is not a built-in XML Schema type", r.display));
            }
        } else if all.complex_by_ref(r).is_none() && all.simple_by_ref(r).is_none() {
            push(node, tr!("No se encuentra el tipo «{}»", "The type “{}” cannot be found", r.display));
        }
    };
    fn walk(p: &Particle, all: &Schema, push: &mut dyn FnMut(NodeId, String), check_type: &CheckType<'_>, depth: usize) {
        if depth > 60 {
            return;
        }
        match p {
            Particle::Element(e) => {
                if let Some(r) = &e.reference {
                    if all.element_by_ref(r).is_none() {
                        push(e.node, tr!("No se encuentra el elemento global «{}»", "The global element “{}” cannot be found", r.display));
                    }
                }
                elem_decl(e, all, push, check_type, depth);
            }
            Particle::Compositor { items, .. } => {
                for i in items {
                    walk(i, all, push, check_type, depth + 1);
                }
            }
            Particle::GroupRef { reference, node, .. } => {
                if all.group_by_ref(reference).is_none() {
                    push(*node, tr!("No se encuentra el grupo «{}»", "The group “{}” cannot be found", reference.display));
                }
            }
            Particle::Any { .. } => {}
        }
    }
    fn elem_decl(e: &ElementDecl, all: &Schema, push: &mut dyn FnMut(NodeId, String), check_type: &CheckType<'_>, depth: usize) {
        if let Some(r) = &e.type_ref {
            check_type(r, e.node, push);
        }
        if let Some(r) = &e.substitution_group {
            if all.element_by_ref(r).is_none() {
                push(e.node, tr!("No se encuentra la cabeza del grupo de sustitución «{}»", "The substitution group head “{}” cannot be found", r.display));
            }
        }
        match e.inline.as_deref() {
            Some(TypeDef::Complex(c)) => complex(c, all, push, check_type, depth + 1),
            Some(TypeDef::Simple(s)) => simple(s, push, check_type),
            None => {}
        }
        for c in &e.constraints {
            if let Some(err) = &c.error {
                push(c.node, err.clone());
            }
            let Some((ns, name)) = &c.refer else { continue };
            match all.identity_constraint(ns.as_deref(), name) {
                Some(k) if k.kind == crate::identity::ConstraintKind::KeyRef => {
                    push(c.node, tr!("«{}» se refiere a «{name}», que es otra keyref: debe ser una key o unique", "“{}” refers to “{name}”, which is another keyref: it must be a key or unique", c.name));
                }
                Some(k) if k.fields.len() != c.fields.len() => {
                    push(c.node, tr!("«{}» tiene {} campos y la clave «{name}» tiene {}", "“{}” has {} fields and the key “{name}” has {}", c.name, c.fields.len(), k.fields.len()));
                }
                Some(_) => {}
                None => push(c.node, tr!("No se encuentra la clave «{name}» a la que se refiere «{}»", "The key “{name}” referred to by “{}” cannot be found", c.name)),
            }
        }
    }
    fn attrs(uses: &[AttrUse], owner: NodeId, all: &Schema, push: &mut dyn FnMut(NodeId, String), check_type: &CheckType<'_>) {
        for u in uses {
            match u {
                AttrUse::Attribute(a) => {
                    if let Some(r) = &a.reference {
                        if all.attribute_by_ref(r).is_none() && r.ns.as_deref() != Some(XML_NS) {
                            push(a.node, tr!("No se encuentra el atributo global «{}»", "The global attribute “{}” cannot be found", r.display));
                        }
                    }
                    if let Some(r) = &a.type_ref {
                        check_type(r, a.node, push);
                    }
                    if let Some(s) = &a.inline {
                        simple(s, push, check_type);
                    }
                }
                AttrUse::GroupRef(r) => {
                    if all.attribute_group_by_ref(r).is_none() {
                        push(owner, tr!("No se encuentra el grupo de atributos «{}»", "The attribute group “{}” cannot be found", r.display));
                    }
                }
                AttrUse::Any(_) => {}
            }
        }
    }
    fn complex(c: &ComplexType, all: &Schema, push: &mut dyn FnMut(NodeId, String), check_type: &CheckType<'_>, depth: usize) {
        if let Some(b) = &c.base {
            check_type(b, c.node, push);
        }
        attrs(&c.attributes, c.node, all, push, check_type);
        if let Some(p) = &c.content {
            walk(p, all, push, check_type, depth + 1);
        }
        if let Some(s) = &c.simple_restriction {
            simple(s, push, check_type);
        }
    }
    fn simple(s: &SimpleType, push: &mut dyn FnMut(NodeId, String), check_type: &CheckType<'_>) {
        for b in &s.base {
            check_type(b, s.node, push);
        }
        for i in &s.inline {
            simple(i, push, check_type);
        }
        for (f, v) in &s.facets {
            if f == "pattern" && Regex::new(&xsd_regex_to_rust(v)).is_err() {
                push(s.node, tr!("El patrón «{v}» no es una expresión regular válida (o usa algo aún no admitido)", "The pattern “{v}” is not a valid regular expression (or uses something not supported yet)"));
            }
        }
    }

    for e in &main.elements {
        elem_decl(e, all, &mut push, &check_type, 0);
    }
    for c in &main.complex_types {
        complex(c, all, &mut push, &check_type, 0);
    }
    for s in &main.simple_types {
        simple(s, &mut push, &check_type);
    }
    for g in &main.groups {
        if let Some(p) = &g.content {
            walk(p, all, &mut push, &check_type, 0);
        }
    }
    for g in &main.attribute_groups {
        attrs(&g.attributes, g.node, all, &mut push, &check_type);
    }
    for a in &main.attributes {
        if let Some(r) = &a.type_ref {
            check_type(r, a.node, &mut push);
        }
    }
    // Nombres globales repetidos
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let comps = main
        .elements
        .iter()
        .map(|e| (l("elemento", "element"), e.name.clone(), e.node))
        .chain(main.complex_types.iter().filter_map(|t| t.name.clone().map(|n| (l("tipo", "type"), n, t.node))))
        .chain(main.simple_types.iter().filter_map(|t| t.name.clone().map(|n| (l("tipo", "type"), n, t.node))))
        .chain(main.groups.iter().map(|g| (l("grupo", "group"), g.name.clone(), g.node)))
        .chain(main.attribute_groups.iter().map(|g| (l("grupo de atributos", "attribute group"), g.name.clone(), g.node)));
    for (kind, name, node) in comps {
        if !seen.insert((kind.to_string(), name.clone())) {
            push(node, tr!("Hay dos componentes globales ({kind}) llamados «{name}»", "There are two global components ({kind}) named “{name}”"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(xsd: &str, xml: &str) -> Vec<String> {
        let sd = Document::parse(xsd).unwrap();
        let schema = Schema::from_document(&sd).unwrap();
        let d = Document::parse(xml).unwrap();
        validate(&d, &schema).into_iter().map(|i| i.message).collect()
    }

    const CAT_XSD: &str = include_str!("../../../samples/catalogo.xsd");
    const CAT_XML: &str = include_str!("../../../samples/catalogo.xml");

    #[test]
    fn sample_catalog_is_valid() {
        let issues = run(CAT_XSD, CAT_XML);
        assert!(issues.is_empty(), "{issues:#?}");
    }

    #[test]
    fn sample_schema_references_resolve() {
        let sd = Document::parse(CAT_XSD).unwrap();
        let s = Schema::from_document(&sd).unwrap();
        let issues = check_schema(&s, &s);
        assert!(issues.is_empty(), "{issues:#?}");
    }

    #[test]
    fn reports_typical_errors_in_catalog() {
        let xml = CAT_XML
            .replace("isbn=\"9788401234567\"", "isbn=\"12345\"") // patrón
            .replace("moneda=\"USD\"", "moneda=\"YEN\"") // enumeración
            .replace("<anio>2021</anio>", "<anio>dos mil</anio>") // gYear
            .replace("version=\"1.2\" ", "") // atributo obligatorio
            .replace("<titulo>Ciencia Abierta</titulo>", "") // falta un elemento
            .replace("disponible=\"false\"", "disponible=\"false\" color=\"rojo\""); // atributo no permitido
        let issues = run(CAT_XSD, &xml);
        let all = issues.join("\n");
        assert!(all.contains("no cumple el patrón"), "{all}");
        assert!(all.contains("«YEN» no es uno de los valores permitidos"), "{all}");
        assert!(all.contains("«dos mil» no es un año"), "{all}");
        assert!(all.contains("Falta el atributo obligatorio «version»"), "{all}");
        assert!(all.contains("No se esperaba el elemento «numero»") && all.contains("«titulo»"), "{all}");
        assert!(all.contains("«color» no está permitido"), "{all}");
        assert_eq!(issues.len(), 6, "{all}");
    }

    #[test]
    fn order_and_missing_content() {
        let xsd = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
          <xs:element name="p"><xs:complexType><xs:sequence>
            <xs:element name="a" type="xs:int"/><xs:element name="b" minOccurs="0" maxOccurs="2"/><xs:element name="c"/>
          </xs:sequence></xs:complexType></xs:element></xs:schema>"#;
        assert!(run(xsd, "<p><a>1</a><b/><b/><c/></p>").is_empty());
        assert!(run(xsd, "<p><a>1</a><c/></p>").is_empty());
        let e = run(xsd, "<p><a>1</a><b/><b/><b/><c/></p>");
        assert!(e[0].contains("No se esperaba el elemento «b»") && e[0].contains("«c»"), "{e:?}");
        let e = run(xsd, "<p><a>1</a></p>");
        assert!(e[0].contains("le falta algún elemento") && e[0].contains("«c»"), "{e:?}");
        let e = run(xsd, "<p><a>x</a><c/></p>");
        assert!(e[0].contains("«x» no es un entero «int»"), "{e:?}");
        let e = run(xsd, "<p>texto<a>1</a><c/></p>");
        assert!(e[0].contains("solo admite elementos"), "{e:?}");
        let e = run(xsd, "<q/>");
        assert!(e[0].contains("no está declarado"), "{e:?}");
    }

    #[test]
    fn all_choice_namespaces_and_wildcards() {
        let xsd = r###"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:t="urn:t" targetNamespace="urn:t" elementFormDefault="qualified">
          <xs:element name="r"><xs:complexType><xs:sequence>
            <xs:element name="todo"><xs:complexType><xs:all><xs:element name="x"/><xs:element name="y" minOccurs="0"/></xs:all></xs:complexType></xs:element>
            <xs:choice><xs:element ref="t:uno"/><xs:element name="dos"/></xs:choice>
            <xs:any namespace="##other" processContents="lax" minOccurs="0"/>
          </xs:sequence><xs:anyAttribute namespace="##other"/></xs:complexType></xs:element>
          <xs:element name="uno" type="xs:string"/>
          <xs:element name="otro" substitutionGroup="t:uno"/>
        </xs:schema>"###;
        let ok = r#"<r xmlns="urn:t" xmlns:o="urn:o" o:extra="1"><todo><y/><x/></todo><otro/><o:cualquiera/></r>"#;
        assert!(run(xsd, ok).is_empty(), "{:?}", run(xsd, ok));
        let e = run(xsd, r#"<r xmlns="urn:t"><todo><y/></todo><dos/></r>"#);
        assert!(e.iter().any(|m| m.contains("le falta") && m.contains("«x»")), "{e:?}");
        let e = run(xsd, r#"<r><todo/></r>"#);
        assert!(e[0].contains("espacio de nombres"), "{e:?}");
        let e = run(xsd, r#"<r xmlns="urn:t" extra="1"><todo><x/></todo><dos/></r>"#);
        assert!(e[0].contains("«extra» no está permitido"), "{e:?}");
    }

    #[test]
    fn simple_types_lists_unions_and_ids() {
        let xsd = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
          <xs:simpleType name="Nota"><xs:restriction base="xs:decimal"><xs:minInclusive value="0"/><xs:maxInclusive value="10"/><xs:fractionDigits value="1"/></xs:restriction></xs:simpleType>
          <xs:simpleType name="Notas"><xs:list itemType="Nota"/></xs:simpleType>
          <xs:simpleType name="Corta"><xs:restriction base="Notas"><xs:maxLength value="3"/></xs:restriction></xs:simpleType>
          <xs:simpleType name="NotaOTexto"><xs:union memberTypes="Nota"><xs:simpleType><xs:restriction base="xs:string"><xs:enumeration value="NP"/></xs:restriction></xs:simpleType></xs:union></xs:simpleType>
          <xs:element name="r"><xs:complexType><xs:sequence>
            <xs:element name="n" type="NotaOTexto" maxOccurs="unbounded"/>
            <xs:element name="l" type="Corta"/>
            <xs:element name="p" maxOccurs="unbounded"><xs:complexType><xs:simpleContent><xs:extension base="xs:string">
              <xs:attribute name="id" type="xs:ID"/><xs:attribute name="ref" type="xs:IDREF"/></xs:extension></xs:simpleContent></xs:complexType></xs:element>
            <xs:element name="d" type="xs:date"/>
          </xs:sequence></xs:complexType></xs:element></xs:schema>"#;
        let ok = r#"<r><n>7.5</n><n>NP</n><l>1 2.5 10</l><p id="a">x</p><p ref="a">y</p><d>2024-02-29</d></r>"#;
        assert!(run(xsd, ok).is_empty(), "{:?}", run(xsd, ok));
        let bad = r#"<r><n>11</n><n>7.55</n><l>1 2 3 4</l><p id="a"/><p id="a" ref="b"/><d>2023-02-29</d></r>"#;
        let e = run(xsd, bad).join("\n");
        assert!(e.contains("«11» no es válido para ninguno de los tipos de la unión"), "{e}");
        assert!(e.contains("«7.55»"), "{e}");
        assert!(e.contains("como mucho 3 elementos"), "{e}");
        assert!(e.contains("El ID «a» está repetido"), "{e}");
        assert!(e.contains("«b» no corresponde a ningún ID"), "{e}");
        assert!(e.contains("«2023-02-29» no es una fecha"), "{e}");
    }

    #[test]
    fn messages_in_english() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let xml = CAT_XML.replace("moneda=\"USD\"", "moneda=\"YEN\"").replace("<titulo>Ciencia Abierta</titulo>", "");
        let all = run(CAT_XSD, &xml).join("\n");
        crate::i18n::set_lang(crate::i18n::Lang::Es);
        assert!(all.contains("“YEN” is not one of the allowed values: “EUR”, “USD”, “GBP”"), "{all}");
        assert!(all.contains("The element “numero” is not expected here. Expected “titulo”."), "{all}");
    }

    #[test]
    fn translates_xsd_regex() {
        let re = Regex::new(&xsd_regex_to_rust(r"[A-Z]{2}\d{3}")).unwrap();
        assert!(re.is_match("AB123") && !re.is_match("xAB123"));
        let re = Regex::new(&xsd_regex_to_rust(r"[a-z-[aeiou]]+")).unwrap();
        assert!(re.is_match("bcd") && !re.is_match("abc"));
        let re = Regex::new(&xsd_regex_to_rust(r"\i\c*")).unwrap();
        assert!(re.is_match("_nombre-1") && !re.is_match("1nombre"));
        let re = Regex::new(&xsd_regex_to_rust(r"\$\d+\^")).unwrap();
        assert!(re.is_match("$12^"));
        let re = Regex::new(&xsd_regex_to_rust(r"$x^")).unwrap();
        assert!(re.is_match("$x^"));
        let re = Regex::new(&xsd_regex_to_rust(r"\p{IsBasicLatin}+")).unwrap();
        assert!(re.is_match("abc") && !re.is_match("ñ"));
    }

    #[test]
    fn detects_unresolved_schema_references() {
        let xsd = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
          <xs:element name="a" type="NoExiste"/>
          <xs:element name="b" type="xs:strin"/>
          <xs:complexType name="T"><xs:sequence><xs:group ref="G"/><xs:element ref="zz"/></xs:sequence></xs:complexType>
          <xs:element name="a"/>
        </xs:schema>"#;
        let d = Document::parse(xsd).unwrap();
        let s = Schema::from_document(&d).unwrap();
        let msgs: Vec<String> = check_schema(&s, &s).into_iter().map(|i| i.message).collect();
        let all = msgs.join("\n");
        assert!(all.contains("No se encuentra el tipo «NoExiste»"), "{all}");
        assert!(all.contains("«xs:strin» no es un tipo predefinido"), "{all}");
        assert!(all.contains("No se encuentra el grupo «G»"), "{all}");
        assert!(all.contains("No se encuentra el elemento global «zz»"), "{all}");
        assert!(all.contains("dos componentes globales (elemento) llamados «a»"), "{all}");
    }

    const LIBRARY: &str = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:t="urn:t" targetNamespace="urn:t" elementFormDefault="qualified">
  <xs:element name="biblioteca">
    <xs:complexType><xs:sequence>
      <xs:element name="autor" maxOccurs="unbounded"><xs:complexType><xs:attribute name="id" type="xs:string"/></xs:complexType></xs:element>
      <xs:element name="libro" maxOccurs="unbounded"><xs:complexType>
        <xs:sequence><xs:element name="isbn" type="xs:string" minOccurs="0"/></xs:sequence>
        <xs:attribute name="autor" type="xs:string" use="required"/>
      </xs:complexType></xs:element>
    </xs:sequence></xs:complexType>
    <xs:key name="claveAutor"><xs:selector xpath="t:autor"/><xs:field xpath="@id"/></xs:key>
    <xs:unique name="isbnUnico"><xs:selector xpath="t:libro"/><xs:field xpath="t:isbn"/></xs:unique>
    <xs:keyref name="refAutor" refer="t:claveAutor"><xs:selector xpath="t:libro"/><xs:field xpath="@autor"/></xs:keyref>
  </xs:element>
</xs:schema>"#;

    #[test]
    fn identity_constraints() {
        crate::i18n::set_lang(crate::i18n::Lang::Es);
        let ok = r#"<biblioteca xmlns="urn:t"><autor id="a1"/><autor id=" a2 "/>
            <libro autor="a1"><isbn>1</isbn></libro><libro autor="a2"/><libro autor="a2"/></biblioteca>"#;
        assert!(run(LIBRARY, ok).is_empty(), "{:?}", run(LIBRARY, ok));
        let bad = r#"<biblioteca xmlns="urn:t"><autor id="a1"/><autor id="a1"/><autor/>
            <libro autor="a1"><isbn>1</isbn></libro><libro autor="a9"><isbn>1</isbn></libro></biblioteca>"#;
        let issues = run(LIBRARY, bad);
        assert_eq!(issues.len(), 4, "{issues:#?}");
        assert!(issues.iter().any(|m| m.contains("Valor repetido «a1» para la clave «claveAutor»")), "{issues:#?}");
        assert!(issues.iter().any(|m| m.contains("Falta el campo «@id» de la clave «claveAutor»")), "{issues:#?}");
        assert!(issues.iter().any(|m| m.contains("Valor repetido «1» para la restricción única «isbnUnico»")), "{issues:#?}");
        assert!(issues.iter().any(|m| m.contains("El valor «a9» de «refAutor» no corresponde a ninguna clave «claveAutor»")), "{issues:#?}");
        // La marca va en el atributo de la clave.
        let doc = Document::parse(bad).unwrap();
        let schema = Schema::from_document(&Document::parse(LIBRARY).unwrap()).unwrap();
        let dup = validate(&doc, &schema).into_iter().find(|i| i.message.contains("repetido «a1»")).unwrap();
        assert_eq!(dup.attr, Some(0));
        // Comprobación del propio esquema.
        let s = Schema::from_document(&Document::parse(LIBRARY).unwrap()).unwrap();
        assert!(check_schema(&s, &s).is_empty());
        let broken = LIBRARY.replace("refer=\"t:claveAutor\"", "refer=\"t:otra\"").replace("xpath=\"@id\"", "xpath=\"x:id\"");
        let s = Schema::from_document(&Document::parse(&broken).unwrap()).unwrap();
        let msgs: Vec<String> = check_schema(&s, &s).into_iter().map(|i| i.message).collect();
        assert!(msgs.iter().any(|m| m.contains("No se encuentra la clave «otra»")), "{msgs:#?}");
        assert!(msgs.iter().any(|m| m.contains("el prefijo «x» no está declarado")), "{msgs:#?}");
    }
}
