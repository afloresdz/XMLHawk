//! Modelo de documento XML con posiciones.
//!
//! El texto fuente es la única fuente de verdad. Este modelo se reconstruye
//! a partir del texto cada vez que cambia, y guarda para cada nodo y cada
//! atributo el rango de bytes que ocupa en el texto. Así las vistas gráficas
//! pueden editar aplicando parches sobre esos rangos sin reformatear el resto
//! del documento.

use crate::i18n::l;
use crate::tr;
use std::ops::Range;

pub type NodeId = usize;

/// Nombre cualificado: prefijo opcional, nombre local y URI del espacio de nombres.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct QName {
    pub prefix: Option<String>,
    pub local: String,
    pub ns: Option<String>,
}

impl QName {
    /// Nombre tal y como aparece en el texto (`prefijo:local`).
    pub fn display(&self) -> String {
        match &self.prefix {
            Some(p) if !p.is_empty() => format!("{p}:{}", self.local),
            _ => self.local.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: QName,
    pub value: String,
    /// Rango completo `nombre="valor"`.
    pub range: Range<usize>,
    /// Rango del nombre.
    pub name_range: Range<usize>,
    /// Rango del valor, sin comillas.
    pub value_range: Range<usize>,
}

/// Declaración de espacio de nombres hecha en un elemento (`xmlns` / `xmlns:p`).
#[derive(Clone, Debug)]
pub struct NsDecl {
    pub prefix: Option<String>,
    pub uri: String,
    pub range: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// Nodo documento (raíz invisible).
    Root,
    Element,
    Text,
    Comment,
    /// Instrucción de procesamiento.
    Pi,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    /// Rango completo del nodo en el texto.
    pub range: Range<usize>,
    /// Nombre del elemento (o destino de la instrucción de procesamiento).
    pub name: QName,
    pub attributes: Vec<Attribute>,
    pub ns_decls: Vec<NsDecl>,
    /// Contenido de texto, comentario o instrucción de procesamiento.
    pub text: String,
    /// Fin de la etiqueta de apertura (posición justo después de `>`).
    pub start_tag_end: usize,
    /// `true` si el elemento es `<vacio/>`.
    pub self_closing: bool,
    pub depth: usize,
}

impl Node {
    fn new(kind: NodeKind, parent: Option<NodeId>, range: Range<usize>, depth: usize) -> Self {
        Node {
            kind,
            parent,
            children: Vec::new(),
            range,
            name: QName::default(),
            attributes: Vec::new(),
            ns_decls: Vec::new(),
            text: String::new(),
            start_tag_end: 0,
            self_closing: false,
            depth,
        }
    }

    pub fn is_element(&self) -> bool {
        self.kind == NodeKind::Element
    }

    /// Texto compuesto solo por espacios en blanco.
    pub fn is_whitespace(&self) -> bool {
        self.kind == NodeKind::Text && self.text.trim().is_empty()
    }
}

/// Posición legible: línea y columna empezando en 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineCol {
    pub line: usize,
    pub col: usize,
}

/// Error de buena formación.
#[derive(Clone, Debug)]
pub struct WellFormedError {
    pub message: String,
    /// Desplazamiento en bytes donde se detectó el error.
    pub offset: usize,
    pub pos: LineCol,
}

/// Índice de comienzos de línea para convertir desplazamientos en línea/columna.
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut starts = Vec::with_capacity(text.len() / 32 + 1);
        starts.push(0);
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex { starts }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    pub fn line_col(&self, text: &str, offset: usize) -> LineCol {
        let offset = offset.min(text.len());
        let line = match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.starts[line];
        let col = text.get(start..offset).map(|s| s.chars().count()).unwrap_or(0);
        LineCol { line: line + 1, col: col + 1 }
    }

    /// Convierte línea/columna (desde 1, columna en caracteres) en desplazamiento en bytes.
    pub fn offset(&self, text: &str, pos: LineCol) -> usize {
        let line = pos.line.saturating_sub(1).min(self.starts.len() - 1);
        let start = self.starts[line];
        let end = self.starts.get(line + 1).copied().unwrap_or(text.len());
        let line_text = &text[start..end];
        let byte_col = line_text
            .char_indices()
            .nth(pos.col.saturating_sub(1))
            .map(|(i, _)| i)
            .unwrap_or(line_text.len());
        start + byte_col
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.starts[line.saturating_sub(1).min(self.starts.len() - 1)]
    }
}

/// Documento analizado.
#[derive(Clone, Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub lines: LineIndex,
    /// Número de elementos (se cuenta al analizar).
    elements: usize,
}

pub const ROOT: NodeId = 0;

