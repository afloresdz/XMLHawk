//! Modelo de esquemas XML Schema (XSD) para la vista de diagrama.
//!
//! Se construye a partir de un [`Document`] ya analizado, así cada
//! componente recuerda el nodo del que salió y se puede saltar a su texto.
//! El árbol del diagrama ([`DNode`]) se expande bajo demanda para que los
//! esquemas grandes o recursivos no exploten.

use crate::identity::{parse_path, ConstraintKind, IdPath, IdentityConstraint};
use crate::doc::{Document, NodeId};

pub const XSD_NS: &str = "http://www.w3.org/2001/XMLSchema";

/// Número máximo de apariciones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Max {
    Bounded(u32),
    Unbounded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occurs {
    pub min: u32,
    pub max: Max,
}

impl Default for Occurs {
    fn default() -> Self {
        Occurs { min: 1, max: Max::Bounded(1) }
    }
}

impl Occurs {
    pub fn is_optional(&self) -> bool {
        self.min == 0
    }
    pub fn is_repeating(&self) -> bool {
        !matches!(self.max, Max::Bounded(0) | Max::Bounded(1))
    }
    pub fn is_default(&self) -> bool {
        *self == Occurs::default()
    }
    /// Texto tipo `0..∞`.
    pub fn label(&self) -> String {
        let max = match self.max {
            Max::Bounded(n) => n.to_string(),
            Max::Unbounded => "∞".to_string(),
        };
        format!("{}..{}", self.min, max)
    }
}

