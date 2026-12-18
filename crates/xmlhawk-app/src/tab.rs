//! Un documento abierto: texto, análisis, historial y estado de las vistas.

use xmlhawk_core::i18n::l;
use xmlhawk_core::doc::{Document, NodeId, NodeKind, WellFormedError, ROOT};
use xmlhawk_core::edit::{self, Patch};
use xmlhawk_core::xpath::XPathItem;
use xmlhawk_core::validate::{self, Issue};
use xmlhawk_core::xsd::{IncludeKind, Schema};
use crate::validation::Source;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Text,
    Grid,
    Schema,
}

/// Codificación con la que se leyó el archivo (y con la que se guardará).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8 { bom: bool },
    Utf16Le,
    Utf16Be,
    Latin1,
}

impl Encoding {
    pub fn label(&self) -> &'static str {
        match self {
            Encoding::Utf8 { bom: false } => "UTF-8",
            Encoding::Utf8 { bom: true } => l("UTF-8 con BOM", "UTF-8 with BOM"),
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Latin1 => "ISO-8859-1",
        }
    }
}

pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8 { bom: true });
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Le);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), Encoding::Utf8 { bom: false }),
        Err(_) => (bytes.iter().map(|&b| b as char).collect(), Encoding::Latin1),
    }
}

pub fn encode(text: &str, enc: Encoding) -> Vec<u8> {
    match enc {
        Encoding::Utf8 { bom } => {
            let mut v = if bom { vec![0xEF, 0xBB, 0xBF] } else { Vec::new() };
            v.extend_from_slice(text.as_bytes());
            v
        }
        Encoding::Utf16Le => {
            let mut v = vec![0xFF, 0xFE];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_le_bytes());
            }
            v
        }
        Encoding::Utf16Be => {
            let mut v = vec![0xFE, 0xFF];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_be_bytes());
            }
            v
        }
        Encoding::Latin1 => text.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect(),
    }
}

/// Libera en otro hilo lo que ocupa mucho (un documento anterior y sus claves:
/// cientos de miles de cadenas), para que no lo pague el fotograma.
fn drop_in_background<T: Send + 'static>(value: T) {
    let spawned = std::thread::Builder::new().name("xmlhawk-free".into()).spawn(move || drop(value));
    // Si no se puede crear el hilo, `spawn` devuelve el error y el valor ya se
    // ha liberado con el cierre.
    let _ = spawned;
}

/// Columnas de una tabla y la clave de documento con que se calcularon.
pub type CachedColumns = (u64, std::rc::Rc<Vec<TableCol>>);

/// Estado de la vista de cuadrícula.
#[derive(Default)]
pub struct GridState {
    /// Claves expandidas explícitamente.
    pub expanded: HashSet<String>,
    /// Claves contraídas explícitamente (para las que se expanden por defecto).
    pub collapsed: HashSet<String>,
    /// Grupos repetidos que se muestran como lista en vez de tabla.
    pub as_list: HashSet<String>,
    pub editing: Option<CellEdit>,
    /// Alturas medidas de las filas de cada tabla o lista, para saltarse las
    /// que no se ven (ver `grid_view`).
    pub rows: std::cell::RefCell<HashMap<String, RowHeights>>,
    /// Columnas de cada tabla, con la clave de documento con que se calcularon.
    pub columns: std::cell::RefCell<HashMap<String, CachedColumns>>,
}

/// Columna de una tabla de elementos repetidos.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum TableCol {
    Attr(xmlhawk_core::doc::QName),
    Text,
    Child(xmlhawk_core::doc::QName),
}

/// Alturas (con su separación) de las filas ya dibujadas de una tabla o lista.
#[derive(Default)]
pub struct RowHeights {
    /// Con qué documento, tema, zoom e idioma se midieron.
    pub layout_key: u64,
    /// Altura de cada fila (0: aún sin medir).
    heights: Vec<f32>,
    sum: f32,
    count: u32,
}

impl RowHeights {
    pub fn clear(&mut self) {
        self.heights.clear();
        self.sum = 0.0;
        self.count = 0;
    }