impl Document {
    /// Analiza el texto. Si no está bien formado devuelve el error con su posición.
    pub fn parse(source: &str) -> Result<Document, WellFormedError> {
        let lines = LineIndex::new(source);
        let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
        let rdoc = match roxmltree::Document::parse_with_options(source, opts) {
            Ok(d) => d,
            Err(e) => {
                let (line, col) = match e {
                    roxmltree::Error::NoRootNode | roxmltree::Error::UnclosedRootNode => {
                        let lc = lines.line_col(source, source.len());
                        (lc.line, lc.col)
                    }
                    _ => {
                        let p = e.pos();
                        (p.row as usize, p.col as usize)
                    }
                };
                let pos = LineCol { line, col };
                let offset = lines.offset(source, pos);
                return Err(WellFormedError { message: translate_error(&e), offset, pos });
            }
        };

        // Con el tamaño final reservado, la lista de nodos no se copia al crecer.
        let mut doc = Document { nodes: Vec::with_capacity(rdoc.descendants().count()), lines, elements: 0 };
        let root = rdoc.root();
        doc.nodes.push(Node::new(NodeKind::Root, None, 0..source.len(), 0));
        for child in root.children() {
            doc.build(source, child, ROOT, 1);
        }
        doc.elements = doc.nodes.iter().filter(|n| n.is_element()).count();
        Ok(doc)
    }

    fn build(&mut self, source: &str, rnode: roxmltree::Node, parent: NodeId, depth: usize) {
        let range = rnode.range();
        let id = self.nodes.len();
        let mut node = match rnode.node_type() {
            roxmltree::NodeType::Element => {
                let mut n = Node::new(NodeKind::Element, Some(parent), range.clone(), depth);
                let tag = scan_start_tag(source, range.start);
                n.start_tag_end = tag.end;
                n.self_closing = tag.self_closing;
                let raw_name = &source[tag.name.clone()];
                n.name = QName {
                    prefix: raw_name.split_once(':').map(|(p, _)| p.to_string()),
                    local: rnode.tag_name().name().to_string(),
                    ns: rnode.tag_name().namespace().map(str::to_string),
                };
                for a in rnode.attributes() {
                    let raw = &source[a.range_qname()];
                    n.attributes.push(Attribute {
                        name: QName {
                            prefix: raw.split_once(':').map(|(p, _)| p.to_string()),
                            local: a.name().to_string(),
                            ns: a.namespace().map(str::to_string),
                        },
                        value: a.value().to_string(),
                        range: a.range(),
                        name_range: a.range_qname(),
                        value_range: a.range_value(),
                    });
                }
                for raw in &tag.attrs {
                    let name = &source[raw.name.clone()];
                    let prefix = if name == "xmlns" {
                        None
                    } else if let Some(p) = name.strip_prefix("xmlns:") {
                        Some(p.to_string())
                    } else {
                        continue;
                    };
                    n.ns_decls.push(NsDecl {
                        prefix,
                        uri: decode_entities(&source[raw.value.clone()]),
                        range: raw.name.start..raw.value.end + 1,
                    });
                }
                n
            }
            roxmltree::NodeType::Text => {
                let mut n = Node::new(NodeKind::Text, Some(parent), range, depth);
                n.text = rnode.text().unwrap_or_default().to_string();
                n
            }
            roxmltree::NodeType::Comment => {
                let mut n = Node::new(NodeKind::Comment, Some(parent), range, depth);
                n.text = rnode.text().unwrap_or_default().to_string();
                n
            }
            roxmltree::NodeType::PI => {
                let mut n = Node::new(NodeKind::Pi, Some(parent), range, depth);
                if let Some(pi) = rnode.pi() {
                    n.name.local = pi.target.to_string();
                    n.text = pi.value.unwrap_or_default().to_string();
                }
                n
            }
            roxmltree::NodeType::Root => return,
        };
        node.parent = Some(parent);
        if rnode.has_children() {
            node.children.reserve_exact(rnode.children().count());
        }
        self.nodes.push(node);
        self.nodes[parent].children.push(id);
        for child in rnode.children() {
            self.build(source, child, id, depth + 1);
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    /// Elemento raíz del documento.
    pub fn root_element(&self) -> Option<NodeId> {
        self.nodes[ROOT].children.iter().copied().find(|&c| self.nodes[c].is_element())
    }

    /// Hijos que son elementos.
    pub fn element_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes[id].children.iter().copied().filter(|&c| self.nodes[c].is_element())
    }

    /// Hijos significativos: todo salvo el texto que es solo espacios en blanco.
    pub fn significant_children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes[id].children.iter().copied().filter(|&c| !self.nodes[c].is_whitespace())
    }

    /// Un elemento es "simple" si solo contiene texto (o nada) y ningún otro nodo.
    pub fn is_simple_element(&self, id: NodeId) -> bool {
        let n = &self.nodes[id];
        n.is_element() && n.children.iter().all(|&c| self.nodes[c].kind == NodeKind::Text)
    }