/// Referencia a un tipo o componente por nombre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref {
    /// Nombre tal como aparece (`tns:Libro`, `xs:string`).
    pub display: String,
    /// Nombre local, para buscarlo.
    pub local: String,
    /// `true` si es un tipo predefinido de XML Schema (`xs:string`, `xs:int`…).
    pub builtin: bool,
    /// Espacio de nombres al que apunta el prefijo.
    pub ns: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ElementDecl {
    pub name: String,
    pub reference: Option<Ref>,
    pub type_ref: Option<Ref>,
    pub inline: Option<Box<TypeDef>>,
    pub occurs: Occurs,
    pub doc: Option<String>,
    pub default: Option<String>,
    pub fixed: Option<String>,
    pub is_abstract: bool,
    pub nillable: bool,
    /// Declarado en el nivel superior del esquema.
    pub global: bool,
    /// Espacio de nombres del elemento en los documentos (según `form`).
    pub ns: Option<String>,
    pub substitution_group: Option<Ref>,
    /// `xs:unique`, `xs:key` y `xs:keyref` declarados en el elemento.
    pub constraints: Vec<IdentityConstraint>,
    /// Archivo del que viene (0: el esquema principal; ver [`Schema::from_document_src`]).
    pub src: u16,
    pub node: NodeId,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum TypeDef {
    Complex(ComplexType),
    Simple(SimpleType),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Derivation {
    Extension,
    Restriction,
}

#[derive(Clone, Debug, Default)]
pub struct ComplexType {
    pub name: Option<String>,
    pub content: Option<Particle>,
    pub attributes: Vec<AttrUse>,
    pub base: Option<Ref>,
    pub derivation: Option<Derivation>,
    pub mixed: bool,
    pub simple_content: bool,
    pub is_abstract: bool,
    pub doc: Option<String>,
    /// Facetas de `simpleContent/restriction`.
    pub simple_restriction: Option<Box<SimpleType>>,
    pub ns: Option<String>,
    /// Archivo del que viene (0: el esquema principal; ver [`Schema::from_document_src`]).
    pub src: u16,
    pub node: NodeId,
}

/// Cómo se validan los nodos aceptados por un comodín.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Process {
    #[default]
    Strict,
    Lax,
    Skip,
}

/// Comodín `xs:any` / `xs:anyAttribute`.
#[derive(Clone, Debug, Default)]
pub struct Wildcard {
    /// `##any`, `##other`, `##local`, `##targetNamespace` o una lista de URI.
    pub namespace: String,
    pub process: Process,
    /// Espacio de nombres del esquema donde se declaró.
    pub target_ns: Option<String>,
}

impl Wildcard {
    /// ¿Acepta un nodo en este espacio de nombres?
    pub fn allows(&self, ns: Option<&str>) -> bool {
        let tns = self.target_ns.as_deref();
        let ns_s = ns.unwrap_or("");
        match self.namespace.trim() {
            "" | "##any" => true,
            "##other" => ns.is_some() && ns != tns,
            list => list.split_whitespace().any(|t| match t {
                "##local" => ns.is_none(),
                "##targetNamespace" => ns == tns,
                uri => uri == ns_s,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositorKind {
    Sequence,
    Choice,
    All,
}

impl CompositorKind {
    pub fn label(&self) -> &'static str {
        match self {
            CompositorKind::Sequence => crate::i18n::l("secuencia", "sequence"),
            CompositorKind::Choice => crate::i18n::l("elección", "choice"),
            CompositorKind::All => crate::i18n::l("todos", "all"),
        }
    }
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Particle {
    Element(ElementDecl),
    Compositor { kind: CompositorKind, occurs: Occurs, items: Vec<Particle>, node: NodeId },
    GroupRef { reference: Ref, occurs: Occurs, node: NodeId },
    Any { occurs: Occurs, namespace: String, wildcard: Wildcard, node: NodeId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Optional,
    Required,
    Prohibited,
}

#[derive(Clone, Debug)]
pub struct AttributeDecl {
    pub name: String,
    pub reference: Option<Ref>,
    pub type_ref: Option<Ref>,
    pub inline: Option<SimpleType>,
    pub use_: Use,
    pub default: Option<String>,
    pub fixed: Option<String>,
    pub doc: Option<String>,
    /// Espacio de nombres del atributo en los documentos (según `form`).
    pub ns: Option<String>,
    /// Archivo del que viene (0: el esquema principal; ver [`Schema::from_document_src`]).
    pub src: u16,
    pub node: NodeId,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum AttrUse {
    Attribute(AttributeDecl),
    GroupRef(Ref),
    Any(Wildcard),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimpleVariety {
    Restriction,
    List,
    Union,
}

#[derive(Clone, Debug)]
pub struct SimpleType {
    pub name: Option<String>,
    pub variety: SimpleVariety,
    /// Tipo base (restricción), tipo de los elementos (lista) o tipos miembro (unión).
    pub base: Vec<Ref>,
    /// Facetas: `(nombre, valor)`, p. ej. `("maxLength", "20")`.
    pub facets: Vec<(String, String)>,
    pub enumeration: Vec<String>,
    /// Tipos simples en línea: base de la restricción, tipo de la lista o miembros de la unión.
    pub inline: Vec<SimpleType>,
    pub doc: Option<String>,
    pub ns: Option<String>,
    /// Archivo del que viene (0: el esquema principal; ver [`Schema::from_document_src`]).
    pub src: u16,
    pub node: NodeId,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub content: Option<Particle>,
    pub doc: Option<String>,
    pub ns: Option<String>,
    /// Archivo del que viene (0: el esquema principal; ver [`Schema::from_document_src`]).
    pub src: u16,
    pub node: NodeId,
}

#[derive(Clone, Debug)]
pub struct AttributeGroup {
    pub name: String,
    pub attributes: Vec<AttrUse>,
    pub doc: Option<String>,
    pub ns: Option<String>,
    /// Archivo del que viene (0: el esquema principal; ver [`Schema::from_document_src`]).
    pub src: u16,
    pub node: NodeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncludeKind {
    Include,
    Import,
    Redefine,
    Override,
}

/// Esquema incluido o importado.
#[derive(Clone, Debug)]
pub struct Include {
    pub kind: IncludeKind,
    pub location: Option<String>,
    pub namespace: Option<String>,
    pub node: NodeId,
}

/// Esquema completo.
#[derive(Clone, Debug, Default)]
pub struct Schema {
    pub target_ns: Option<String>,
    pub elements: Vec<ElementDecl>,
    pub complex_types: Vec<ComplexType>,
    pub simple_types: Vec<SimpleType>,
    pub groups: Vec<Group>,
    pub attribute_groups: Vec<AttributeGroup>,
    pub attributes: Vec<AttributeDecl>,
    /// `xs:include`, `xs:import`…
    pub includes: Vec<Include>,
    pub doc: Option<String>,
}

/// ¿Es el documento un esquema XSD?
pub fn is_schema(doc: &Document) -> bool {
    doc.root_element()
        .map(|r| {
            let n = doc.node(r);
            n.name.local == "schema" && n.name.ns.as_deref() == Some(XSD_NS)
        })
        .unwrap_or(false)
}

/// Texto de `xs:documentation` sin la sangría del archivo, pero con sus saltos
/// de línea (listas de códigos, párrafos). Las líneas en blanco seguidas se
/// quedan en una, y se quitan las del principio y el final.
pub fn clean_documentation(raw: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !l.is_empty() || out.last().is_some_and(|x: &String| !x.is_empty()) {
            out.push(l);
        }
    }
    while out.last().is_some_and(|x| x.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

struct Ctx<'a> {
    doc: &'a Document,
    src: u16,
    target_ns: Option<String>,
    elem_qualified: bool,
    attr_qualified: bool,
}

impl<'a> Ctx<'a> {
    fn attr(&self, id: NodeId, name: &str) -> Option<&'a str> {
        self.doc
            .node(id)
            .attributes
            .iter()
            .find(|a| a.name.local == name && a.name.ns.is_none())
            .map(|a| a.value.as_str())
    }

    fn xs_children(&self, id: NodeId) -> Vec<(NodeId, &'a str)> {
        self.doc
            .element_children(id)
            .filter(|&c| self.doc.node(c).name.ns.as_deref() == Some(XSD_NS))
            .map(|c| (c, self.doc.node(c).name.local.as_str()))
            .collect()
    }

    fn reference(&self, id: NodeId, value: &str) -> Ref {
        let (prefix, local) = match value.split_once(':') {
            Some((p, l)) => (Some(p.to_string()), l.to_string()),
            None => (None, value.to_string()),
        };
        let ns = self
            .doc
            .in_scope_namespaces(id)
            .into_iter()
            .find(|(p, _)| *p == prefix)
            .map(|(_, u)| u);
        Ref { display: value.trim().to_string(), local: local.trim().to_string(), builtin: ns.as_deref() == Some(XSD_NS), ns }
    }

    fn ref_attr(&self, id: NodeId, name: &str) -> Option<Ref> {
        self.attr(id, name).map(|v| self.reference(id, v))
    }

    fn occurs(&self, id: NodeId) -> Occurs {
        let min = self.attr(id, "minOccurs").and_then(|v| v.trim().parse().ok()).unwrap_or(1);
        let max = match self.attr(id, "maxOccurs").map(str::trim) {
            Some("unbounded") => Max::Unbounded,
            Some(v) => Max::Bounded(v.parse().unwrap_or(1)),
            None => Max::Bounded(1),
        };
        Occurs { min, max }
    }

    fn documentation(&self, id: NodeId) -> Option<String> {
        for (c, name) in self.xs_children(id) {
            if name == "annotation" {
                for (d, dn) in self.xs_children(c) {
                    if dn == "documentation" {
                        let text = clean_documentation(&self.all_text(d));
                        if !text.is_empty() {
                            return Some(text);
                        }
                    }
                }
            }
        }
        None
    }

    fn all_text(&self, id: NodeId) -> String {
        let mut s = String::new();
        for &c in &self.doc.node(id).children {
            let n = self.doc.node(c);
            if n.is_element() {
                s.push_str(&self.all_text(c));
            } else if n.kind == crate::doc::NodeKind::Text {
                s.push_str(&n.text);
            }
        }
        s
    }

    /// `xs:unique`, `xs:key` o `xs:keyref`, con sus prefijos ya resueltos.
    fn identity_constraint(&self, id: NodeId, kind: &str) -> IdentityConstraint {
        let kind = match kind {
            "key" => ConstraintKind::Key,
            "keyref" => ConstraintKind::KeyRef,
            _ => ConstraintKind::Unique,
        };
        let mut error = None;
        let mut parse = |c: NodeId, field: bool| -> (String, IdPath) {
            let text = self.attr(c, "xpath").unwrap_or_default().to_string();
            let scope = self.doc.in_scope_namespaces(c);
            let resolve = |p: &str| scope.iter().find(|(px, _)| px.as_deref() == Some(p)).map(|(_, u)| u.clone());
            match parse_path(&text, field, &resolve) {
                Ok(p) => (text, p),
                Err(e) => {
                    error.get_or_insert(e);
                    (text, IdPath::default())
                }
            }
        };
        let mut selector = (String::new(), IdPath::default());
        let mut fields = Vec::new();
        for (c, n) in self.xs_children(id) {
            match n {
                "selector" => selector = parse(c, false),
                "field" => fields.push(parse(c, true)),
                _ => {}
            }
        }
        let name = self.attr(id, "name").unwrap_or_default().to_string();
        if fields.is_empty() {
            error.get_or_insert(crate::tr!("La restricción «{name}» no tiene ningún xs:field", "The constraint “{name}” has no xs:field"));
        }
        if selector.0.is_empty() {
            error.get_or_insert(crate::tr!("La restricción «{name}» no tiene xs:selector", "The constraint “{name}” has no xs:selector"));
        }
        IdentityConstraint {
            kind,
            name,
            ns: self.target_ns.clone(),
            refer: self.attr(id, "refer").map(|r| {
                let r = self.reference(id, r);
                (r.ns, r.local)
            }),
            selector: selector.1,
            selector_text: selector.0,
            field_texts: fields.iter().map(|f| f.0.clone()).collect(),
            fields: fields.into_iter().map(|f| f.1).collect(),
            error,
            doc: self.documentation(id),
            src: self.src,
            node: id,
        }
    }

    fn element(&self, id: NodeId) -> ElementDecl {
        let mut inline = None;
        for (c, name) in self.xs_children(id) {
            match name {
                "complexType" => inline = Some(Box::new(TypeDef::Complex(self.complex_type(c)))),
                "simpleType" => inline = Some(Box::new(TypeDef::Simple(self.simple_type(c)))),
                _ => {}
            }
        }
        let reference = self.ref_attr(id, "ref");
        let global = self.doc.node(id).depth == 2;
        let qualified = match self.attr(id, "form") {
            Some("qualified") => true,
            Some("unqualified") => false,
            _ => self.elem_qualified,
        };
        let ns = if global || qualified { self.target_ns.clone() } else { None };
        ElementDecl {
            name: self
                .attr(id, "name")
                .map(str::to_string)
                .or_else(|| reference.as_ref().map(|r| r.local.clone()))
                .unwrap_or_default(),
            reference,
            type_ref: self.ref_attr(id, "type"),
            inline,
            occurs: self.occurs(id),
            doc: self.documentation(id),
            default: self.attr(id, "default").map(str::to_string),
            fixed: self.attr(id, "fixed").map(str::to_string),
            is_abstract: self.attr(id, "abstract") == Some("true"),
            nillable: self.attr(id, "nillable") == Some("true"),
            global,
            ns,
            substitution_group: self.ref_attr(id, "substitutionGroup"),
            constraints: self
                .xs_children(id)
                .into_iter()
                .filter(|(_, n)| matches!(*n, "unique" | "key" | "keyref"))
                .map(|(c, n)| self.identity_constraint(c, n))
                .collect(),
            src: self.src,
            node: id,
        }
    }

    fn particle(&self, id: NodeId, name: &str) -> Option<Particle> {
        Some(match name {
            "element" => Particle::Element(self.element(id)),
            "sequence" | "choice" | "all" => Particle::Compositor {
                kind: match name {
                    "sequence" => CompositorKind::Sequence,
                    "choice" => CompositorKind::Choice,
                    _ => CompositorKind::All,
                },
                occurs: self.occurs(id),
                items: self
                    .xs_children(id)
                    .into_iter()
                    .filter_map(|(c, n)| self.particle(c, n))
                    .collect(),
                node: id,
            },
            "group" => Particle::GroupRef {
                reference: self.ref_attr(id, "ref")?,
                occurs: self.occurs(id),
                node: id,
            },
            "any" => Particle::Any {
                occurs: self.occurs(id),
                namespace: self.attr(id, "namespace").unwrap_or("##any").to_string(),
                wildcard: self.wildcard(id),
                node: id,
            },
            _ => return None,
        })
    }

    fn attr_uses(&self, id: NodeId) -> Vec<AttrUse> {
        let mut out = Vec::new();
        for (c, name) in self.xs_children(id) {
            match name {
                "attribute" => out.push(AttrUse::Attribute(self.attribute(c))),
                "attributeGroup" => {
                    if let Some(r) = self.ref_attr(c, "ref") {
                        out.push(AttrUse::GroupRef(r));
                    }
                }
                "anyAttribute" => out.push(AttrUse::Any(self.wildcard(c))),
                _ => {}
            }
        }
        out
    }

    fn wildcard(&self, id: NodeId) -> Wildcard {
        Wildcard {
            namespace: self.attr(id, "namespace").unwrap_or("##any").to_string(),
            process: match self.attr(id, "processContents") {
                Some("lax") => Process::Lax,
                Some("skip") => Process::Skip,
                _ => Process::Strict,
            },
            target_ns: self.target_ns.clone(),
        }
    }

    fn attribute(&self, id: NodeId) -> AttributeDecl {
        let reference = self.ref_attr(id, "ref");
        let global = self.doc.node(id).depth == 2;
        let qualified = match self.attr(id, "form") {
            Some("qualified") => true,
            Some("unqualified") => false,
            _ => self.attr_qualified,
        };
        let ns = if let Some(r) = &reference {
            r.ns.clone()
        } else if global || qualified {
            self.target_ns.clone()
        } else {
            None
        };
        AttributeDecl {
            name: self
                .attr(id, "name")
                .map(str::to_string)
                .or_else(|| reference.as_ref().map(|r| r.display.clone()))
                .unwrap_or_default(),
            reference,
            type_ref: self.ref_attr(id, "type"),
            inline: self.xs_children(id).into_iter().find(|(_, n)| *n == "simpleType").map(|(c, _)| self.simple_type(c)),
            use_: match self.attr(id, "use") {
                Some("required") => Use::Required,
                Some("prohibited") => Use::Prohibited,
                _ => Use::Optional,
            },
            default: self.attr(id, "default").map(str::to_string),
            fixed: self.attr(id, "fixed").map(str::to_string),
            doc: self.documentation(id),
            ns,
            src: self.src,
            node: id,
        }
    }

    fn complex_type(&self, id: NodeId) -> ComplexType {
        let mut ct = ComplexType {
            name: self.attr(id, "name").map(str::to_string),
            mixed: self.attr(id, "mixed") == Some("true"),
            is_abstract: self.attr(id, "abstract") == Some("true"),
            doc: self.documentation(id),
            ns: self.target_ns.clone(),
            src: self.src,
            node: id,
            ..Default::default()
        };
        ct.attributes = self.attr_uses(id);
        for (c, name) in self.xs_children(id) {
            match name {
                "sequence" | "choice" | "all" | "group" => ct.content = self.particle(c, name),
                "simpleContent" | "complexContent" => {
                    ct.simple_content = name == "simpleContent";
                    if self.attr(c, "mixed") == Some("true") {
                        ct.mixed = true;
                    }
                    for (d, dn) in self.xs_children(c) {
                        if dn == "extension" || dn == "restriction" {
                            ct.derivation = Some(if dn == "extension" {
                                Derivation::Extension
                            } else {
                                Derivation::Restriction
                            });
                            ct.base = self.ref_attr(d, "base");
                            ct.attributes.extend(self.attr_uses(d));
                            if ct.simple_content && dn == "restriction" {
                                // Las facetas de la restricción se leen como un tipo simple.
                                let mut st = self.simple_type(c);
                                st.name = None;
                                ct.simple_restriction = Some(Box::new(st));
                            }
                            for (e, en) in self.xs_children(d) {
                                if let Some(p) = self.particle(e, en) {
                                    ct.content = Some(p);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        ct
    }

    fn simple_type(&self, id: NodeId) -> SimpleType {
        let mut st = SimpleType {
            name: self.attr(id, "name").map(str::to_string),
            variety: SimpleVariety::Restriction,
            base: Vec::new(),
            facets: Vec::new(),
            enumeration: Vec::new(),
            inline: Vec::new(),
            doc: self.documentation(id),
            ns: self.target_ns.clone(),
            src: self.src,
            node: id,
        };
        for (c, name) in self.xs_children(id) {
            match name {
                "restriction" => {
                    st.variety = SimpleVariety::Restriction;
                    st.base.extend(self.ref_attr(c, "base"));
                    for (f, fname) in self.xs_children(c) {
                        let value = self.attr(f, "value").unwrap_or_default().to_string();
                        match fname {
                            "enumeration" => st.enumeration.push(value),
                            "simpleType" => st.inline.push(self.simple_type(f)),
                            "annotation" | "attribute" | "attributeGroup" | "anyAttribute" => {}
                            _ => st.facets.push((fname.to_string(), value)),
                        }
                    }
                }
                "list" => {
                    st.variety = SimpleVariety::List;
                    st.base.extend(self.ref_attr(c, "itemType"));
                    for (f, fname) in self.xs_children(c) {
                        if fname == "simpleType" {
                            st.inline.push(self.simple_type(f));
                        }
                    }
                }
                "union" => {
                    st.variety = SimpleVariety::Union;
                    if let Some(members) = self.attr(c, "memberTypes") {
                        for m in members.split_whitespace() {
                            st.base.push(self.reference(c, m));
                        }
                    }
                    for (f, fname) in self.xs_children(c) {
                        if fname == "simpleType" {
                            st.inline.push(self.simple_type(f));
                        }
                    }
                }
                _ => {}
            }
        }
        st
    }
}

impl Schema {
    /// Construye el modelo a partir de un documento XSD ya analizado.
    pub fn from_document(doc: &Document) -> Option<Schema> {
        Self::from_document_with(doc, None)
    }

    /// Como [`Schema::from_document`], pero si el esquema no declara
    /// `targetNamespace` adopta `chameleon_ns` (inclusión «camaleón»).
    pub fn from_document_with(doc: &Document, chameleon_ns: Option<String>) -> Option<Schema> {
        Self::from_document_src(doc, chameleon_ns, 0)
    }

    /// Como [`Schema::from_document_with`], marcando cada componente con `src`
    /// para saber de qué archivo viene cuando se combinan varios esquemas.
    pub fn from_document_src(doc: &Document, chameleon_ns: Option<String>, src: u16) -> Option<Schema> {
        if !is_schema(doc) {
            return None;
        }
        let root = doc.root_element()?;
        let mut cx = Ctx { doc, src, target_ns: None, elem_qualified: false, attr_qualified: false };
        let target_ns = cx
            .attr(root, "targetNamespace")
            .map(str::to_string)
            .filter(|s| !s.is_empty())
            .or(chameleon_ns);
        cx.target_ns = target_ns.clone();
        cx.elem_qualified = cx.attr(root, "elementFormDefault") == Some("qualified");
        cx.attr_qualified = cx.attr(root, "attributeFormDefault") == Some("qualified");
        let mut s = Schema { target_ns, doc: cx.documentation(root), ..Default::default() };
        for (c, name) in cx.xs_children(root) {
            match name {
                "element" => s.elements.push(cx.element(c)),
                "complexType" => s.complex_types.push(cx.complex_type(c)),
                "simpleType" => s.simple_types.push(cx.simple_type(c)),
                "group" => s.groups.push(Group {
                    name: cx.attr(c, "name").unwrap_or_default().to_string(),
                    content: cx
                        .xs_children(c)
                        .into_iter()
                        .find_map(|(d, dn)| if dn == "annotation" { None } else { cx.particle(d, dn) }),
                    doc: cx.documentation(c),
                    ns: cx.target_ns.clone(),
                    src: cx.src,
                    node: c,
                }),
                "attributeGroup" => s.attribute_groups.push(AttributeGroup {
                    name: cx.attr(c, "name").unwrap_or_default().to_string(),
                    attributes: cx.attr_uses(c),
                    doc: cx.documentation(c),
                    ns: cx.target_ns.clone(),
                    src: cx.src,
                    node: c,
                }),
                "attribute" => s.attributes.push(cx.attribute(c)),
                "include" | "import" | "redefine" | "override" => {
                    s.includes.push(Include {
                        kind: match name {
                            "include" => IncludeKind::Include,
                            "import" => IncludeKind::Import,
                            "redefine" => IncludeKind::Redefine,
                            _ => IncludeKind::Override,
                        },
                        location: cx.attr(c, "schemaLocation").map(str::to_string),
                        namespace: cx.attr(c, "namespace").map(str::to_string),
                        node: c,
                    });
                    // Lo que se redefine dentro de xs:redefine también cuenta.
                    for (d, dn) in cx.xs_children(c) {
                        match dn {
                            "complexType" => s.complex_types.push(cx.complex_type(d)),
                            "simpleType" => s.simple_types.push(cx.simple_type(d)),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Some(s)
    }

    /// Todas las restricciones de identidad declaradas en el esquema, en
    /// elementos globales o locales.
    pub fn identity_constraints(&self) -> Vec<&IdentityConstraint> {
        fn particle<'a>(p: &'a Particle, out: &mut Vec<&'a IdentityConstraint>, depth: usize) {
            if depth > 60 {
                return;
            }
            match p {
                Particle::Element(e) => element(e, out, depth + 1),
                Particle::Compositor { items, .. } => items.iter().for_each(|i| particle(i, out, depth + 1)),
                _ => {}
            }
        }
        fn element<'a>(e: &'a ElementDecl, out: &mut Vec<&'a IdentityConstraint>, depth: usize) {
            out.extend(e.constraints.iter());
            if let Some(TypeDef::Complex(c)) = e.inline.as_deref() {
                if let Some(p) = &c.content {
                    particle(p, out, depth + 1);
                }
            }
        }
        let mut out = Vec::new();
        for e in &self.elements {
            element(e, &mut out, 0);
        }
        for c in &self.complex_types {
            if let Some(p) = &c.content {
                particle(p, &mut out, 0);
            }
        }
        for g in &self.groups {
            if let Some(p) = &g.content {
                particle(p, &mut out, 0);
            }
        }
        out
    }

    /// La `key` o `unique` con ese nombre (para resolver `keyref/@refer`).
    pub fn identity_constraint(&self, ns: Option<&str>, name: &str) -> Option<&IdentityConstraint> {
        self.identity_constraints().into_iter().find(|c| c.name == name && c.ns.as_deref() == ns)
    }

    /// Añade los componentes de otro esquema (incluido o importado).
    pub fn merge(&mut self, other: Schema) {
        self.elements.extend(other.elements);
        self.complex_types.extend(other.complex_types);
        self.simple_types.extend(other.simple_types);
        self.groups.extend(other.groups);
        self.attribute_groups.extend(other.attribute_groups);
        self.attributes.extend(other.attributes);
    }

    pub fn find_element(&self, local: &str) -> Option<&ElementDecl> {
        self.elements.iter().find(|e| e.name == local)
    }
    pub fn find_complex(&self, local: &str) -> Option<&ComplexType> {
        self.complex_types.iter().find(|t| t.name.as_deref() == Some(local))
    }
    pub fn find_simple(&self, local: &str) -> Option<&SimpleType> {
        self.simple_types.iter().find(|t| t.name.as_deref() == Some(local))
    }
    pub fn find_group(&self, local: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.name == local)
    }
    pub fn find_attribute_group(&self, local: &str) -> Option<&AttributeGroup> {
        self.attribute_groups.iter().find(|g| g.name == local)
    }

    /// Elemento global por espacio de nombres y nombre (exacto).
    pub fn global_element(&self, ns: Option<&str>, local: &str) -> Option<&ElementDecl> {
        self.elements.iter().find(|e| e.name == local && e.ns.as_deref() == ns)
    }

    /// Busca por referencia: primero con el mismo espacio de nombres; si no, por nombre.
    pub fn element_by_ref(&self, r: &Ref) -> Option<&ElementDecl> {
        pick(&self.elements, r, |e| (Some(e.name.as_str()), e.ns.as_deref()))
    }
    pub fn complex_by_ref(&self, r: &Ref) -> Option<&ComplexType> {
        if r.builtin {
            return None;
        }
        pick(&self.complex_types, r, |t| (t.name.as_deref(), t.ns.as_deref()))
    }
    pub fn simple_by_ref(&self, r: &Ref) -> Option<&SimpleType> {
        if r.builtin {
            return None;
        }
        pick(&self.simple_types, r, |t| (t.name.as_deref(), t.ns.as_deref()))
    }
    pub fn group_by_ref(&self, r: &Ref) -> Option<&Group> {
        pick(&self.groups, r, |g| (Some(g.name.as_str()), g.ns.as_deref()))
    }
    pub fn attribute_group_by_ref(&self, r: &Ref) -> Option<&AttributeGroup> {
        pick(&self.attribute_groups, r, |g| (Some(g.name.as_str()), g.ns.as_deref()))
    }
    pub fn attribute_by_ref(&self, r: &Ref) -> Option<&AttributeDecl> {
        pick(&self.attributes, r, |a| (Some(a.name.as_str()), a.ns.as_deref()))
    }

    /// Declaración efectiva de un elemento: si es una referencia, la global.
    pub fn resolve_element<'a>(&'a self, e: &'a ElementDecl) -> &'a ElementDecl {
        match &e.reference {
            Some(r) => self.element_by_ref(r).unwrap_or(e),
            None => e,
        }
    }

    /// Tipo complejo de un elemento (en línea o por nombre).
    pub fn complex_type_of<'a>(&'a self, e: &'a ElementDecl) -> Option<&'a ComplexType> {
        let e = self.resolve_element(e);
        if let Some(t) = &e.inline {
            return match t.as_ref() {
                TypeDef::Complex(c) => Some(c),
                TypeDef::Simple(_) => None,
            };
        }
        e.type_ref.as_ref().and_then(|r| self.complex_by_ref(r))
    }

    /// Tipo simple de un elemento (en línea o por nombre), si lo tiene.
    pub fn simple_type_of<'a>(&'a self, e: &'a ElementDecl) -> Option<&'a SimpleType> {
        let e = self.resolve_element(e);
        if let Some(t) = &e.inline {
            return match t.as_ref() {
                TypeDef::Simple(s) => Some(s),
                TypeDef::Complex(_) => None,
            };
        }
        e.type_ref.as_ref().and_then(|r| self.simple_by_ref(r))
    }

    /// Nombre del tipo para mostrar.
    pub fn type_label(&self, e: &ElementDecl) -> Option<String> {
        let e = self.resolve_element(e);
        if let Some(r) = &e.type_ref {
            return Some(r.display.clone());
        }
        match e.inline.as_deref() {
            Some(TypeDef::Simple(s)) => s.base.first().map(|b| format!("({}…)", b.display)),
            _ => None,
        }
    }

    /// Contenido efectivo de un tipo complejo, incluido el heredado por extensión.
    pub fn effective_content(&self, ct: &ComplexType, depth: usize) -> Option<Particle> {
        let own = ct.content.clone();
        if ct.derivation == Some(Derivation::Extension) && depth < 16 {
            if let Some(base) = ct.base.as_ref().and_then(|b| self.complex_by_ref(b)) {
                if let Some(base_content) = self.effective_content(base, depth + 1) {
                    return Some(match own {
                        Some(own) => Particle::Compositor {
                            kind: CompositorKind::Sequence,
                            occurs: Occurs::default(),
                            items: vec![base_content, own],
                            node: ct.node,
                        },
                        None => base_content,
                    });
                }
            }
        }
        own
    }

    /// Atributos efectivos de un tipo complejo (con grupos y herencia).
    pub fn effective_attributes(&self, ct: &ComplexType, depth: usize) -> Vec<AttributeDecl> {
        let mut out = Vec::new();
        if ct.derivation == Some(Derivation::Extension) && depth < 16 {
            if let Some(base) = ct.base.as_ref().and_then(|b| self.complex_by_ref(b)) {
                out.extend(self.effective_attributes(base, depth + 1));
            }
        }
        self.collect_attrs(&ct.attributes, &mut out, 0);
        out
    }

    fn collect_attrs(&self, uses: &[AttrUse], out: &mut Vec<AttributeDecl>, depth: usize) {
        for u in uses {
            match u {
                AttrUse::Attribute(a) => {
                    let mut a = a.clone();
                    if let Some(r) = &a.reference {
                        if let Some(g) = self.attribute_by_ref(r) {
                            a.type_ref = g.type_ref.clone();
                            a.inline = g.inline.clone();
                            if a.doc.is_none() {
                                a.doc = g.doc.clone();
                            }
                        }
                    }
                    out.retain(|o: &AttributeDecl| o.name != a.name);
                    out.push(a);
                }
                AttrUse::GroupRef(r) if depth < 16 => {
                    if let Some(g) = self.attribute_group_by_ref(r) {
                        self.collect_attrs(&g.attributes, out, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Elige el componente con el nombre de la referencia, prefiriendo el de su
/// mismo espacio de nombres.
fn pick<'a, T>(items: &'a [T], r: &Ref, key: impl Fn(&T) -> (Option<&str>, Option<&str>)) -> Option<&'a T> {
    let mut fallback = None;
    for it in items {
        let (name, ns) = key(it);
        if name == Some(r.local.as_str()) {
            if ns == r.ns.as_deref() {
                return Some(it);
            }
            fallback.get_or_insert(it);
        }
    }
    fallback
}

// ---------------------------------------------------------------------------
// Árbol del diagrama

/// Qué representa una caja del diagrama.
#[derive(Clone, Debug)]
pub enum DKind {
    Element { decl: ElementDecl },
    /// Raíz de un diagrama de tipo complejo.
    ComplexType { ty: ComplexType },
    /// Raíz de un diagrama de grupo.
    Group { group: Group },
    Compositor { kind: CompositorKind, occurs: Occurs },
    GroupRef { reference: Ref, occurs: Occurs },
    Any { occurs: Occurs, namespace: String },
}

#[derive(Clone, Debug)]
pub struct DNode {
    pub kind: DKind,
    /// `None` mientras no se haya calculado (expansión bajo demanda).
    pub children: Option<Vec<DNode>>,
    pub expanded: bool,
    /// Tipos y grupos de los antepasados, para detectar recursión.
    pub ancestry: Vec<String>,
    /// Si es recursivo, no se expande más.
    pub recursive: bool,
}

impl DNode {
    pub fn new(kind: DKind, ancestry: Vec<String>) -> Self {
        DNode { kind, children: None, expanded: false, ancestry, recursive: false }
    }

    pub fn occurs(&self) -> Occurs {
        match &self.kind {
            DKind::Element { decl } => decl.occurs,
            DKind::Compositor { occurs, .. } | DKind::GroupRef { occurs, .. } | DKind::Any { occurs, .. } => *occurs,
            DKind::ComplexType { .. } | DKind::Group { .. } => Occurs::default(),
        }
    }

    pub fn name(&self) -> String {
        match &self.kind {
            DKind::Element { decl } => decl.name.clone(),
            DKind::ComplexType { ty } => ty.name.clone().unwrap_or_default(),
            DKind::Group { group } => group.name.clone(),
            DKind::Compositor { kind, .. } => kind.label().to_string(),
            DKind::GroupRef { reference, .. } => reference.display.clone(),
            DKind::Any { namespace, .. } => format!("any {namespace}"),
        }
    }

    /// Clave de recursión: tipo nombrado o grupo que aporta el contenido.
    fn recursion_key(&self, schema: &Schema) -> Option<String> {
        match &self.kind {
            DKind::Element { decl } => {
                let d = schema.resolve_element(decl);
                d.type_ref
                    .as_ref()
                    .filter(|r| !r.builtin)
                    .map(|r| format!("t:{}", r.local))
                    .or_else(|| decl.reference.as_ref().map(|r| format!("e:{}", r.local)))
                    .or_else(|| decl.global.then(|| format!("e:{}", decl.name)))
            }
            DKind::ComplexType { ty } => ty.name.as_ref().map(|n| format!("t:{n}")),
            DKind::GroupRef { reference, .. } => Some(format!("g:{}", reference.local)),
            DKind::Group { group } => Some(format!("g:{}", group.name)),
            _ => None,
        }
    }
}

impl Schema {
    /// Nodo raíz del diagrama de un elemento global.
    pub fn diagram_for_element(&self, index: usize) -> Option<DNode> {
        let mut n = DNode::new(DKind::Element { decl: self.elements.get(index)?.clone() }, Vec::new());
        self.expand(&mut n);
        Some(n)
    }

    pub fn diagram_for_complex_type(&self, index: usize) -> Option<DNode> {
        let mut n = DNode::new(DKind::ComplexType { ty: self.complex_types.get(index)?.clone() }, Vec::new());
        self.expand(&mut n);
        Some(n)
    }

    pub fn diagram_for_group(&self, index: usize) -> Option<DNode> {
        let mut n = DNode::new(DKind::Group { group: self.groups.get(index)?.clone() }, Vec::new());
        self.expand(&mut n);
        Some(n)
    }

    /// Atributos que se muestran bajo una caja de elemento o tipo.
    pub fn attributes_of(&self, node: &DNode) -> Vec<AttributeDecl> {
        match &node.kind {
            DKind::Element { decl } => self
                .complex_type_of(decl)
                .map(|ct| self.effective_attributes(ct, 0))
                .unwrap_or_default(),
            DKind::ComplexType { ty } => self.effective_attributes(ty, 0),
            _ => Vec::new(),
        }
    }

    fn content_of(&self, node: &DNode) -> Option<Particle> {
        match &node.kind {
            DKind::Element { decl } => self.complex_type_of(decl).and_then(|ct| self.effective_content(ct, 0)),
            DKind::ComplexType { ty } => self.effective_content(ty, 0),
            DKind::Group { group } => group.content.clone(),
            DKind::GroupRef { reference, .. } => self.find_group(&reference.local).and_then(|g| g.content.clone()),
            DKind::Compositor { .. } | DKind::Any { .. } => None,
        }
    }

    /// ¿Tiene hijos que mostrar?
    pub fn has_children(&self, node: &DNode) -> bool {
        if node.recursive {
            return false;
        }
        match &node.children {
            Some(c) => !c.is_empty(),
            None => match &node.kind {
                DKind::Compositor { .. } => true,
                _ => self.content_of(node).is_some(),
            },
        }
    }

    /// Calcula los hijos de un nodo (si aún no se habían calculado) y lo marca expandido.
    pub fn expand(&self, node: &mut DNode) {
        node.expanded = true;
        if node.children.is_some() {
            return;
        }
        let key = node.recursion_key(self);
        if let Some(k) = &key {
            if node.ancestry.contains(k) {
                node.recursive = true;
                node.children = Some(Vec::new());
                return;
            }
        }
        let mut ancestry = node.ancestry.clone();
        if let Some(k) = key {
            ancestry.push(k);
        }
        let children = match &node.kind {
            DKind::Compositor { .. } => Vec::new(), // los hijos de un compositor se crean junto con él
            _ => self.content_of(node).map(|p| vec![self.particle_node(&p, &ancestry)]).unwrap_or_default(),
        };
        node.children = Some(children);
    }

    fn particle_node(&self, p: &Particle, ancestry: &[String]) -> DNode {
        match p {
            Particle::Element(e) => DNode::new(DKind::Element { decl: e.clone() }, ancestry.to_vec()),
            Particle::Compositor { kind, occurs, items, .. } => {
                let mut n = DNode::new(DKind::Compositor { kind: *kind, occurs: *occurs }, ancestry.to_vec());
                n.children = Some(items.iter().map(|i| self.particle_node(i, ancestry)).collect());
                n.expanded = true;
                n
            }
            Particle::GroupRef { reference, occurs, .. } => {
                DNode::new(DKind::GroupRef { reference: reference.clone(), occurs: *occurs }, ancestry.to_vec())
            }
            Particle::Any { occurs, namespace, .. } => {
                DNode::new(DKind::Any { occurs: *occurs, namespace: namespace.clone() }, ancestry.to_vec())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XSD: &str = r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:t="urn:t" targetNamespace="urn:t">
  <xs:element name="catalogo">
    <xs:annotation><xs:documentation>Raíz del catálogo</xs:documentation></xs:annotation>
    <xs:complexType>
      <xs:sequence>
        <xs:element name="libro" type="t:Libro" maxOccurs="unbounded"/>
      </xs:sequence>
      <xs:attribute name="version" type="xs:string" use="required"/>
    </xs:complexType>
  </xs:element>
  <xs:complexType name="Base"><xs:sequence><xs:element name="id" type="xs:ID"/></xs:sequence></xs:complexType>
  <xs:complexType name="Libro">
    <xs:complexContent><xs:extension base="t:Base">
      <xs:sequence>
        <xs:element name="titulo" type="xs:string"/>
        <xs:choice minOccurs="0"><xs:element name="isbn" type="t:Isbn"/><xs:element ref="t:catalogo"/></xs:choice>
      </xs:sequence>
      <xs:attribute name="idioma" type="xs:language"/>
    </xs:extension></xs:complexContent>
  </xs:complexType>
  <xs:simpleType name="Isbn"><xs:restriction base="xs:string"><xs:pattern value="[0-9]{13}"/></xs:restriction></xs:simpleType>
</xs:schema>"#;

    #[test]
    fn builds_model_and_diagram() {
        let doc = Document::parse(XSD).unwrap();
        let s = Schema::from_document(&doc).unwrap();
        assert_eq!(s.target_ns.as_deref(), Some("urn:t"));
        assert_eq!(s.elements.len(), 1);
        assert_eq!(s.elements[0].doc.as_deref(), Some("Raíz del catálogo"));
        assert_eq!(s.simple_types[0].facets, vec![("pattern".to_string(), "[0-9]{13}".to_string())]);

        let root = s.diagram_for_element(0).unwrap();
        assert_eq!(s.attributes_of(&root).len(), 1);
        let seq = &root.children.as_ref().unwrap()[0];
        let libro = &seq.children.as_ref().unwrap()[0];
        assert!(libro.occurs().is_repeating());
        let mut libro = libro.clone();
        s.expand(&mut libro);
        // extensión: secuencia(base, propia)
        let ext = &libro.children.as_ref().unwrap()[0];
        assert_eq!(ext.children.as_ref().unwrap().len(), 2);
        assert_eq!(s.attributes_of(&libro).len(), 1);
        // recursión: catalogo -> libro -> catalogo
        let own = &ext.children.as_ref().unwrap()[1];
        let choice = &own.children.as_ref().unwrap()[1];
        let mut cat = choice.children.as_ref().unwrap()[1].clone();
        s.expand(&mut cat);
        assert!(cat.recursive);
    }

    #[test]
    fn components_remember_their_file() {
        let doc = Document::parse(XSD).unwrap();
        let s = Schema::from_document_src(&doc, None, 3).unwrap();
        assert!(s.elements.iter().all(|e| e.src == 3));
        assert!(s.complex_types.iter().all(|t| t.src == 3));
        // También las declaraciones locales y los tipos en línea.
        let cat = s.complex_type_of(&s.elements[0]).unwrap();
        assert_eq!(cat.src, 3);
        assert!(s.effective_attributes(cat, 0).iter().all(|a| a.src == 3));
        assert_eq!(Schema::from_document(&doc).unwrap().elements[0].src, 0);
    }

    #[test]
    fn documentation_keeps_line_breaks() {
        let raw = "\n   1 - Dominio y   Cargas\n\t\t\t   2 - Solo Cargas\n\n\n   Otros\n   ";
        assert_eq!(clean_documentation(raw), "1 - Dominio y Cargas\n2 - Solo Cargas\n\nOtros");
        assert_eq!(clean_documentation("  una línea  "), "una línea");
    }
}