    pub fn get(&self, row: usize) -> Option<f32> {
        self.heights.get(row).copied().filter(|&h| h > 0.0)
    }

    pub fn set(&mut self, row: usize, h: f32) {
        if self.heights.len() <= row {
            self.heights.resize(row + 1, 0.0);
        }
        let old = self.heights[row];
        if old > 0.0 {
            self.sum -= old;
        } else {
            self.count += 1;
        }
        self.sum += h;
        self.heights[row] = h;
    }

    /// Altura media de las filas medidas (para las que aún no lo están).
    pub fn average(&self) -> Option<f32> {
        (self.count > 0).then(|| self.sum / self.count as f32)
    }
}

impl GridState {
    pub fn is_expanded(&self, key: &str, depth: usize) -> bool {
        if self.collapsed.contains(key) {
            return false;
        }
        depth <= 3 || self.expanded.contains(key)
    }

    pub fn toggle(&mut self, key: &str, depth: usize) {
        if self.is_expanded(key, depth) {
            self.expanded.remove(key);
            self.collapsed.insert(key.to_string());
        } else {
            self.collapsed.remove(key);
            self.expanded.insert(key.to_string());
        }
    }
}

#[derive(Clone, Debug)]
pub enum EditTarget {
    AttrValue(NodeId, usize),
    AttrName(NodeId, usize),
    ElementText(NodeId),
    NodeText(NodeId),
    ElementName(NodeId),
}

#[derive(Clone, Debug)]
pub struct CellEdit {
    pub key: String,
    pub target: EditTarget,
    pub buffer: String,
    pub focus_requested: bool,
    /// Valores permitidos por el esquema (si es una lista cerrada).
    pub options: Vec<String>,
}

/// Estado de la vista de esquema.
pub struct SchemaState {
    /// Esquema del documento (sin sus inclusiones).
    pub schema: Schema,
    /// El documento y los esquemas que incluye o importa, combinados: es lo que
    /// se dibuja y lo que indexan `showing` y la lista de componentes.
    pub full: Schema,
    /// Archivos que forman `full`: el documento (posición 0) y los incluidos.
    pub parts: Vec<SchemaPart>,
    /// Inclusiones que no se pudieron cargar.
    pub include_warnings: Vec<String>,
    pub root: Option<xmlhawk_core::xsd::DNode>,
    /// Qué componente se está mostrando: (tipo, índice).
    pub showing: Option<(Component, usize)>,
    /// Ruta (índices de hijo) de la caja seleccionada en el diagrama.
    pub selected: Option<Vec<usize>>,
    pub zoom: f32,
    pub show_types: bool,
    pub show_docs: bool,
    /// Se pulsó «Generar XML de ejemplo» en la vista de esquema.
    pub generate_requested: bool,
    /// Se pidió volver a cargar los esquemas incluidos.
    pub reload_requested: bool,
}