    /// Texto de un elemento simple.
    pub fn simple_text(&self, id: NodeId) -> String {
        self.nodes[id].children.iter().map(|&c| self.nodes[c].text.as_str()).collect()
    }

    /// Ruta estable de un nodo: índices de hijo desde la raíz, p. ej. `/1/3/0`.
    /// Se usa para recordar qué está expandido o seleccionado entre análisis.
    pub fn path_of(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while let Some(p) = self.nodes[cur].parent {
            let idx = self.nodes[p].children.iter().position(|&c| c == cur).unwrap_or(0);
            parts.push(idx);
            cur = p;
        }
        let mut s = String::new();
        for i in parts.iter().rev() {
            s.push('/');
            s.push_str(&i.to_string());
        }
        s
    }

    /// Busca un nodo por su ruta estable.
    pub fn node_by_path(&self, path: &str) -> Option<NodeId> {
        let mut cur = ROOT;
        for part in path.split('/').filter(|s| !s.is_empty()) {
            let idx: usize = part.parse().ok()?;
            cur = *self.nodes[cur].children.get(idx)?;
        }
        Some(cur)
    }

    /// Ruta legible al estilo XPath, p. ej. `/catalogo/libro[2]/titulo`.
    pub fn xpath_of(&self, id: NodeId) -> String {
        let mut parts = Vec::new();
        let mut cur = id;
        while let Some(p) = self.nodes[cur].parent {
            let n = &self.nodes[cur];
            let step = match n.kind {
                NodeKind::Element => {
                    let name = n.name.display();
                    let same: Vec<NodeId> = self
                        .element_children(p)
                        .filter(|&c| self.nodes[c].name == n.name)
                        .collect();
                    if same.len() > 1 {
                        let pos = same.iter().position(|&c| c == cur).unwrap_or(0) + 1;
                        format!("{name}[{pos}]")
                    } else {
                        name
                    }
                }
                NodeKind::Text => "text()".to_string(),
                NodeKind::Comment => "comment()".to_string(),
                NodeKind::Pi => format!("processing-instruction({})", n.name.local),
                NodeKind::Root => String::new(),
            };
            parts.push(step);
            cur = p;
        }
        if parts.is_empty() {
            return "/".to_string();
        }
        parts.reverse();
        format!("/{}", parts.join("/"))
    }

    /// Nodo más profundo cuyo rango contiene el desplazamiento dado.
    pub fn node_at_offset(&self, offset: usize) -> Option<NodeId> {
        let mut cur = ROOT;
        'outer: loop {
            for &c in &self.nodes[cur].children {
                let r = &self.nodes[c].range;
                if r.start <= offset && offset < r.end {
                    cur = c;
                    continue 'outer;
                }
            }
            break;
        }
        if cur == ROOT { None } else { Some(cur) }
    }

    /// Espacios de nombres visibles en un elemento (de dentro hacia fuera, sin repetir prefijos).
    pub fn in_scope_namespaces(&self, id: NodeId) -> Vec<(Option<String>, String)> {
        let mut out: Vec<(Option<String>, String)> = Vec::new();
        let mut cur = Some(id);
        while let Some(c) = cur {
            for d in &self.nodes[c].ns_decls {
                if !out.iter().any(|(p, _)| *p == d.prefix) {
                    out.push((d.prefix.clone(), d.uri.clone()));
                }
            }
            cur = self.nodes[c].parent;
        }
        out
    }

    /// Cuenta de elementos del documento.
    pub fn element_count(&self) -> usize {
        self.elements
    }
}

/// Resultado de examinar una etiqueta de apertura.
#[derive(Clone, Debug, Default)]
pub struct StartTag {
    pub name: Range<usize>,
    pub attrs: Vec<RawAttr>,
    /// Posición justo después de `>`.
    pub end: usize,
    pub self_closing: bool,
}

#[derive(Clone, Debug)]
pub struct RawAttr {
    pub name: Range<usize>,
    /// Valor sin comillas.
    pub value: Range<usize>,
}

