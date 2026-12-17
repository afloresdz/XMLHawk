//! Modelo de esquemas XML Schema (XSD) para la vista de diagrama.
//!
//! Se construye a partir de un [`Document`] ya analizado, así cada
//! componente recuerda el nodo del que salió y se puede saltar a su texto.
//! El árbol del diagrama ([`DNode`]) se expande bajo demanda para que los
//! esquemas grandes o recursivos no exploten.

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
    pub node: NodeId,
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
            CompositorKind::Sequence => "secuencia",
            CompositorKind::Choice => "elección",
            CompositorKind::All => "todos",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Particle {
    Element(ElementDecl),
    Compositor { kind: CompositorKind, occurs: Occurs, items: Vec<Particle>, node: NodeId },
    GroupRef { reference: Ref, occurs: Occurs, node: NodeId },
    Any { occurs: Occurs, namespace: String, node: NodeId },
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
    pub node: NodeId,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum AttrUse {
    Attribute(AttributeDecl),
    GroupRef(Ref),
    Any,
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
    pub doc: Option<String>,
    pub node: NodeId,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub content: Option<Particle>,
    pub doc: Option<String>,
    pub node: NodeId,
}

#[derive(Clone, Debug)]
pub struct AttributeGroup {
    pub name: String,
    pub attributes: Vec<AttrUse>,
    pub doc: Option<String>,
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
    /// `schemaLocation` de `xs:include` / `xs:import`.
    pub includes: Vec<String>,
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

struct Ctx<'a> {
    doc: &'a Document,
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
        Ref { display: value.to_string(), local, builtin: ns.as_deref() == Some(XSD_NS) }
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
                        let text = self.all_text(d);
                        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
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
            global: self.doc.node(id).depth == 2,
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
                "anyAttribute" => out.push(AttrUse::Any),
                _ => {}
            }
        }
        out
    }

    fn attribute(&self, id: NodeId) -> AttributeDecl {
        let reference = self.ref_attr(id, "ref");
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
            node: id,
        }
    }

    fn complex_type(&self, id: NodeId) -> ComplexType {
        let mut ct = ComplexType {
            name: self.attr(id, "name").map(str::to_string),
            mixed: self.attr(id, "mixed") == Some("true"),
            is_abstract: self.attr(id, "abstract") == Some("true"),
            doc: self.documentation(id),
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
            doc: self.documentation(id),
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
                            "simpleType" => {
                                let inner = self.simple_type(f);
                                st.base.extend(inner.base);
                            }
                            "annotation" => {}
                            _ => st.facets.push((fname.to_string(), value)),
                        }
                    }
                }
                "list" => {
                    st.variety = SimpleVariety::List;
                    st.base.extend(self.ref_attr(c, "itemType"));
                }
                "union" => {
                    st.variety = SimpleVariety::Union;
                    if let Some(members) = self.attr(c, "memberTypes") {
                        for m in members.split_whitespace() {
                            st.base.push(self.reference(c, m));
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
        if !is_schema(doc) {
            return None;
        }
        let root = doc.root_element()?;
        let cx = Ctx { doc };
        let mut s = Schema {
            target_ns: cx.attr(root, "targetNamespace").map(str::to_string),
            doc: cx.documentation(root),
            ..Default::default()
        };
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
                    node: c,
                }),
                "attributeGroup" => s.attribute_groups.push(AttributeGroup {
                    name: cx.attr(c, "name").unwrap_or_default().to_string(),
                    attributes: cx.attr_uses(c),
                    doc: cx.documentation(c),
                    node: c,
                }),
                "attribute" => s.attributes.push(cx.attribute(c)),
                "include" | "import" | "redefine" | "override" => {
                    if let Some(loc) = cx.attr(c, "schemaLocation") {
                        s.includes.push(loc.to_string());
                    }
                }
                _ => {}
            }
        }
        Some(s)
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

    /// Declaración efectiva de un elemento: si es una referencia, la global.
    pub fn resolve_element<'a>(&'a self, e: &'a ElementDecl) -> &'a ElementDecl {
        match &e.reference {
            Some(r) => self.find_element(&r.local).unwrap_or(e),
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
        e.type_ref.as_ref().filter(|r| !r.builtin).and_then(|r| self.find_complex(&r.local))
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
        e.type_ref.as_ref().filter(|r| !r.builtin).and_then(|r| self.find_simple(&r.local))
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
            if let Some(base) = ct.base.as_ref().filter(|b| !b.builtin).and_then(|b| self.find_complex(&b.local)) {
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
            if let Some(base) = ct.base.as_ref().filter(|b| !b.builtin).and_then(|b| self.find_complex(&b.local)) {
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
                        if let Some(g) = self.attributes.iter().find(|g| g.name == r.local) {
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
                    if let Some(g) = self.find_attribute_group(&r.local) {
                        self.collect_attrs(&g.attributes, out, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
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
}