impl SchemaState {
    /// Archivo del que viene un componente (por su `src`).
    pub fn part_label(&self, src: u16) -> Option<&str> {
        self.parts.get(src as usize).map(|p| p.label.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Element,
    ComplexType,
    SimpleType,
    Group,
    AttributeGroup,
}

impl Component {
    pub const ALL: [Component; 5] =
        [Component::Element, Component::ComplexType, Component::SimpleType, Component::Group, Component::AttributeGroup];

    fn index(self) -> usize {
        self as usize
    }

    /// Nombre y archivo de origen del componente `i` de `schema`.
    pub fn key(self, schema: &Schema, i: usize) -> Option<(String, u16)> {
        match self {
            Component::Element => schema.elements.get(i).map(|e| (e.name.clone(), e.src)),
            Component::ComplexType => schema.complex_types.get(i).map(|t| (t.name.clone().unwrap_or_default(), t.src)),
            Component::SimpleType => schema.simple_types.get(i).map(|t| (t.name.clone().unwrap_or_default(), t.src)),
            Component::Group => schema.groups.get(i).map(|g| (g.name.clone(), g.src)),
            Component::AttributeGroup => schema.attribute_groups.get(i).map(|g| (g.name.clone(), g.src)),
        }
    }

    fn count(self, schema: &Schema) -> usize {
        match self {
            Component::Element => schema.elements.len(),
            Component::ComplexType => schema.complex_types.len(),
            Component::SimpleType => schema.simple_types.len(),
            Component::Group => schema.groups.len(),
            Component::AttributeGroup => schema.attribute_groups.len(),
        }
    }
}

/// Un archivo de los que forman el esquema mostrado.
pub struct SchemaPart {
    /// Nombre para mostrar.
    pub label: String,
    /// Cómo se llegó a él (`None`: el propio documento).
    pub kind: Option<IncludeKind>,
    pub target_ns: Option<String>,
    /// Dónde está (para abrirlo); `None` en el propio documento.
    pub source: Option<Source>,
    /// Posiciones de sus componentes en `SchemaState::full`, por tipo de componente.
    ranges: [std::ops::Range<usize>; 5],
}

impl SchemaPart {
    pub fn range(&self, c: Component) -> std::ops::Range<usize> {
        self.ranges[c.index()].clone()
    }
}

/// Esquemas incluidos o importados por un XSD, cargados para la vista de esquema.
pub struct IncludedSchemas {
    /// Inclusiones con las que se cargaron (para saber cuándo recargar).
    pub key: String,
    pub parts: Vec<crate::validation::Part>,
    pub warnings: Vec<String>,
}

/// Qué se comprobó en la última validación.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationKind {
    /// Documento XML contra su esquema.
    Instance,
    /// Un esquema XSD: que sus referencias se resuelvan.
    SchemaCheck,
}

/// Resultado de validar el documento; se mantiene al día mientras se edita.
pub struct ValidationState {
    pub kind: ValidationKind,
    /// Esquema cargado (instancia) o componentes de los esquemas incluidos (comprobación de XSD).
    pub schema: Option<Arc<Schema>>,
    /// Nombre de los archivos de esquema, para mostrar.
    pub label: String,
    pub issues: Vec<Issue>,
    /// Problemas al cargar el esquema (archivo que falta, XSD mal formado…).
    pub load_error: Option<String>,
    /// `true` si el texto actual no está bien formado y el resultado es del último análisis correcto.
    pub stale: bool,
}

impl ValidationState {
    pub fn is_valid(&self) -> bool {
        self.load_error.is_none() && self.issues.is_empty()
    }

    /// Mensajes agrupados por nodo, para las vistas.
    pub fn by_node(&self) -> (IssuesByNode, IssuesByAttr) {
        let mut nodes: HashMap<NodeId, Vec<String>> = HashMap::new();
        let mut attrs: HashMap<(NodeId, usize), Vec<String>> = HashMap::new();
        for i in &self.issues {
            match i.attr {
                Some(a) => attrs.entry((i.node, a)).or_default().push(i.message.clone()),
                None => nodes.entry(i.node).or_default().push(i.message.clone()),
            }
        }
        (nodes, attrs)
    }
}

pub type IssuesByNode = HashMap<NodeId, Vec<String>>;
pub type IssuesByAttr = HashMap<(NodeId, usize), Vec<String>>;

/// Tamaño máximo para revalidar automáticamente en cada cambio.
const AUTO_VALIDATE_LIMIT: usize = 3_000_000;
/// A partir de este tamaño, el análisis tras escribir se hace al dejar de teclear.
pub const DEFERRED_REPARSE_BYTES: usize = 512 * 1024;

/// Resultado de XPath guardado con el documento.
pub struct XPathState {
    pub expr: String,
    pub result: Option<Result<Vec<XPathItem>, String>>,
    pub default_ns: Option<String>,
    pub elapsed_ms: f64,
    /// Documento ya copiado para XPath, con la versión de que se copió: las
    /// consultas siguientes sobre el mismo texto no repiten la copia.
    pub prepared: Option<(u64, xmlhawk_core::xpath::Prepared)>,
}

pub struct DocTab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub title: String,
    pub source: String,
    pub encoding: Encoding,
    pub dirty: bool,
    pub view: View,
    /// Último análisis correcto (se conserva mientras el texto está mal formado).
    pub doc: Option<Document>,
    /// Claves estables de cada nodo del último análisis.
    pub keys: Vec<String>,
    pub error: Option<WellFormedError>,
    /// `true` si `doc` corresponde al texto actual.
    pub doc_current: bool,
    pub version: u64,
    undo: Vec<String>,
    redo: Vec<String>,
    shadow: String,
    last_text_edit: Option<Instant>,
    /// En documentos grandes, el análisis tras escribir se aplaza hasta esta
    /// hora (o hasta que algo necesite el documento al día).
    pub reparse_due: Option<Instant>,
    pub selected: Option<NodeId>,
    pub selected_attr: Option<usize>,
    pub grid: GridState,
    /// Árbol del panel de estructura (líneas abiertas).
    pub outline: crate::outline::State,
    pub schema: Option<SchemaState>,
    /// Esquemas que incluye o importa este XSD (para el diagrama).
    pub included: Option<IncludedSchemas>,
    pub xpath: XPathState,
    pub validation: Option<ValidationState>,
    /// Esquema para los ayudantes de entrada (se carga al abrir el documento).
    pub assist_schema: Option<Arc<Schema>>,
    /// Ubicaciones de esquema con las que se cargó `assist_schema`.
    pub assist_key: String,
    pub assist_error: Option<String>,
    /// Petición pendiente de mover el cursor de la vista de texto (rango en bytes).
    pub pending_jump: Option<std::ops::Range<usize>>,
    /// Posición del cursor en la vista de texto (bytes), para la barra de estado.
    pub cursor: usize,
}