/// Examina la etiqueta de apertura que empieza en `start` (en el carácter `<`).
/// Supone que el texto está bien formado.
pub fn scan_start_tag(source: &str, start: usize) -> StartTag {
    let b = source.as_bytes();
    let mut i = start + 1;
    let name_start = i;
    while i < b.len() && !is_ws(b[i]) && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let mut tag = StartTag { name: name_start..i, ..Default::default() };
    loop {
        while i < b.len() && is_ws(b[i]) {
            i += 1;
        }
        if i >= b.len() {
            tag.end = b.len();
            return tag;
        }
        match b[i] {
            b'>' => {
                tag.end = i + 1;
                return tag;
            }
            b'/' => {
                tag.self_closing = true;
                i += 1;
                while i < b.len() && b[i] != b'>' {
                    i += 1;
                }
                tag.end = (i + 1).min(b.len());
                return tag;
            }
            _ => {
                let ns = i;
                while i < b.len() && !is_ws(b[i]) && b[i] != b'=' && b[i] != b'>' && b[i] != b'/' {
                    i += 1;
                }
                let ne = i;
                while i < b.len() && (is_ws(b[i]) || b[i] == b'=') {
                    i += 1;
                }
                if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                    let q = b[i];
                    i += 1;
                    let vs = i;
                    while i < b.len() && b[i] != q {
                        i += 1;
                    }
                    tag.attrs.push(RawAttr { name: ns..ne, value: vs..i });
                    i += 1;
                } else if ne == ns {
                    i += 1; // carácter inesperado: avanzar para no quedarse atascado
                }
            }
        }
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Decodifica las entidades predefinidas y las referencias de carácter.
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(end) = rest.find(';') {
            let ent = &rest[1..end];
            let rep = match ent {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = rep {
                out.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn translate_error(e: &roxmltree::Error) -> String {
    use roxmltree::Error as E;
    match e {
        E::UnexpectedCloseTag(expected, actual, _) => {
            tr!("Se esperaba la etiqueta de cierre </{expected}> pero se encontró </{actual}>", "Expected the closing tag </{expected}> but found </{actual}>")
        }
        E::UnknownNamespace(prefix, _) => tr!("El prefijo de espacio de nombres «{prefix}» no está declarado", "The namespace prefix “{prefix}” is not declared"),
        E::DuplicatedNamespace(prefix, _) => tr!("El espacio de nombres «{prefix}» está declarado dos veces", "The namespace “{prefix}” is declared twice"),
        E::UnknownEntityReference(name, _) => tr!("Referencia a entidad desconocida: &{name};", "Unknown entity reference: &{name};"),
        E::MalformedEntityReference(_) => l("Referencia a entidad mal formada", "Malformed entity reference").to_string(),
        E::EntityReferenceLoop(_) => l("Bucle en las referencias a entidades", "Entity reference loop").to_string(),
        E::InvalidAttributeValue(_) => l("Valor de atributo no válido (no puede contener «<»)", "Invalid attribute value (it cannot contain “<”)").to_string(),
        E::DuplicatedAttribute(name, _) => tr!("El atributo «{name}» está repetido", "The attribute “{name}” is duplicated"),
        E::NoRootNode => l("El documento no tiene elemento raíz", "The document has no root element").to_string(),
        E::UnclosedRootNode => l("El elemento raíz no está cerrado", "The root element is not closed").to_string(),
        E::UnexpectedDeclaration(_) => l("Declaración XML en una posición no permitida", "XML declaration in a position where it is not allowed").to_string(),
        E::InvalidElementNamePrefix(_) => l("Los nombres de elemento no pueden usar el prefijo «xmlns»", "Element names cannot use the “xmlns” prefix").to_string(),
        other => {
            // Mensaje original del analizador (en inglés), sin la posición, que ya mostramos aparte.
            let msg = other.to_string();
            match msg.rfind(" at ") {
                Some(i) => msg[..i].to_string(),
                None => msg,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_ranges() {
        let src = r#"<?xml version="1.0"?>
<a xmlns:x="urn:x" id='1'>
  <b>hola &amp; adiós</b>
  <x:c/>
</a>"#;
        let doc = Document::parse(src).unwrap();
        let a = doc.root_element().unwrap();
        let an = doc.node(a);
        assert_eq!(an.name.local, "a");
        assert_eq!(an.attributes.len(), 1);
        assert_eq!(&src[an.attributes[0].value_range.clone()], "1");
        assert_eq!(an.ns_decls.len(), 1);
        let kids: Vec<_> = doc.element_children(a).collect();
        assert_eq!(doc.simple_text(kids[0]), "hola & adiós");
        assert!(doc.node(kids[1]).self_closing);
        assert_eq!(doc.node(kids[1]).name.display(), "x:c");
        assert_eq!(doc.node(kids[1]).name.ns.as_deref(), Some("urn:x"));
        assert_eq!(doc.xpath_of(kids[1]), "/a/x:c");
        let p = doc.path_of(kids[0]);
        assert_eq!(doc.node_by_path(&p), Some(kids[0]));
    }

    #[test]
    fn reports_error_position() {
        let src = "<a>\n  <b></c>\n</a>";
        let err = Document::parse(src).unwrap_err();
        assert_eq!(err.pos.line, 2);
        assert!(err.message.contains("</b>"));
    }
}