impl DocTab {
    pub fn new(id: u64, title: String, source: String, path: Option<PathBuf>, encoding: Encoding) -> Self {
        let mut t = DocTab {
            id,
            path,
            title,
            shadow: source.clone(),
            source,
            encoding,
            dirty: false,
            view: View::Grid,
            doc: None,
            keys: Vec::new(),
            error: None,
            doc_current: false,
            version: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last_text_edit: None,
            reparse_due: None,
            selected: None,
            selected_attr: None,
            grid: GridState::default(),
            outline: Default::default(),
            schema: None,
            included: None,
            xpath: XPathState { expr: String::new(), result: None, default_ns: None, elapsed_ms: 0.0, prepared: None },
            validation: None,
            assist_schema: None,
            assist_key: String::new(),
            assist_error: None,
            pending_jump: None,
            cursor: 0,
        };
        t.reparse();
        if t.schema.is_some() {
            t.view = View::Schema;
        } else if t.doc.is_none() {
            t.view = View::Text;
        }
        t
    }

    pub fn open(id: u64, path: &Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let (text, enc) = decode(&bytes);
        let title = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(DocTab::new(id, title, text, Some(path.to_path_buf()), enc))
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        if let Some(p) = &self.path {
            std::fs::write(p, encode(&self.source, self.encoding))?;
            self.dirty = false;
        }
        Ok(())
    }

    pub fn is_xsd(&self) -> bool {
        self.schema.is_some()
    }

    /// Vuelve a analizar el texto y actualiza el modelo, el esquema y las claves.
    pub fn reparse(&mut self) {
        let t0 = std::time::Instant::now();
        self.reparse_due = None;
        self.version += 1;
        let selected_key = self.selected.and_then(|s| self.keys.get(s).cloned());
        let parsed = Document::parse(&self.source);
        let t_parse = t0.elapsed();
        let mut garbage = None;
        match parsed {
            Ok(doc) => {
                let old_keys = std::mem::replace(&mut self.keys, stable_keys(&doc));
                self.selected = selected_key.and_then(|k| self.keys.iter().position(|x| *x == k));
                if self.selected.is_none() {
                    self.selected_attr = None;
                }
                self.update_schema(&doc);
                let old_doc = self.doc.replace(doc);
                garbage = Some((old_doc, old_keys));
                self.error = None;
                self.doc_current = true;
            }
            Err(e) => {
                self.error = Some(e);
                self.doc_current = false;
            }
        }
        // Los resultados de XPath apuntan a nodos del análisis anterior.
        if self.doc_current {
            self.xpath.result = None;
        }
        self.xpath.prepared = None;
        let t_model = t0.elapsed();
        self.revalidate();
        // Después de validar: liberar a la vez que se valida enlentece las dos cosas.
        if let Some(g) = garbage {
            drop_in_background(g);
        }
        if crate::app::profiling() {
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
            eprintln!(
                "perf: reanálisis {:.1} ms (análisis {:.1}, claves y esquema {:.1}, validación {:.1})",
                ms(t0.elapsed()),
                ms(t_parse),
                ms(t_model - t_parse),
                ms(t0.elapsed() - t_model)
            );
        }
    }

    /// Repite la última validación sobre el documento actual.
    pub fn revalidate(&mut self) {
        let Some(v) = self.validation.as_mut() else { return };
        if !self.doc_current {
            v.stale = true;
            return;
        }
        if self.source.len() > AUTO_VALIDATE_LIMIT {
            v.stale = true;
            return;
        }
        let (Some(doc), Some(schema)) = (self.doc.as_ref(), v.schema.clone()) else { return };
        v.stale = false;
        v.issues = match v.kind {
            ValidationKind::Instance => validate::validate(doc, &schema),
            ValidationKind::SchemaCheck => match Schema::from_document(doc) {
                Some(main) => {
                    let mut all = main.clone();
                    all.merge((*schema).clone());
                    schema_issues(&main, &all)
                }
                None => Vec::new(),
            },
        };
    }

    fn update_schema(&mut self, doc: &Document) {
        match Schema::from_document(doc) {
            Some(schema) => {
                let prev = self.schema.take();
                let mut st = SchemaState {
                    full: schema.clone(),
                    parts: Vec::new(),
                    include_warnings: Vec::new(),
                    schema,
                    root: None,
                    showing: None,
                    selected: None,
                    zoom: 1.0,
                    show_types: true,
                    show_docs: true,
                    generate_requested: false,
                    reload_requested: false,
                };
                st.parts.push(SchemaPart {
                    label: self.title.clone(),
                    kind: None,
                    target_ns: st.schema.target_ns.clone(),
                    source: None,
                    ranges: Component::ALL.map(|c| 0..c.count(&st.schema)),
                });
                if let Some(inc) = &self.included {
                    for p in &inc.parts {
                        let start = Component::ALL.map(|c| c.count(&st.full));
                        st.full.merge(p.schema.clone());
                        st.parts.push(SchemaPart {
                            label: p.source.label(),
                            kind: p.kind,
                            target_ns: p.schema.target_ns.clone(),
                            source: Some(p.source.clone()),
                            ranges: Component::ALL.map(|c| start[c.index()]..c.count(&st.full)),
                        });
                    }
                    st.include_warnings = inc.warnings.clone();
                }
                if let Some(prev) = prev {
                    st.zoom = prev.zoom;
                    st.show_types = prev.show_types;
                    st.show_docs = prev.show_docs;
                    st.selected = prev.selected;
                    // El mismo componente puede cambiar de posición: se busca por nombre y archivo.
                    let found = prev.showing.and_then(|(c, i)| {
                        let key = c.key(&prev.full, i)?;
                        (0..c.count(&st.full)).find(|&j| c.key(&st.full, j).as_ref() == Some(&key)).map(|j| (c, j))
                    });
                    if let Some((c, j)) = found {
                        crate::schema_view::show_component(&mut st, c, j);
                        if let (Some(old), Some(new)) = (prev.root.as_ref(), st.root.as_mut()) {
                            crate::schema_view::restore_expansion(&st.full, old, new);
                        }
                    }
                }
                if st.showing.is_none() && !st.full.elements.is_empty() {
                    crate::schema_view::show_component(&mut st, Component::Element, 0);
                }
                self.schema = Some(st);
            }
            None => self.schema = None,
        }
    }

    /// Vuelve a montar la vista de esquema (tras cargar sus inclusiones).
    pub fn refresh_schema_view(&mut self) {
        if let Some(doc) = self.doc.take() {
            if self.doc_current {
                self.update_schema(&doc);
            }
            self.doc = Some(doc);
        }
    }

    /// Aplica parches desde las vistas gráficas (con deshacer).
    pub fn apply_patches(&mut self, patches: Vec<Patch>) {
        if patches.is_empty() {
            return;
        }
        self.undo.push(self.source.clone());
        self.redo.clear();
        let first = edit::apply(&mut self.source, patches);
        self.shadow = self.source.clone();
        self.last_text_edit = None;
        self.dirty = true;
        self.grid.editing = None;
        self.reparse();
        if let Some(pos) = first {
            self.cursor = pos;
        }
    }

    /// Sustituye todo el texto (formatear, etc.) con deshacer.
    pub fn replace_all(&mut self, text: String) {
        if text == self.source {
            return;
        }
        self.undo.push(std::mem::replace(&mut self.source, text));
        self.redo.clear();
        self.shadow = self.source.clone();
        self.last_text_edit = None;
        self.dirty = true;
        self.reparse();
    }

    /// Llamar cuando el editor de texto ha cambiado `source`.
    pub fn text_changed(&mut self) {
        let now = Instant::now();
        // Agrupar las pulsaciones seguidas en un único paso de deshacer.
        let new_group = self.last_text_edit.map(|t| now.duration_since(t).as_secs_f32() > 1.0).unwrap_or(true);
        if new_group {
            self.undo.push(self.shadow.clone());
            self.redo.clear();
        }
        self.last_text_edit = Some(now);
        self.shadow = self.source.clone();
        self.dirty = true;
        if self.source.len() > DEFERRED_REPARSE_BYTES {
            // Analizar, validar y rehacer las vistas lleva más que una pulsación:
            // se hace al dejar de escribir. Mientras, las vistas gráficas no editan.
            self.reparse_due = Some(now + std::time::Duration::from_millis(400));
            self.doc_current = false;
        } else {
            self.reparse();
        }
    }

    /// Hace ya el análisis aplazado, si lo hay. Devuelve si había uno.
    pub fn flush_reparse(&mut self) -> bool {
        if self.reparse_due.take().is_some() {
            self.reparse();
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.source, prev));
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.source, next));
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.shadow = self.source.clone();
        self.last_text_edit = None;
        self.dirty = true;
        self.grid.editing = None;
        self.reparse();
    }

    /// Documento actual solo si corresponde al texto (para editar desde las vistas).
    pub fn current_doc(&self) -> Option<&Document> {
        if self.doc_current { self.doc.as_ref() } else { None }
    }

    pub fn select(&mut self, id: NodeId, jump: bool) {
        self.selected = Some(id);
        self.selected_attr = None;
        if jump {
            if let Some(d) = self.doc.as_ref().filter(|d| id < d.nodes.len()) {
                let n = d.node(id);
                let end = if n.is_element() { n.start_tag_end } else { n.range.end };
                self.pending_jump = Some(n.range.start..end);
            }
        }
    }

    /// Expande en la cuadrícula los antepasados de un nodo para que se vea.
    pub fn reveal_in_grid(&mut self, id: NodeId) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut cur = doc.node(id).parent;
        let mut child = id;
        while let Some(p) = cur {
            if doc.node(p).is_element() {
                let k = self.keys[p].clone();
                self.grid.collapsed.remove(&k);
                self.grid.expanded.insert(k);
            }
            // Si el hijo está en un grupo de hermanos repetidos, expandir también el grupo.
            if doc.node(child).is_element() {
                let sig: Vec<NodeId> = doc.significant_children(p).collect();
                if let Some(i) = sig.iter().position(|&c| c == child) {
                    let name = &doc.node(child).name;
                    let mut start = i;
                    while start > 0 && doc.node(sig[start - 1]).is_element() && doc.node(sig[start - 1]).name == *name {
                        start -= 1;
                    }
                    let mut end = i;
                    while end + 1 < sig.len() && doc.node(sig[end + 1]).is_element() && doc.node(sig[end + 1]).name == *name {
                        end += 1;
                    }
                    if end > start {
                        let gk = format!("{}#grupo", self.keys[sig[start]]);
                        self.grid.collapsed.remove(&gk);
                        self.grid.expanded.insert(gk);
                    }
                }
            }
            child = p;
            cur = doc.node(p).parent;
        }
    }

    pub fn display_title(&self) -> String {
        if self.dirty { format!("{} •", self.title) } else { self.title.clone() }
    }
}

/// Claves estables al estilo XPath con posición en todos los pasos:
/// `/catalogo[1]/libro[3]/@id`. No dependen de los espacios en blanco.
pub fn stable_keys(doc: &Document) -> Vec<String> {
    use std::fmt::Write;
    type Step<'d> = (Option<&'d str>, &'d str);
    /// Cuántos hermanos anteriores llevan cada nombre: lista corta mientras hay
    /// pocos nombres distintos (lo normal) y tabla hash si hay muchos.
    #[derive(Default)]
    struct Counts<'d> {
        few: Vec<(Step<'d>, usize)>,
        many: HashMap<Step<'d>, usize>,
    }
    impl<'d> Counts<'d> {
        fn bump(&mut self, step: Step<'d>) -> usize {
            if self.many.is_empty() {
                if let Some(e) = self.few.iter_mut().find(|e| e.0 == step) {
                    e.1 += 1;
                    return e.1;
                }
                if self.few.len() < 32 {
                    self.few.push((step, 1));
                    return 1;
                }
                self.many.extend(self.few.drain(..));
            }
            let k = self.many.entry(step).or_insert(0);
            *k += 1;
            *k
        }
    }
    fn walk(doc: &Document, id: NodeId, path: &mut String, keys: &mut [String]) {
        let mut counts = Counts::default();
        for &c in &doc.node(id).children {
            let n = doc.node(c);
            let step: Step = match n.kind {
                NodeKind::Element => (n.name.prefix.as_deref().filter(|p| !p.is_empty()), n.name.local.as_str()),
                NodeKind::Text => (None, "text()"),
                NodeKind::Comment => (None, "comment()"),
                NodeKind::Pi => (None, "pi()"),
                NodeKind::Root => continue,
            };
            let k = counts.bump(step);
            // La clave es la ruta: `/catalogo[1]/libro[3]/text()[1]`.
            let len = path.len();
            path.push('/');
            if let Some(p) = step.0 {
                path.push_str(p);
                path.push(':');
            }
            path.push_str(step.1);
            let _ = write!(path, "[{k}]");
            keys[c] = path.clone();
            walk(doc, c, path, keys);
            path.truncate(len);
        }
    }
    let mut keys = vec![String::new(); doc.nodes.len()];
    walk(doc, ROOT, &mut String::new(), &mut keys);
    keys
}

/// Problemas de un esquema convertidos al formato común.
pub fn schema_issues(main: &Schema, all: &Schema) -> Vec<Issue> {
    validate::check_schema(main, all)
        .into_iter()
        .map(|i| Issue { message: i.message, node: i.node, attr: None })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_keys_are_paths() {
        let doc = Document::parse("<a xmlns:p='urn:p'><b/>t<b/><!--c--><p:x/><?pi d?></a>").unwrap();
        let keys = stable_keys(&doc);
        let mut got: Vec<&str> = keys.iter().map(String::as_str).filter(|k| !k.is_empty()).collect();
        got.sort_unstable();
        assert_eq!(got, ["/a[1]", "/a[1]/b[1]", "/a[1]/b[2]", "/a[1]/comment()[1]", "/a[1]/p:x[1]", "/a[1]/pi()[1]", "/a[1]/text()[1]"]);
    }

    #[test]
    fn stable_keys_with_many_distinct_names() {
        let src: String = std::iter::once("<r>".to_string()).chain((0..100).map(|i| format!("<e{i}/><e{i}/>"))).chain(std::iter::once("</r>".to_string())).collect();
        let doc = Document::parse(&src).unwrap();
        let keys = stable_keys(&doc);
        assert!(keys.iter().any(|k| k == "/r[1]/e99[2]"));
        assert!(keys.iter().any(|k| k == "/r[1]/e0[2]"));
    }
}
