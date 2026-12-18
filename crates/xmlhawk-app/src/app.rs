//! Ventana principal de XMLHawk.

use xmlhawk_core::i18n::{l, set_lang, Lang};
use xmlhawk_core::tr;
use crate::grid_view::{self, GridAction};
use crate::helpers;
use crate::tab::EditTarget;
use xmlhawk_core::assist::Assist;
use xmlhawk_core::generate::{self, GenOptions};
use xmlhawk_core::infer::{self, InferOptions, InferStyle};
use crate::samples;
use crate::schema_view;
use crate::tab::{schema_issues, DocTab, Encoding, ValidationKind, ValidationState, View};
use crate::validation::{self as schemas, Source};
use crate::text_view::{self, HighlightCache};
use crate::theme::{self, icon, with_icon, *};
use crate::outline;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, RichText};
use xmlhawk_core::doc::{Document, NodeId, NodeKind};
use xmlhawk_core::xpath::{self, XPathItem};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use xmlhawk_core::xsd::Schema;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Info,
    Ok,
    Warn,
    Error,
}

struct Message {
    level: Level,
    text: String,
    tab: Option<u64>,
    offset: Option<usize>,
    time: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Messages,
    Validation,
    XPath,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    recent: Vec<String>,
    show_left: bool,
    show_bottom: bool,
    /// Panel de ayudantes de entrada.
    show_helpers: bool,
    /// Tema oscuro (el de la marca) o claro.
    dark: bool,
    /// Idioma elegido; si no hay, el del sistema.
    lang: Option<Lang>,
    /// Descargar los esquemas `http://` y `https://` que piden los documentos.
    remote_schemas: bool,
    /// Lista de componentes en la vista de esquema.
    show_components: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { recent: Vec::new(), show_left: true, show_bottom: true, show_helpers: true, dark: true, lang: None, remote_schemas: true, show_components: true }
    }
}

/// Estado del diálogo «Generar XML de ejemplo».
struct GenDialog {
    schema: Arc<xmlhawk_core::xsd::Schema>,
    roots: Vec<String>,
    opts: GenOptions,
    /// Esquema del que se genera (para mostrar).
    label: String,
}

/// Estado del diálogo «Generar esquema XSD».
struct InferDialog {
    /// Pestaña del documento de origen.
    tab: u64,
    label: String,
    opts: InferOptions,
    /// Guardar el XSD junto al documento y asignárselo.
    assign: bool,
    /// Archivo donde se guardaría (si el documento está guardado).
    target: Option<PathBuf>,
}

enum Pending {
    CloseTab(usize),
    Exit,
}

pub struct XmlHawkApp {
    tabs: Vec<DocTab>,
    active: usize,
    next_id: u64,
    messages: Vec<Message>,
    bottom: BottomTab,
    settings: Settings,
    caches: HashMap<u64, HighlightCache>,
    last_selection: (u64, Option<NodeId>),
    pending: Option<Pending>,
    about: bool,
    shortcuts_help: bool,
    /// Diálogo «Generar XML de ejemplo» abierto.
    gen_dialog: Option<GenDialog>,
    /// Diálogo «Generar esquema XSD» abierto.
    infer_dialog: Option<InferDialog>,
    focus_xpath: bool,
    allow_exit: bool,
    untitled: u32,
    window_title: String,
    /// Validación que esperaba a que se descargara un esquema: (pestaña, generación).
    revalidate_after_download: Option<(u64, u64)>,
    /// Diálogo «Esquemas descargados» abierto.
    remote_dialog: bool,
    /// Medición de fotogramas (con `XMLHAWK_PROFILE=1`).
    profile: Option<Profile>,
    /// Número y comienzo del último fotograma (para limitar los fotogramas por segundo).
    last_frame: Option<(u64, std::time::Instant)>,
    /// Lo que se esperó en el último fotograma (no cuenta como trabajo).
    frame_wait: std::time::Duration,
    /// Sugerencias del panel de ayudantes ya calculadas.
    helper_cache: helpers::Cache,
    /// Ruta XPath de la selección en la barra de estado: (pestaña, versión, nodo).
    status_path: Option<((u64, u64, NodeId), String)>,
}

/// Cuenta los fotogramas y su tiempo de CPU y lo escribe cada dos segundos
/// (para medir el rendimiento; se activa con `XMLHAWK_PROFILE=1`).
/// ¿Se pidió medir el rendimiento (`XMLHAWK_PROFILE`)?
pub fn profiling() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("XMLHAWK_PROFILE").is_some())
}

struct Profile {
    since: std::time::Instant,
    frames: u32,
    total: f32,
    max: f32,
}

impl Profile {
    fn from_env() -> Option<Profile> {
        profiling().then(|| Profile { since: std::time::Instant::now(), frames: 0, total: 0.0, max: 0.0 })
    }

    fn frame(&mut self, cpu: Option<f32>) {
        let cpu = cpu.unwrap_or(0.0) * 1000.0;
        self.frames += 1;
        self.total += cpu;
        self.max = self.max.max(cpu);
        let elapsed = self.since.elapsed().as_secs_f32();
        if elapsed >= 2.0 {
            eprintln!(
                "perf: {:5.1} fps  cpu media {:6.2} ms  máx {:6.2} ms  ({} fotogramas)",
                self.frames as f32 / elapsed,
                self.total / self.frames.max(1) as f32,
                self.max,
                self.frames
            );
            *self = Profile { since: std::time::Instant::now(), frames: 0, total: 0.0, max: 0.0 };
        }
    }
}

const NEW_DOC_ES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<raiz>\n  <elemento atributo=\"valor\">texto</elemento>\n</raiz>\n";
const NEW_DOC_EN: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n  <element attribute=\"value\">text</element>\n</root>\n";

fn sc(mods: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods, key)
}
const CTRL: Modifiers = Modifiers::COMMAND;
fn ctrl_shift() -> Modifiers {
    Modifiers::COMMAND | Modifiers::SHIFT
}

/// Hora local de un mensaje.
fn now() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

impl XmlHawkApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        let settings: Settings = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        theme::setup(&cc.egui_ctx, settings.dark);
        let lang = settings
            .lang
            .unwrap_or_else(|| Lang::from_tag(&sys_locale::get_locale().unwrap_or_default()));
        set_lang(lang);
        crate::remote::init(&cc.egui_ctx, settings.remote_schemas);
        let mut app = XmlHawkApp {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            messages: Vec::new(),
            bottom: BottomTab::Messages,
            settings,
            caches: HashMap::new(),
            last_selection: (0, None),
            pending: None,
            about: false,
            shortcuts_help: false,
            gen_dialog: None,
            infer_dialog: None,
            focus_xpath: false,
            allow_exit: false,
            untitled: 0,
            window_title: String::new(),
            revalidate_after_download: None,
            remote_dialog: false,
            profile: Profile::from_env(),
            last_frame: None,
            frame_wait: std::time::Duration::ZERO,
            helper_cache: helpers::Cache::default(),
            status_path: None,
        };
        for f in files {
            app.open_path(&f);
        }
        if app.tabs.is_empty() {
            app.open_sample(samples::CATALOGO_XSD_NAME);
            app.open_sample(samples::CATALOGO_XML_NAME);
            app.msg(Level::Info, l("Bienvenido a XMLHawk. Se han abierto dos ejemplos: un catálogo XML y su esquema XSD.", "Welcome to XMLHawk. Two samples have been opened: an XML catalog and its XSD schema."), None, None);
        }
        app
    }

    /// Cambia el idioma y vuelve a analizar los documentos para traducir sus mensajes.
    fn set_language(&mut self, lang: Lang) {
        self.settings.lang = Some(lang);
        set_lang(lang);
        for t in &mut self.tabs {
            t.reparse();
        }
        self.window_title.clear();
    }

    fn msg(&mut self, level: Level, text: impl Into<String>, tab: Option<u64>, offset: Option<usize>) {
        self.messages.push(Message { level, text: text.into(), tab, offset, time: now() });
        if self.messages.len() > 500 {
            self.messages.remove(0);
        }
    }

    fn add_tab(&mut self, tab: DocTab) {
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn new_document(&mut self) {
        self.untitled += 1;
        let id = self.new_id();
        let mut t = DocTab::new(id, tr!("Sin título {}.xml", "Untitled {}.xml", self.untitled), l(NEW_DOC_ES, NEW_DOC_EN).to_string(), None, Encoding::Utf8 { bom: false });
        t.view = View::Text;
        self.add_tab(t);
    }

    fn open_sample(&mut self, name: &str) {
        if let Some(text) = samples::get(name) {
            if let Some(i) = self.tabs.iter().position(|t| t.path.is_none() && t.title == name) {
                self.active = i;
                return;
            }
            let id = self.new_id();
            let t = DocTab::new(id, name.to_string(), text.to_string(), None, Encoding::Utf8 { bom: false });
            self.add_tab(t);
        }
    }

    fn open_path(&mut self, path: &Path) {
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_deref() == Some(path)) {
            self.active = i;
            return;
        }
        let id = self.new_id();
        match DocTab::open(id, path) {
            Ok(t) => {
                let ok = t.error.is_none();
                let title = t.title.clone();
                let err = t.error.as_ref().map(|e| (e.message.clone(), e.pos, e.offset));
                self.add_tab(t);
                self.remember(path);
                if ok {
                    self.msg(Level::Info, tr!("Abierto {title}", "Opened {title}"), Some(id), None);
                } else if let Some((m, pos, off)) = err {
                    self.msg(
                        Level::Error,
                        tr!("{title}: no está bien formado — {m} (línea {}, columna {})", "{title}: not well-formed — {m} (line {}, column {})", pos.line, pos.col),
                        Some(id),
                        Some(off),
                    );
                    self.bottom = BottomTab::Messages;
                }
            }
            Err(e) => self.msg(Level::Error, tr!("No se pudo abrir {}: {e}", "Could not open {}: {e}", path.display()), None, None),
        }
    }

    fn remember(&mut self, path: &Path) {
        let s = path.display().to_string();
        self.settings.recent.retain(|r| *r != s);
        self.settings.recent.insert(0, s);
        self.settings.recent.truncate(10);
    }

    fn open_dialog(&mut self) {
        let mut dlg = rfd::FileDialog::new()
            .set_title(l("Abrir documento XML", "Open XML document"))
            .add_filter(l("Documentos XML", "XML documents"), &["xml", "xsd", "xsl", "xslt", "svg", "wsdl", "rss", "atom", "xhtml", "config", "csproj", "plist", "kml", "gpx", "dita"])
            .add_filter(l("Todos los archivos", "All files"), &["*"]);
        if let Some(dir) = self.tabs.get(self.active).and_then(|t| t.path.as_ref()).and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        if let Some(files) = dlg.pick_files() {
            for f in files {
                self.open_path(&f);
            }
        }
    }

    fn save_active(&mut self, save_as: bool) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        if save_as || tab.path.is_none() {
            let mut dlg = rfd::FileDialog::new()
                .set_title(l("Guardar como", "Save as"))
                .set_file_name(&tab.title)
                .add_filter(l("Documentos XML", "XML documents"), &["xml", "xsd", "xsl", "xslt"])
                .add_filter(l("Todos los archivos", "All files"), &["*"]);
            if let Some(dir) = tab.path.as_ref().and_then(|p| p.parent()) {
                dlg = dlg.set_directory(dir);
            }
            match dlg.save_file() {
                Some(p) => {
                    tab.title = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    tab.path = Some(p);
                }
                None => return,
            }
        }
        let id = tab.id;
        let title = tab.title.clone();
        let path = tab.path.clone();
        match tab.save() {
            Ok(()) => {
                if let Some(p) = path {
                    self.remember(&p);
                }
                self.msg(Level::Ok, tr!("Guardado {title}", "Saved {title}"), Some(id), None);
            }
            Err(e) => self.msg(Level::Error, tr!("No se pudo guardar {title}: {e}", "Could not save {title}: {e}"), Some(id), None),
        }
    }

    fn close_tab(&mut self, i: usize, force: bool) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs[i].dirty && !force {
            self.pending = Some(Pending::CloseTab(i));
            return;
        }
        let t = self.tabs.remove(i);
        self.caches.remove(&t.id);
        if self.active >= self.tabs.len() && !self.tabs.is_empty() {
            self.active = self.tabs.len() - 1;
        } else if i < self.active {
            self.active -= 1;
        }
    }

    fn check_well_formed(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let (id, title) = (tab.id, tab.title.clone());
        match &tab.error {
            Some(e) => {
                let (m, pos, off) = (e.message.clone(), e.pos, e.offset);
                self.msg(
                    Level::Error,
                    tr!("{title}: no está bien formado — {m} (línea {}, columna {})", "{title}: not well-formed — {m} (line {}, column {})", pos.line, pos.col),
                    Some(id),
                    Some(off),
                );
            }
            None => {
                let n = tab.doc.as_ref().map(|d| d.element_count()).unwrap_or(0);
                let extra = if tab.is_xsd() { l(" Es un esquema XSD.", " It is an XSD schema.") } else { "" };
                self.msg(Level::Ok, tr!("{title}: el documento está bien formado ({n} elementos).{extra}", "{title}: the document is well-formed ({n} elements).{extra}"), Some(id), None);
            }
        }
        self.bottom = BottomTab::Messages;
        self.settings.show_bottom = true;
    }

    fn pretty_print(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Some(doc) = tab.current_doc() else {
            let id = tab.id;
            self.msg(Level::Warn, l("No se puede formatear: el documento no está bien formado.", "Cannot format: the document is not well-formed."), Some(id), None);
            return;
        };
        let unit = xmlhawk_core::edit::indent_unit(&tab.source, doc);
        let out = xmlhawk_core::format::pretty_print(&tab.source, doc, &unit);
        tab.replace_all(out);
        let id = tab.id;
        self.msg(Level::Ok, l("Documento formateado con sangría.", "Document pretty-printed."), Some(id), None);
    }

    /// Busca el esquema indicado en el documento (xsi:noNamespaceSchemaLocation / xsi:schemaLocation).
    fn open_assigned_schema(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(doc) = tab.doc.as_ref() else { return };
        let location = doc.root_element().and_then(|r| {
            let n = doc.node(r);
            let xsi = "http://www.w3.org/2001/XMLSchema-instance";
            n.attributes
                .iter()
                .find(|a| a.name.ns.as_deref() == Some(xsi) && a.name.local == "noNamespaceSchemaLocation")
                .map(|a| a.value.trim().to_string())
                .or_else(|| {
                    n.attributes
                        .iter()
                        .find(|a| a.name.ns.as_deref() == Some(xsi) && a.name.local == "schemaLocation")
                        .and_then(|a| a.value.split_whitespace().nth(1).map(str::to_string))
                })
        });
        let id = tab.id;
        let Some(loc) = location else {
            self.msg(Level::Warn, l("El documento no indica ningún esquema (xsi:noNamespaceSchemaLocation o xsi:schemaLocation).", "The document does not reference any schema (xsi:noNamespaceSchemaLocation or xsi:schemaLocation)."), Some(id), None);
            return;
        };
        let base = match &tab.path {
            Some(p) => Some(Source::File(p.clone())),
            None => samples::get(&tab.title).map(|_| Source::Sample(tab.title.clone())),
        };
        match schemas::resolve_location(base.as_ref(), &loc) {
            Ok(Source::File(p)) if p.exists() => self.open_path(&p),
            Ok(Source::Sample(n)) => self.open_sample(&n),
            // De Internet: se abre la copia descargada.
            Ok(Source::Remote(u)) => match crate::remote::get(&u) {
                Ok(_) => match crate::remote::cache_path(&u) {
                    Some(p) => self.open_path(&p),
                    None => self.msg(Level::Warn, tr!("No se encuentra el esquema «{loc}».", "Schema “{loc}” not found."), Some(id), None),
                },
                Err(crate::remote::Fetch::Pending) => self.msg(
                    Level::Info,
                    tr!("Descargando {u}… Vuelve a intentarlo en un momento.", "Downloading {u}… Try again in a moment."),
                    Some(id),
                    None,
                ),
                Err(crate::remote::Fetch::Disabled) => self.msg(
                    Level::Warn,
                    tr!("La descarga de esquemas de Internet está desactivada (XML → Descargar esquemas de Internet).", "Downloading schemas from the Internet is turned off (XML → Download schemas from the Internet)."),
                    Some(id),
                    None,
                ),
                Err(crate::remote::Fetch::Failed(m)) => self.msg(Level::Error, m, Some(id), None),
            },
            Ok(Source::File(_)) => self.msg(Level::Warn, tr!("No se encuentra el esquema «{loc}».", "Schema “{loc}” not found."), Some(id), None),
            Err(e) => self.msg(Level::Warn, e, Some(id), None),
        }
    }

    fn evaluate_xpath(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let expr = tab.xpath.expr.trim().to_string();
        if expr.is_empty() {
            return;
        }
        let Some(doc) = tab.doc.as_ref().filter(|_| tab.doc_current) else {
            tab.xpath.result = Some(Err(l("El documento no está bien formado.", "The document is not well-formed.").into()));
            return;
        };
        let start = std::time::Instant::now();
        if tab.xpath.prepared.as_ref().is_none_or(|(v, _)| *v != tab.version) {
            tab.xpath.prepared = xpath::Prepared::new(doc).ok().map(|p| (tab.version, p));
        }
        let outcome = match tab.xpath.prepared.as_mut() {
            Some((_, prepared)) => prepared.evaluate(doc, &expr),
            None => xpath::evaluate(doc, &expr),
        };
        match outcome {
            Ok(out) => {
                tab.xpath.default_ns = out.default_namespace;
                tab.xpath.result = Some(Ok(out.items));
            }
            Err(e) => tab.xpath.result = Some(Err(e)),
        }
        tab.xpath.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    }

    fn jump_to_offset(&mut self, tab_id: u64, offset: usize) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == tab_id) {
            self.active = i;
            let t = &mut self.tabs[i];
            let end = t.source[offset.min(t.source.len())..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| offset + i)
                .unwrap_or(t.source.len());
            t.pending_jump = Some(offset.min(t.source.len())..end);
            t.view = View::Text;
        }
    }

    /// Valida el documento activo (o comprueba el esquema si es un XSD).
    fn validate_active(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let (id, title) = (tab.id, tab.title.clone());
        let Some(doc) = tab.current_doc() else {
            let off = tab.error.as_ref().map(|e| e.offset);
            self.msg(Level::Error, tr!("{title}: no se puede validar porque no está bien formado.", "{title}: cannot validate because it is not well-formed."), Some(id), off);
            return;
        };
        let base = match &tab.path {
            Some(p) => Some(Source::File(p.clone())),
            None => samples::get(&tab.title).map(|_| Source::Sample(tab.title.clone())),
        };
        let tabs = &self.tabs;
        let opener = |p: &Path| tabs.iter().find(|t| t.path.as_deref() == Some(p)).map(|t| t.source.clone());
        let mut warnings = Vec::new();
        let state = if let Some(st) = &tab.schema {
            // Un esquema: comprobar que sus referencias se resuelven, con sus inclusiones.
            let main = &st.schema;
            let mut roots = Vec::new();
            for inc in &main.includes {
                let Some(loc) = &inc.location else { continue };
                match schemas::resolve_location(base.as_ref(), loc) {
                    Ok(s) => {
                        let cham = if inc.kind == xmlhawk_core::xsd::IncludeKind::Import { None } else { main.target_ns.clone() };
                        roots.push((s, cham, Some(inc.kind)));
                    }
                    Err(w) => {
                        if inc.namespace.as_deref() != Some("http://www.w3.org/XML/1998/namespace") {
                            warnings.push(w);
                        }
                    }
                }
            }
            // Un archivo incluido que falta es un aviso; se comprueba lo demás.
            let loaded = if roots.is_empty() {
                Ok(schemas::Loaded { schema: Schema::default(), files: Vec::new(), warnings: Vec::new() })
            } else {
                schemas::load_parts(roots, &opener, false).map(schemas::Parts::merged)
            };
            match loaded {
                Ok(l) => {
                    warnings.extend(l.warnings.iter().cloned());
                    let label = if l.files.is_empty() { title.clone() } else { tr!("{title} y {} incluidos", "{title} and {} included", l.files.len()) };
                    let included = Arc::new(l.schema);
                    let mut all = main.clone();
                    all.merge((*included).clone());
                    ValidationState {
                        kind: ValidationKind::SchemaCheck,
                        issues: schema_issues(main, &all),
                        schema: Some(included),
                        label,
                        load_error: None,
                        stale: false,
                    }
                }
                Err(e) => ValidationState {
                    kind: ValidationKind::SchemaCheck,
                    schema: None,
                    label: title.clone(),
                    issues: Vec::new(),
                    load_error: Some(e),
                    stale: false,
                },
            }
        } else {
            let locs = schemas::schema_locations(doc);
            if locs.is_empty() {
                self.msg(
                    Level::Warn,
                    tr!("{title} no indica ningún esquema. Usa XML → Asignar esquema… para elegir uno.", "{title} does not reference any schema. Use XML → Assign schema… to choose one."),
                    Some(id),
                    None,
                );
                self.bottom = BottomTab::Messages;
                return;
            }
            let mut roots = Vec::new();
            let mut error = None;
            for loc in locs {
                match schemas::resolve_location(base.as_ref(), &loc) {
                    Ok(s) => roots.push((s, None)),
                    Err(e) => error = Some(e),
                }
            }
            let loaded = match error {
                Some(e) => Err(e),
                None => schemas::load(roots, &opener),
            };
            match loaded {
                Ok(l) => {
                    warnings.extend(l.warnings.iter().cloned());
                    let label = l.label();
                    let schema = Arc::new(l.schema);
                    ValidationState {
                        kind: ValidationKind::Instance,
                        issues: xmlhawk_core::validate::validate(doc, &schema),
                        schema: Some(schema),
                        label,
                        load_error: None,
                        stale: false,
                    }
                }
                Err(e) => ValidationState {
                    kind: ValidationKind::Instance,
                    schema: None,
                    label: String::new(),
                    issues: Vec::new(),
                    load_error: Some(e),
                    stale: false,
                },
            }
        };
        for w in warnings {
            self.msg(Level::Warn, w, Some(id), None);
        }
        match (&state.load_error, state.issues.len(), state.kind) {
            (Some(e), _, _) => self.msg(Level::Error, tr!("{title}: no se pudo cargar el esquema. {e}", "{title}: the schema could not be loaded. {e}"), Some(id), None),
            (None, 0, ValidationKind::Instance) => {
                self.msg(Level::Ok, tr!("{title} es válido según {}.", "{title} is valid according to {}.", state.label), Some(id), None)
            }
            (None, 0, ValidationKind::SchemaCheck) => {
                self.msg(Level::Ok, tr!("{title}: el esquema es correcto; todas sus referencias se resuelven.", "{title}: the schema is correct; all its references resolve."), Some(id), None)
            }
            (None, n, ValidationKind::Instance) => self.msg(
                Level::Error,
                tr!("{title} no es válido según {}: {n} {}.", "{title} is not valid according to {}: {n} {}.", state.label, if n == 1 { l("error", "error") } else { l("errores", "errors") }),
                Some(id),
                None,
            ),
            (None, n, ValidationKind::SchemaCheck) => self.msg(
                Level::Error,
                tr!("{title}: {n} {} en el esquema.", "{title}: {n} {} in the schema.", if n == 1 { l("problema", "problem") } else { l("problemas", "problems") }),
                Some(id),
                None,
            ),
        }
        self.bottom = if state.is_valid() { BottomTab::Messages } else { BottomTab::Validation };
        self.settings.show_bottom = true;
        // Si falta algún esquema que se está descargando, validar otra vez al terminar.
        self.revalidate_after_download = crate::remote::pending().then(|| (id, crate::remote::generation()));
        let t = &mut self.tabs[self.active];
        if state.kind == ValidationKind::Instance {
            if let Some(schema) = &state.schema {
                // El mismo esquema sirve para los ayudantes de entrada.
                t.assist_schema = Some(schema.clone());
                t.assist_error = None;
            }
        }
        t.validation = Some(state);
    }

    /// Abre el diálogo de generación con el esquema del documento activo
    /// (el propio XSD con sus inclusiones, o el esquema asignado a un XML).
    fn open_generate_dialog(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let id = tab.id;
        let base = match &tab.path {
            Some(p) => Some(Source::File(p.clone())),
            None => samples::get(&tab.title).map(|_| Source::Sample(tab.title.clone())),
        };
        // Ubicación absoluta (o de ejemplo), para que el documento nuevo la encuentre aunque no esté guardado.
        let location_of = |s: &Source| match s {
            Source::File(p) => {
                let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                let txt = p.to_string_lossy().replace('\\', "/");
                txt.strip_prefix("//?/").map(str::to_string).unwrap_or(txt)
            }
            Source::Sample(n) => n.clone(),
            Source::Remote(u) => u.clone(),
        };
        let (schema, location, label, preferred_root) = if let Some(st) = &tab.schema {
            // `full` ya lleva los esquemas incluidos o importados.
            let shown = st.showing.and_then(|(c, i)| {
                (c == crate::tab::Component::Element).then(|| st.full.elements.get(i).map(|e| e.name.clone())).flatten()
            });
            (Arc::new(st.full.clone()), base.as_ref().map(location_of), tab.title.clone(), shown)
        } else if let (Some(schema), Some(doc)) = (tab.assist_schema.clone(), tab.doc.as_ref()) {
            let loc = schemas::schema_locations(doc)
                .first()
                .and_then(|l| schemas::resolve_location(base.as_ref(), l).ok())
                .map(|s| location_of(&s));
            let root = doc.root_element().map(|r| doc.node(r).name.local.clone());
            let label = loc.clone().unwrap_or_default();
            (schema, loc, label, root)
        } else {
            self.msg(
                Level::Warn,
                l(
                    "Para generar un XML de ejemplo abre un XSD o un XML con esquema asignado.",
                    "To generate a sample XML, open an XSD or an XML document with an assigned schema.",
                ),
                Some(id),
                None,
            );
            return;
        };
        let roots = generate::root_candidates(&schema);
        if roots.is_empty() {
            self.msg(
                Level::Warn,
                l("El esquema no declara ningún elemento global.", "The schema declares no global elements."),
                Some(id),
                None,
            );
            return;
        }
        let root = preferred_root.filter(|r| roots.contains(r)).unwrap_or_else(|| roots[0].clone());
        let opts = GenOptions { root: Some(root), schema_location: location, ..Default::default() };
        self.gen_dialog = Some(GenDialog { schema, roots, opts, label });
    }

    fn generate_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(dlg) = self.gen_dialog.as_mut() else { return };
        let mut run = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("generar-xml")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(l("Generar XML de ejemplo", "Generate sample XML"));
            ui.label(RichText::new(tr!("A partir de {}", "From {}", dlg.label)).color(c().muted));
            ui.add_space(8.0);
            egui::Grid::new("opciones-generar").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label(l("Elemento raíz", "Root element"));
                let current = dlg.opts.root.clone().unwrap_or_default();
                egui::ComboBox::from_id_salt("raiz-generar").selected_text(&current).width(220.0).show_ui(ui, |ui| {
                    for r in &dlg.roots {
                        if ui.selectable_label(current == *r, r).clicked() {
                            dlg.opts.root = Some(r.clone());
                        }
                    }
                });
                ui.end_row();
                ui.label(l("Repeticiones", "Repetitions"));
                ui.add(egui::DragValue::new(&mut dlg.opts.repeat).range(1..=5))
                    .on_hover_text(l("Copias de los elementos que se pueden repetir.", "Copies of repeatable elements."));
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.checkbox(&mut dlg.opts.optional_elements, l("Incluir elementos opcionales", "Include optional elements"));
            ui.checkbox(&mut dlg.opts.optional_attributes, l("Incluir atributos opcionales", "Include optional attributes"));
            ui.checkbox(&mut dlg.opts.sample_values, l("Rellenar los textos con datos de ejemplo", "Fill text with sample data"));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button(with_icon(icon::FILE_CODE, l("Generar", "Generate")))).clicked() {
                    run = true;
                }
                if ui.button(l("Cancelar", "Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if cancel || modal.should_close() {
            self.gen_dialog = None;
            return;
        }
        if !run {
            return;
        }
        let Some(dlg) = self.gen_dialog.take() else { return };
        match generate::generate(&dlg.schema, &dlg.opts) {
            Ok(xml) => {
                let root = dlg.opts.root.clone().unwrap_or_else(|| "documento".into());
                let title = tr!("{}-ejemplo.xml", "{}-sample.xml", root);
                let id = self.new_id();
                let mut t = DocTab::new(id, title.clone(), xml, None, Encoding::Utf8 { bom: false });
                t.view = View::Grid;
                t.dirty = true;
                self.add_tab(t);
                self.msg(Level::Ok, tr!("Generado {} a partir de {}.", "Generated {} from {}.", title, dlg.label), Some(id), None);
                if dlg.opts.schema_location.is_some() {
                    self.validate_active();
                }
            }
            Err(e) => self.msg(Level::Error, e, None, None),
        }
    }

    /// Abre el diálogo para inferir un esquema XSD del documento activo.
    fn open_infer_dialog(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let id = tab.id;
        if tab.is_xsd() {
            self.msg(Level::Warn, l("Este documento ya es un esquema XSD.", "This document is already an XSD schema."), Some(id), None);
            return;
        }
        let Some(doc) = tab.current_doc() else {
            self.msg(Level::Warn, l("Corrige primero los errores de formato del documento.", "Fix the document's well-formedness errors first."), Some(id), None);
            return;
        };
        if doc.root_element().is_none() {
            self.msg(Level::Warn, l("El documento no tiene elemento raíz.", "The document has no root element."), Some(id), None);
            return;
        }
        // Primer nombre libre junto al documento: datos.xsd, datos-2.xsd…
        let target = tab.path.as_ref().and_then(|p| {
            let dir = p.parent()?;
            let stem = p.file_stem()?.to_string_lossy().into_owned();
            (1..100)
                .map(|n| if n == 1 { dir.join(format!("{stem}.xsd")) } else { dir.join(format!("{stem}-{n}.xsd")) })
                .find(|c| !c.exists())
        });
        let opts = InferOptions { source_name: Some(tab.title.clone()), ..Default::default() };
        self.infer_dialog = Some(InferDialog { tab: id, label: tab.title.clone(), opts, assign: target.is_some(), target });
    }

    fn infer_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(dlg) = self.infer_dialog.as_mut() else { return };
        let mut run = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("generar-xsd")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(l("Generar esquema XSD", "Generate XSD schema"));
            ui.label(RichText::new(tr!("A partir de {}", "From {}", dlg.label)).color(c().muted));
            ui.add_space(8.0);
            ui.label(RichText::new(l("Organización de los tipos", "Type layout")).font(semibold(14.0)));
            ui.radio_value(&mut dlg.opts.style, InferStyle::Nested, l("Tipos anónimos anidados en cada elemento", "Anonymous types nested in each element"))
                .on_hover_text(l("Un solo elemento global; cada hijo se describe dentro de su padre.", "A single global element; each child is described inside its parent."));
            ui.radio_value(&mut dlg.opts.style, InferStyle::GlobalTypes, l("Un tipo complejo con nombre por elemento", "One named complex type per element"))
                .on_hover_text(l("Los elementos con el mismo nombre comparten tipo, aunque estén en sitios distintos.", "Elements with the same name share a type, wherever they appear."));
            ui.add_space(6.0);
            ui.label(RichText::new(l("Contenido", "Content")).font(semibold(14.0)));
            ui.checkbox(&mut dlg.opts.detect_types, l("Detectar tipos de datos (número, fecha, lógico…)", "Detect data types (number, date, boolean…)"));
            ui.add_enabled(dlg.opts.detect_types, egui::Checkbox::new(&mut dlg.opts.enumerations, l("Enumeraciones para listas cortas de valores repetidos", "Enumerations for short lists of repeated values")));
            ui.checkbox(&mut dlg.opts.unbounded, l("Los elementos repetidos admiten cualquier número", "Repeated elements allow any number"))
                .on_hover_text(l("Si se desmarca, el máximo es el número de veces que aparecen.", "If unchecked, the maximum is the number of times they appear."));
            ui.add_space(6.0);
            match &dlg.target {
                Some(p) => {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.checkbox(&mut dlg.assign, tr!("Guardar como {} junto al documento y asignarlo", "Save as {} next to the document and assign it", name));
                }
                None => {
                    ui.add_enabled(false, egui::Checkbox::new(&mut false, l("Guardar junto al documento y asignarlo", "Save next to the document and assign it")))
                        .on_disabled_hover_text(l("Guarda primero el documento.", "Save the document first."));
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary_button(with_icon(icon::SCHEMA, l("Generar", "Generate")))).clicked() {
                    run = true;
                }
                if ui.button(l("Cancelar", "Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if cancel || modal.should_close() {
            self.infer_dialog = None;
            return;
        }
        if !run {
            return;
        }
        let Some(dlg) = self.infer_dialog.take() else { return };
        let Some(src) = self.tabs.iter().position(|t| t.id == dlg.tab) else { return };
        let Some(doc) = self.tabs[src].current_doc() else { return };
        let xsd = match infer::infer_schema(&[doc], &dlg.opts) {
            Ok(x) => x,
            Err(e) => {
                self.msg(Level::Error, e, Some(dlg.tab), None);
                return;
            }
        };
        let stem = Path::new(&dlg.label).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "esquema".into());
        let target = dlg.target.filter(|_| dlg.assign);
        let id = self.new_id();
        let title = match &target {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            // Sin guardar: un nombre que no se confunda con un archivo existente.
            None => tr!("{}-generado.xsd", "{}-generated.xsd", stem),
        };
        let mut t = DocTab::new(id, title.clone(), xsd, target.clone(), Encoding::Utf8 { bom: false });
        t.view = View::Schema;
        let mut saved = false;
        if target.is_some() {
            match t.save() {
                Ok(()) => saved = true,
                Err(e) => {
                    self.msg(Level::Error, tr!("No se pudo guardar {title}: {e}", "Could not save {title}: {e}"), Some(id), None);
                    t.path = None;
                }
            }
        }
        if !saved {
            t.dirty = true;
        }
        let text = if saved {
            tr!("Generado {} a partir de {} y asignado al documento.", "Generated {} from {} and assigned it to the document.", title, dlg.label)
        } else {
            tr!(
                "Generado {} a partir de {}. Guárdalo y usa «Asignar esquema…» para validar con él.",
                "Generated {} from {}. Save it and use “Assign schema…” to validate with it.",
                title,
                dlg.label
            )
        };
        self.msg(Level::Ok, text, Some(id), None);
        if let (true, Some(p)) = (saved, &target) {
            self.remember(p);
            // Asignar el esquema al documento de origen y validarlo.
            let tab = &mut self.tabs[src];
            if let Some(doc) = tab.current_doc() {
                let patches = schemas::assign_patches(doc, &title);
                tab.apply_patches(patches);
            }
            self.active = src;
            self.validate_active();
        }
        self.add_tab(t);
    }

    /// Elige un XSD y lo indica en el documento (xsi:noNamespaceSchemaLocation o xsi:schemaLocation).
    fn assign_schema(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let id = tab.id;
        if tab.is_xsd() {
            self.msg(Level::Warn, l("Este documento ya es un esquema XSD.", "This document is already an XSD schema."), Some(id), None);
            return;
        }
        if tab.current_doc().is_none() {
            self.msg(Level::Warn, l("Corrige primero los errores de formato del documento.", "Fix the document's well-formedness errors first."), Some(id), None);
            return;
        }
        let mut dlg = rfd::FileDialog::new()
            .set_title(l("Asignar esquema XSD", "Assign XSD schema"))
            .add_filter(l("Esquemas XSD", "XSD schemas"), &["xsd"])
            .add_filter(l("Todos los archivos", "All files"), &["*"]);
        if let Some(dir) = tab.path.as_ref().and_then(|p| p.parent()) {
            dlg = dlg.set_directory(dir);
        }
        let Some(file) = dlg.pick_file() else { return };
        let tab = &mut self.tabs[self.active];
        let loc = match tab.path.as_ref().and_then(|p| p.parent()) {
            Some(dir) => schemas::relative_path(dir, &file),
            None => file.to_string_lossy().replace('\\', "/"),
        };
        let Some(doc) = tab.current_doc() else { return };
        let patches = schemas::assign_patches(doc, &loc);
        tab.apply_patches(patches);
        self.msg(Level::Info, tr!("Esquema asignado: {loc}", "Schema assigned: {loc}"), Some(id), None);
        self.validate_active();
    }

    fn validation_ui(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let mut select = None;
        let mut rerun = false;
        let mut clear = false;
        match &tab.validation {
            None => {
                ui.label(
                    RichText::new(
                        l("Pulsa F8 para validar el documento contra su esquema XSD. En un XSD, F8 comprueba que todas sus referencias se resuelven.", "Press F8 to validate the document against its XSD schema. In an XSD, F8 checks that all its references resolve."),
                    )
                    .color(c().muted),
                );
                if ui.add(theme::primary_button(with_icon(icon::VALIDATE, l("Validar (F8)", "Validate (F8)")))).clicked() {
                    rerun = true;
                }
            }
            Some(v) => {
                ui.horizontal(|ui| {
                    if let Some(e) = &v.load_error {
                        ui.colored_label(c().warn, format!("⚠ {e}"));
                    } else if v.issues.is_empty() {
                        let text = match v.kind {
                            ValidationKind::Instance => tr!("✔ Válido según {}", "✔ Valid according to {}", v.label),
                            ValidationKind::SchemaCheck => l("✔ Esquema correcto: todas las referencias se resuelven", "✔ Schema correct: all references resolve").to_string(),
                        };
                        ui.colored_label(c().ok, text);
                    } else {
                        let n = v.issues.len();
                        let what = if n == 1 { "1 error".to_string() } else { tr!("{n} errores", "{n} errors") };
                        let text = match v.kind {
                            ValidationKind::Instance => tr!("✖ {what} según {}", "✖ {what} according to {}", v.label),
                            ValidationKind::SchemaCheck => tr!("✖ {what} en el esquema", "✖ {what} in the schema"),
                        };
                        ui.colored_label(c().error, RichText::new(text).strong());
                    }
                    if v.stale {
                        ui.label(RichText::new(l("(sin actualizar: el texto tiene errores de formato)", "(not updated: the text has well-formedness errors)")).small().color(c().muted));
                    } else if v.schema.is_some() {
                        ui.label(RichText::new(l("· se actualiza al editar", "· updates as you edit")).small().color(c().muted));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(with_icon(icon::ERASE, l("Quitar marcas", "Clear marks"))).clicked() {
                            clear = true;
                        }
                        if ui.small_button(with_icon(icon::REFRESH, l("Volver a validar", "Validate again"))).clicked() {
                            rerun = true;
                        }
                    });
                });
                if let Some(doc) = tab.doc.as_ref() {
                    egui::ScrollArea::vertical().id_salt("validacion").auto_shrink([false, false]).show(ui, |ui| {
                        egui::Grid::new("tabla-validacion").striped(true).num_columns(3).spacing([12.0, 3.0]).show(ui, |ui| {
                            for issue in v.issues.iter().take(1000) {
                                if issue.node >= doc.nodes.len() {
                                    continue;
                                }
                                let n = doc.node(issue.node);
                                let pos = match issue.attr.and_then(|a| n.attributes.get(a)) {
                                    Some(a) => a.range.start,
                                    None => n.range.start,
                                };
                                let lc = doc.lines.line_col(&tab.source, pos.min(tab.source.len()));
                                ui.label(RichText::new("✖").color(c().error));
                                ui.label(RichText::new(format!("{}:{}", lc.line, lc.col)).monospace().color(c().muted));
                                if ui
                                    .add(egui::Label::new(&issue.message).sense(egui::Sense::click()))
                                    .on_hover_text(doc.xpath_of(issue.node))
                                    .clicked()
                                {
                                    select = Some((issue.node, issue.attr));
                                }
                                ui.end_row();
                            }
                        });
                    });
                }
            }
        }
        if rerun {
            self.validate_active();
        }
        if clear {
            self.tabs[self.active].validation = None;
        }
        if let Some((id, attr)) = select {
            let t = &mut self.tabs[self.active];
            let jump = t.view == View::Text;
            t.select(id, jump);
            t.selected_attr = attr;
            t.reveal_in_grid(id);
        }
    }

    // ------------------------------------------------------------------
    // Interfaz

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        if pressed(sc(CTRL, Key::N)) {
            self.new_document();
        }
        if pressed(sc(CTRL, Key::O)) {
            self.open_dialog();
        }
        if pressed(sc(CTRL, Key::B)) {
            self.settings.show_left = !self.settings.show_left;
        }
        if pressed(sc(ctrl_shift(), Key::S)) {
            self.save_active(true);
        }
        if pressed(sc(CTRL, Key::S)) {
            self.save_active(false);
        }
        if pressed(sc(CTRL, Key::W)) {
            self.close_tab(self.active, false);
        }
        if pressed(sc(ctrl_shift(), Key::Z)) || pressed(sc(CTRL, Key::Y)) {
            if let Some(t) = self.tabs.get_mut(self.active) {
                t.redo();
            }
        }
        if pressed(sc(CTRL, Key::Z)) {
            if let Some(t) = self.tabs.get_mut(self.active) {
                t.undo();
            }
        }
        if pressed(sc(Modifiers::NONE, Key::F8)) {
            self.validate_active();
        }
        if pressed(sc(Modifiers::NONE, Key::F7)) {
            self.check_well_formed();
        }
        if pressed(sc(ctrl_shift(), Key::F)) {
            self.pretty_print();
        }
        if pressed(sc(Modifiers::NONE, Key::F10)) {
            self.bottom = BottomTab::XPath;
            self.settings.show_bottom = true;
            self.focus_xpath = true;
        }
        for (k, v) in [(Key::Num1, View::Text), (Key::Num2, View::Grid), (Key::Num3, View::Schema)] {
            if pressed(sc(CTRL, k)) {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    if v != View::Schema || t.is_xsd() {
                        t.view = v;
                    }
                }
            }
        }
        if pressed(sc(CTRL, Key::Tab)) && !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(l("Archivo", "File"), |ui| {
                ui.set_min_width(230.0);
                if shortcut_button(ui, l("Nuevo", "New"), "Ctrl+N") {
                    self.new_document();
                    ui.close();
                }
                if shortcut_button(ui, l("Abrir…", "Open…"), "Ctrl+O") {
                    ui.close();
                    self.open_dialog();
                }
                ui.menu_button(l("Ejemplos", "Samples"), |ui| {
                    for name in [samples::CATALOGO_XML_NAME, samples::CATALOGO_XSD_NAME] {
                        if ui.button(name).clicked() {
                            self.open_sample(name);
                            ui.close();
                        }
                    }
                });
                ui.menu_button(l("Recientes", "Recent"), |ui| {
                    if self.settings.recent.is_empty() {
                        ui.label(RichText::new(l("(ninguno)", "(none)")).color(c().muted));
                    }
                    for r in self.settings.recent.clone() {
                        if ui.button(&r).clicked() {
                            self.open_path(Path::new(&r));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if shortcut_button(ui, l("Guardar", "Save"), "Ctrl+S") {
                    ui.close();
                    self.save_active(false);
                }
                if shortcut_button(ui, l("Guardar como…", "Save as…"), l("Ctrl+Mayús+S", "Ctrl+Shift+S")) {
                    ui.close();
                    self.save_active(true);
                }
                if shortcut_button(ui, l("Cerrar", "Close"), "Ctrl+W") {
                    self.close_tab(self.active, false);
                    ui.close();
                }
                ui.separator();
                if ui.button(l("Salir", "Quit")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    ui.close();
                }
            });
            ui.menu_button(l("Editar", "Edit"), |ui| {
                ui.set_min_width(230.0);
                let (can_undo, can_redo) = self.tabs.get(self.active).map(|t| (t.can_undo(), t.can_redo())).unwrap_or((false, false));
                if ui.add_enabled(can_undo, egui::Button::new(l("Deshacer", "Undo")).shortcut_text("Ctrl+Z")).clicked() {
                    self.tabs[self.active].undo();
                    ui.close();
                }
                if ui.add_enabled(can_redo, egui::Button::new(l("Rehacer", "Redo")).shortcut_text("Ctrl+Y")).clicked() {
                    self.tabs[self.active].redo();
                    ui.close();
                }
                ui.separator();
                let sel = self.tabs.get(self.active).and_then(|t| t.selected.zip(t.doc.as_ref()));
                if ui.add_enabled(sel.is_some(), egui::Button::new(l("Copiar XPath del nodo seleccionado", "Copy XPath of the selected node"))).clicked() {
                    if let Some((id, doc)) = sel {
                        ui.ctx().copy_text(doc.xpath_of(id));
                    }
                    ui.close();
                }
            });
            ui.menu_button(l("Vista", "View"), |ui| {
                ui.set_min_width(230.0);
                let is_xsd = self.tabs.get(self.active).is_some_and(|t| t.is_xsd());
                for (label, v, key, enabled) in [
                    (l("Texto", "Text"), View::Text, "Ctrl+1", true),
                    (l("Cuadrícula", "Grid"), View::Grid, "Ctrl+2", true),
                    (l("Esquema", "Schema"), View::Schema, "Ctrl+3", is_xsd),
                ] {
                    if ui.add_enabled(enabled, egui::Button::new(label).shortcut_text(key)).clicked() {
                        if let Some(t) = self.tabs.get_mut(self.active) {
                            t.view = v;
                        }
                        ui.close();
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.settings.show_left, l("Panel de estructura e información (Ctrl+B)", "Outline and info panel (Ctrl+B)"));
                ui.checkbox(&mut self.settings.show_components, l("Lista de componentes del esquema", "Schema component list"));
                ui.checkbox(&mut self.settings.show_bottom, l("Panel de mensajes y XPath", "Messages and XPath panel"));
                ui.checkbox(&mut self.settings.show_helpers, l("Ayudantes de entrada", "Entry helpers"));
                ui.separator();
                if ui.checkbox(&mut self.settings.dark, l("Tema oscuro", "Dark theme")).changed() {
                    theme::set_dark(ui.ctx(), self.settings.dark);
                }
                ui.menu_button(l("Idioma (Language)", "Language (Idioma)"), |ui| {
                    for lang in [Lang::Es, Lang::En] {
                        if ui.radio(xmlhawk_core::i18n::lang() == lang, lang.native_name()).clicked() {
                            self.set_language(lang);
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button("XML", |ui| {
                ui.set_min_width(260.0);
                if shortcut_button(ui, l("Comprobar buen formato", "Check well-formedness"), "F7") {
                    self.check_well_formed();
                    ui.close();
                }
                if shortcut_button(ui, l("Validar con el esquema", "Validate against schema"), "F8") {
                    ui.close();
                    self.validate_active();
                }
                if ui.button(l("Asignar esquema…", "Assign schema…")).clicked() {
                    ui.close();
                    self.assign_schema();
                }
                ui.separator();
                if shortcut_button(ui, l("Formatear con sangría", "Pretty-print"), l("Ctrl+Mayús+F", "Ctrl+Shift+F")) {
                    self.pretty_print();
                    ui.close();
                }
                let can_generate = self.tabs.get(self.active).is_some_and(|t| t.is_xsd() || t.assist_schema.is_some());
                if ui
                    .add_enabled(can_generate, egui::Button::new(l("Generar XML de ejemplo…", "Generate sample XML…")))
                    .on_disabled_hover_text(l(
                        "Abre un XSD o un XML con esquema asignado.",
                        "Open an XSD or an XML document with an assigned schema.",
                    ))
                    .clicked()
                {
                    ui.close();
                    self.open_generate_dialog();
                }
                let can_infer = self.tabs.get(self.active).is_some_and(|t| !t.is_xsd() && t.current_doc().is_some());
                if ui
                    .add_enabled(can_infer, egui::Button::new(l("Generar esquema XSD…", "Generate XSD schema…")))
                    .on_disabled_hover_text(l("Abre un XML bien formado.", "Open a well-formed XML document."))
                    .clicked()
                {
                    ui.close();
                    self.open_infer_dialog();
                }
                if ui.button(l("Abrir el esquema asignado", "Open assigned schema")).clicked() {
                    self.open_assigned_schema();
                    ui.close();
                }
                ui.separator();
                if ui
                    .checkbox(&mut self.settings.remote_schemas, l("Descargar esquemas de Internet", "Download schemas from the Internet"))
                    .on_hover_text(l(
                        "Descarga los esquemas http:// y https:// que indican los documentos y los guarda en una caché.",
                        "Downloads the http:// and https:// schemas that documents point to, and keeps them in a cache.",
                    ))
                    .changed()
                {
                    crate::remote::set_enabled(self.settings.remote_schemas);
                }
                if ui.button(l("Esquemas descargados…", "Downloaded schemas…")).clicked() {
                    ui.close();
                    self.remote_dialog = true;
                }
                ui.separator();
                if shortcut_button(ui, l("Evaluar XPath…", "Evaluate XPath…"), "F10") {
                    self.bottom = BottomTab::XPath;
                    self.settings.show_bottom = true;
                    self.focus_xpath = true;
                    ui.close();
                }
            });
            ui.menu_button(l("Ayuda", "Help"), |ui| {
                if ui.button(l("Atajos de teclado", "Keyboard shortcuts")).clicked() {
                    self.shortcuts_help = true;
                    ui.close();
                }
                if ui.button(l("Acerca de XMLHawk", "About XMLHawk")).clicked() {
                    self.about = true;
                    ui.close();
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            wordmark(ui, 17.0);
            ui.add_space(10.0);
            if ui.button(with_icon(icon::NEW, l("Nuevo", "New"))).on_hover_text(l("Nuevo documento (Ctrl+N)", "New document (Ctrl+N)")).clicked() {
                self.new_document();
            }
            if ui.button(with_icon(icon::OPEN, l("Abrir", "Open"))).on_hover_text(l("Abrir (Ctrl+O)", "Open (Ctrl+O)")).clicked() {
                self.open_dialog();
            }
            if ui.button(with_icon(icon::SAVE, l("Guardar", "Save"))).on_hover_text(l("Guardar (Ctrl+S)", "Save (Ctrl+S)")).clicked() {
                self.save_active(false);
            }
            ui.separator();
            let (can_undo, can_redo) = self.tabs.get(self.active).map(|t| (t.can_undo(), t.can_redo())).unwrap_or((false, false));
            if ui.add_enabled(can_undo, egui::Button::new(icon::UNDO)).on_hover_text(l("Deshacer (Ctrl+Z)", "Undo (Ctrl+Z)")).clicked() {
                self.tabs[self.active].undo();
            }
            if ui.add_enabled(can_redo, egui::Button::new(icon::REDO)).on_hover_text(l("Rehacer (Ctrl+Y)", "Redo (Ctrl+Y)")).clicked() {
                self.tabs[self.active].redo();
            }
            ui.separator();
            if ui.button(with_icon(icon::CHECK, l("Buen formato", "Well-formed"))).on_hover_text(l("Comprobar que el XML está bien formado (F7)", "Check that the XML is well-formed (F7)")).clicked() {
                self.check_well_formed();
            }
            if ui.add(theme::primary_button(with_icon(icon::VALIDATE, l("Validar", "Validate")))).on_hover_text(l("Validar contra el esquema XSD (F8)", "Validate against the XSD schema (F8)")).clicked() {
                self.validate_active();
            }
            if ui.button(with_icon(icon::FORMAT, l("Formatear", "Format"))).on_hover_text(l("Formatear con sangría (Ctrl+Mayús+F)", "Pretty-print (Ctrl+Shift+F)")).clicked() {
                self.pretty_print();
            }
            if ui.button(with_icon(icon::SEARCH, "XPath")).on_hover_text(l("Evaluar una expresión XPath 3.1 (F10)", "Evaluate an XPath 3.1 expression (F10)")).clicked() {
                self.bottom = BottomTab::XPath;
                self.settings.show_bottom = true;
                self.focus_xpath = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (glyph, tip) = if self.settings.dark { (icon::SUN, l("Tema claro", "Light theme")) } else { (icon::MOON, l("Tema oscuro", "Dark theme")) };
                if ui.button(glyph).on_hover_text(tip).clicked() {
                    self.settings.dark = !self.settings.dark;
                    theme::set_dark(ui.ctx(), self.settings.dark);
                }
                let tip = l("Mostrar u ocultar el panel de estructura e información (Ctrl+B)", "Show or hide the outline and info panel (Ctrl+B)");
                if theme::panel_toggle(ui, self.settings.show_left, tip).clicked() {
                    self.settings.show_left = !self.settings.show_left;
                }
            });
        });
    }

    fn doc_tabs(&mut self, ui: &mut egui::Ui) {
        let mut close = None;
        egui::ScrollArea::horizontal().id_salt("pestañas").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, t) in self.tabs.iter().enumerate() {
                    let active = i == self.active;
                    let fill = if active { c().tab_active_bg } else { c().tab_bg };
                    let frame = egui::Frame::new()
                        .fill(fill)
                        .corner_radius(egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 })
                        .inner_margin(egui::Margin { left: 10, right: 6, top: 5, bottom: 5 })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (glyph, color) = if t.is_xsd() { (icon::SCHEMA, c().warn) } else { (icon::FILE_CODE, c().info) };
                                ui.label(RichText::new(glyph).color(color));
                                let mut text = RichText::new(t.display_title());
                                text = if active { text.color(c().text) } else { text.color(c().muted) };
                                let r = ui.add(egui::Label::new(text).sense(egui::Sense::click()).selectable(false));
                                let r = match &t.path {
                                    Some(p) => r.on_hover_text(p.display().to_string()),
                                    None => r.on_hover_text(l("Documento sin guardar", "Unsaved document")),
                                };
                                if r.clicked() {
                                    self.active = i;
                                }
                                if r.middle_clicked() {
                                    close = Some(i);
                                }
                                if ui
                                    .add(egui::Button::new(RichText::new(icon::CLOSE).size(12.0).color(c().muted)).frame(false))
                                    .on_hover_text(l("Cerrar", "Close"))
                                    .clicked()
                                {
                                    close = Some(i);
                                }
                            });
                        });
                    if active {
                        // Pestaña activa: línea menta inferior.
                        let r = frame.response.rect;
                        ui.painter().line_segment(
                            [egui::pos2(r.left(), r.bottom() - 1.0), egui::pos2(r.right(), r.bottom() - 1.0)],
                            egui::Stroke::new(2.0, MINT),
                        );
                    }
                }
            });
        });
        if let Some(i) = close {
            self.close_tab(i, false);
        }
    }

    fn view_switch(&mut self, ui: &mut egui::Ui) {
        let Some(t) = self.tabs.get_mut(self.active) else { return };
        ui.horizontal(|ui| {
            for (glyph, label, v) in [
                (icon::CODE, l("Texto", "Text"), View::Text),
                (icon::TABLE, l("Cuadrícula", "Grid"), View::Grid),
                (icon::SCHEMA, l("Esquema", "Schema"), View::Schema),
            ] {
                let enabled = v != View::Schema || t.is_xsd();
                let r = ui.add_enabled(enabled, egui::Button::selectable(t.view == v, with_icon(glyph, label)));
                if t.view == v {
                    let rr = r.rect;
                    ui.painter().line_segment(
                        [egui::pos2(rr.left() + 4.0, rr.top()), egui::pos2(rr.right() - 4.0, rr.top())],
                        egui::Stroke::new(2.0, MINT),
                    );
                }
                let r = if v == View::Schema { r.on_disabled_hover_text(l("Disponible para documentos XSD", "Available for XSD documents")) } else { r };
                if r.clicked() {
                    t.view = v;
                }
            }
        });
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        if self.tabs.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() / 3.0);
                ui.scope(|ui| {
                    ui.set_max_width(260.0);
                    wordmark(ui, 34.0);
                });
                ui.label(RichText::new("Structure without limits.").font(theme::semibold(16.0)));
                ui.label(RichText::new("The open-source XML workbench.").color(c().muted));
                ui.add_space(10.0);
                if ui.button(l("Abrir un documento…", "Open a document…")).clicked() {
                    self.open_dialog();
                }
                if ui.button(l("Nuevo documento", "New document")).clicked() {
                    self.new_document();
                }
                if ui.button(l("Ver los ejemplos", "Open the samples")).clicked() {
                    self.open_sample(samples::CATALOGO_XSD_NAME);
                    self.open_sample(samples::CATALOGO_XML_NAME);
                }
            });
            return;
        }
        egui::Panel::top("pestañas-doc").show(ui, |ui| self.doc_tabs(ui));
        egui::Panel::bottom("selector-vista").show(ui, |ui| self.view_switch(ui));
        let active = self.active;
        let tab_id = self.tabs[active].id;
        let view = self.tabs[active].view;
        egui::CentralPanel::default().show(ui, |ui| match view {
            View::Text => {
                let cache = self.caches.entry(tab_id).or_default();
                let schema = self.tabs[active].assist_schema.clone();
                let assist = schema.as_deref().map(Assist::new);
                text_view::show(ui, &mut self.tabs[active], cache, assist.as_ref());
            }
            View::Grid => {
                let actions = grid_view::show(ui, &mut self.tabs[active]);
                self.apply_grid_actions(ui.ctx(), actions);
            }
            View::Schema => {
                let jump = schema_view::show(ui, &mut self.tabs[active], &mut self.settings.show_components);
                let wants_generate =
                    self.tabs[active].schema.as_mut().map(|s| std::mem::take(&mut s.generate_requested)).unwrap_or(false);
                if wants_generate {
                    self.open_generate_dialog();
                }
                if let Some(def) = jump {
                    self.jump_to_definition(active, def);
                }
            }
        });
    }

    fn apply_grid_actions(&mut self, ctx: &egui::Context, actions: Vec<GridAction>) {
        let active = self.active;
        let mut errors = Vec::new();
        {
            let t = &mut self.tabs[active];
            let mut new_edit = None;
            let mut cancel = false;
            for a in actions {
                match a {
                    GridAction::Patch(p) => {
                        if t.doc_current {
                            t.apply_patches(p);
                        }
                        cancel = true;
                    }
                    GridAction::Select(id, attr) => {
                        t.selected = Some(id);
                        t.selected_attr = attr;
                    }
                    GridAction::Toggle(k, d) => t.grid.toggle(&k, d),
                    GridAction::ToggleList(k) => {
                        if !t.grid.as_list.remove(&k) {
                            t.grid.as_list.insert(k);
                        }
                    }
                    GridAction::StartEdit(mut e) => {
                        // Al empezar a editar, buscar los valores que permite el esquema.
                        if !e.focus_requested && e.options.is_empty() {
                            e.options = value_options(t, &e.target);
                        }
                        new_edit = Some(e);
                    }
                    GridAction::CancelEdit => cancel = true,
                    GridAction::CopyText(s) => ctx.copy_text(s),
                    GridAction::ShowInText(id) => {
                        t.select(id, true);
                        t.view = View::Text;
                    }
                    GridAction::Error(e) => errors.push(e),
                }
            }
            if cancel {
                t.grid.editing = None;
            }
            if let Some(e) = new_edit {
                let same = t.grid.editing.as_ref().is_some_and(|x| x.key == e.key);
                if !cancel || !same {
                    t.grid.editing = Some(e);
                }
            }
            if cancel && t.grid.editing.as_ref().is_some_and(|e| e.focus_requested) {
                t.grid.editing = None;
            }
        }
        let id = self.tabs[active].id;
        for e in errors {
            self.msg(Level::Warn, e, Some(id), None);
        }
    }

    /// Carga el esquema del documento activo para los ayudantes (si cambió su ubicación).
    fn ensure_assist_schema(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        if tab.is_xsd() {
            return;
        }
        let Some(doc) = tab.current_doc() else { return };
        let locs = schemas::schema_locations(doc);
        let base = match &tab.path {
            Some(p) => Some(Source::File(p.clone())),
            None => samples::get(&tab.title).map(|_| Source::Sample(tab.title.clone())),
        };
        let key = format!("{:?}|{}|{}", base.as_ref().map(|b| b.label()), locs.join(" "), crate::remote::generation());
        if key == tab.assist_key {
            return;
        }
        let result = if locs.is_empty() {
            Err(None)
        } else {
            let mut roots = Vec::new();
            let mut err = None;
            for loc in &locs {
                match schemas::resolve_location(base.as_ref(), loc) {
                    Ok(s) => roots.push((s, None)),
                    Err(e) => err = Some(e),
                }
            }
            match err {
                Some(e) => Err(Some(e)),
                None => {
                    let tabs = &self.tabs;
                    let opener = |p: &Path| tabs.iter().find(|t| t.path.as_deref() == Some(p)).map(|t| t.source.clone());
                    schemas::load(roots, &opener).map(|l| l.schema).map_err(Some)
                }
            }
        };
        let t = &mut self.tabs[self.active];
        t.assist_key = key;
        match result {
            Ok(schema) => {
                t.assist_schema = Some(Arc::new(schema));
                t.assist_error = None;
            }
            Err(e) => {
                t.assist_schema = None;
                t.assist_error = e;
            }
        }
    }

    /// Diálogo con los esquemas descargados de Internet: cuándo se actualizó y
    /// cuándo se comprobó cada uno, buscar versiones nuevas y vaciar la caché.
    fn remote_dialog_ui(&mut self, ctx: &egui::Context) {
        if !self.remote_dialog {
            return;
        }
        let entries = crate::remote::entries();
        let mut close = false;
        let mut check = false;
        let mut clear = false;
        let modal = egui::Modal::new(egui::Id::unique("esquemas-descargados")).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.heading(l("Esquemas descargados", "Downloaded schemas"));
            ui.label(
                RichText::new(l(
                    "Los esquemas http:// y https:// se guardan en una caché. Una vez al día se pregunta al servidor si hay una versión nueva.",
                    "http:// and https:// schemas are kept in a cache. Once a day the server is asked whether there is a newer version.",
                ))
                .color(c().muted),
            );
            ui.add_space(6.0);
            if ui
                .checkbox(&mut self.settings.remote_schemas, l("Descargar esquemas de Internet", "Download schemas from the Internet"))
                .changed()
            {
                crate::remote::set_enabled(self.settings.remote_schemas);
            }
            ui.add_space(6.0);
            if entries.is_empty() {
                ui.label(RichText::new(l("Todavía no se ha descargado ningún esquema.", "No schemas have been downloaded yet.")).italics().color(c().muted));
            } else {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    egui::Grid::new("tabla-esquemas-descargados").striped(true).num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                        ui.label(RichText::new(l("Esquema", "Schema")).strong());
                        ui.label(RichText::new(l("Última actualización", "Last updated")).strong());
                        ui.label(RichText::new(l("Última comprobación", "Last checked")).strong());
                        ui.end_row();
                        for e in &entries {
                            let name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            ui.label(&name).on_hover_text(format!("{}\n{} KB", e.meta.url, e.size.div_ceil(1024)));
                            ui.label(crate::remote::format_time(e.meta.updated));
                            if e.checking {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(l("comprobando…", "checking…"));
                                });
                            } else if let Some(err) = &e.error {
                                ui.label(RichText::new(format!("⚠ {}", crate::remote::format_time(e.meta.checked))).color(c().warn))
                                    .on_hover_text(tr!("No se pudo comprobar: {err}", "Could not check: {err}"));
                            } else {
                                ui.label(crate::remote::format_time(e.meta.checked));
                            }
                            ui.end_row();
                        }
                    });
                });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let can_check = !entries.is_empty() && self.settings.remote_schemas && !crate::remote::checking();
                if ui.add_enabled(can_check, theme::primary_button(l("Buscar actualizaciones ahora", "Check for updates now"))).clicked() {
                    check = true;
                }
                if ui.add_enabled(!entries.is_empty(), egui::Button::new(l("Vaciar la caché", "Clear the cache"))).clicked() {
                    clear = true;
                }
                if ui.button(l("Cerrar", "Close")).clicked() {
                    close = true;
                }
            });
        });
        if check {
            crate::remote::check_all();
        }
        if clear {
            match crate::remote::clear_cache() {
                Ok(()) => self.msg(Level::Info, l("Caché de esquemas vaciada.", "Schema cache cleared."), None, None),
                Err(e) => self.msg(Level::Error, tr!("No se pudo vaciar la caché: {e}", "Could not clear the cache: {e}"), None, None),
            }
        }
        if close || modal.should_close() {
            self.remote_dialog = false;
        }
    }

    /// En documentos grandes el análisis tras escribir se aplaza (ver
    /// `DocTab::text_changed`). Se hace ya si ha pasado el plazo, si la vista no
    /// es la de texto o si este fotograma trae algo más que escribir (un clic, un
    /// atajo…): así las acciones siempre ven el documento al día.
    /// Como mucho 60 fotogramas por segundo. Sin sincronía vertical (algunas
    /// máquinas virtuales, el escritorio remoto) egui pinta tan rápido como
    /// puede mientras dura una animación o se arrastra algo, y sin GPU cada
    /// fotograma de más es CPU gastada en rasterizar. Con sincronía vertical
    /// los fotogramas ya llegan a ese ritmo y no se espera nada.
    /// Devuelve lo que se ha esperado, o nada si es otra pasada del mismo fotograma.
    fn frame_limit(&mut self, ctx: &egui::Context) -> Option<std::time::Duration> {
        const MIN_FRAME: std::time::Duration = std::time::Duration::from_micros(16_000);
        let nr = ctx.cumulative_frame_nr();
        let mut waited = std::time::Duration::ZERO;
        if let Some((last_nr, start)) = self.last_frame {
            if nr == last_nr {
                return None;
            }
            if let Some(rest) = MIN_FRAME.checked_sub(start.elapsed()) {
                std::thread::sleep(rest);
                waited = rest;
            }
        }
        self.last_frame = Some((nr, std::time::Instant::now()));
        Some(waited)
    }

    fn flush_deferred_reparse(&mut self, ctx: &egui::Context) {
        let Some(t) = self.tabs.get_mut(self.active) else { return };
        let Some(due) = t.reparse_due else { return };
        let now = std::time::Instant::now();
        let only_typing = ctx.input(|i| {
            i.events.iter().all(|e| match e {
                egui::Event::Text(_) | egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_) | egui::Event::Ime(_) => true,
                // Teclas de escritura (letras, borrar, flechas…): no las de
                // órdenes (con Ctrl/Alt, F1…F35, Escape), que pueden necesitar
                // el documento al día.
                egui::Event::Key { pressed: false, .. } => true,
                egui::Event::Key { key, modifiers, .. } => {
                    let name = key.name();
                    let function_key = name.len() > 1 && name.starts_with('F') && name[1..].bytes().all(|b| b.is_ascii_digit());
                    !modifiers.command && !modifiers.ctrl && !modifiers.alt && !function_key && *key != Key::Escape
                }
                _ => false,
            })
        });
        if t.view != View::Text || now >= due || !only_typing {
            t.flush_reparse();
        } else {
            ctx.request_repaint_after(due - now);
        }
    }

    /// Avisa de las descargas de esquemas terminadas y repite la validación
    /// que las estaba esperando.
    fn remote_downloads(&mut self) {
        for event in crate::remote::take_events() {
            match event {
                crate::remote::Event::Downloaded(url) => self.msg(Level::Info, tr!("Esquema descargado: {url}", "Schema downloaded: {url}"), None, None),
                crate::remote::Event::Updated(url) => self.msg(
                    Level::Info,
                    tr!("Esquema actualizado (había una versión nueva en el servidor): {url}", "Schema updated (there was a newer version on the server): {url}"),
                    None,
                    None,
                ),
                crate::remote::Event::Failed(url, e) => self.msg(Level::Error, crate::remote::failure_message(&url, &e), None, None),
            }
        }
        if let Some((tab_id, generation)) = self.revalidate_after_download {
            if crate::remote::generation() != generation {
                self.revalidate_after_download = None;
                if self.tabs.get(self.active).is_some_and(|t| t.id == tab_id) {
                    self.validate_active();
                }
            }
        }
    }

    /// Carga los esquemas que incluye o importa el XSD activo, para el diagrama.
    /// Se recargan cuando cambian sus `xs:include` / `xs:import` o al pedirlo.
    fn ensure_schema_includes(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let Some(st) = tab.schema.as_ref() else { return };
        let base = match &tab.path {
            Some(p) => Some(Source::File(p.clone())),
            None => samples::get(&tab.title).map(|_| Source::Sample(tab.title.clone())),
        };
        let mut key = format!("{:?}|{:?}|{}", base.as_ref().map(|b| b.label()), st.schema.target_ns, crate::remote::generation());
        for inc in &st.schema.includes {
            key.push_str(&format!("|{:?} {:?} {:?}", inc.kind, inc.location, inc.namespace));
        }
        let reload = st.reload_requested;
        if reload {
            // Preguntar también al servidor por los esquemas descargados de Internet.
            let urls: Vec<String> = st
                .parts
                .iter()
                .filter_map(|p| match &p.source {
                    Some(Source::Remote(u)) => Some(u.clone()),
                    _ => None,
                })
                .collect();
            crate::remote::check_now(urls);
        }
        let current = tab.included.as_ref().map(|i| i.key.as_str()).unwrap_or("");
        if key == current && !reload {
            return;
        }
        if st.schema.includes.is_empty() && tab.included.is_none() {
            return;
        }
        let mut roots = Vec::new();
        let mut warnings = Vec::new();
        for inc in &st.schema.includes {
            let Some(loc) = &inc.location else { continue };
            match schemas::resolve_location(base.as_ref(), loc) {
                Ok(s) => {
                    let cham = if inc.kind == xmlhawk_core::xsd::IncludeKind::Import { None } else { st.schema.target_ns.clone() };
                    roots.push((s, cham, inc.kind));
                }
                Err(w) => {
                    if inc.namespace.as_deref() != Some("http://www.w3.org/XML/1998/namespace") {
                        warnings.push(w);
                    }
                }
            }
        }
        let tabs = &self.tabs;
        let opener = |p: &Path| tabs.iter().find(|t| t.path.as_deref() == Some(p)).map(|t| t.source.clone());
        let loaded = schemas::load_parts(roots.into_iter().map(|(s, c, k)| (s, c, Some(k))).collect(), &opener, true);
        let included = match loaded {
            Ok(l) => {
                warnings.extend(l.warnings);
                crate::tab::IncludedSchemas { key, parts: l.parts, warnings }
            }
            Err(e) => {
                warnings.push(e);
                crate::tab::IncludedSchemas { key, parts: Vec::new(), warnings }
            }
        };
        let t = &mut self.tabs[self.active];
        t.included = Some(included);
        if let Some(st) = t.schema.as_mut() {
            st.reload_requested = false;
        }
        t.refresh_schema_view();
    }

    /// Salta a la definición de un componente del esquema: en el propio
    /// documento (`src` 0) o en el archivo incluido del que viene, que se abre.
    fn jump_to_definition(&mut self, tab_index: usize, (src, node): (u16, NodeId)) {
        if src == 0 {
            let t = &mut self.tabs[tab_index];
            t.select(node, true);
            t.view = View::Text;
            return;
        }
        let source = self.tabs[tab_index]
            .schema
            .as_ref()
            .and_then(|st| st.parts.get(src as usize))
            .and_then(|p| p.source.clone());
        match source {
            Some(Source::File(path)) => {
                let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                let target = canon(&path);
                match self.tabs.iter().position(|t| t.path.as_deref().map(canon).as_ref() == Some(&target)) {
                    Some(i) => self.active = i,
                    None => self.open_path(&path),
                }
            }
            Some(Source::Sample(name)) => self.open_sample(&name),
            // Un esquema de Internet: se abre la copia de la caché.
            Some(Source::Remote(url)) => match crate::remote::cache_path(&url).filter(|p| p.exists()) {
                Some(p) => self.open_path(&p),
                None => return,
            },
            None => return,
        }
        let t = &mut self.tabs[self.active];
        t.select(node, true);
        t.view = View::Text;
    }

    fn helpers_panel(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let schema = tab.assist_schema.clone();
        let action = helpers::show(ui, tab, schema.as_ref(), &mut self.helper_cache);
        let Some(action) = action else { return };
        let t = &mut self.tabs[self.active];
        if !t.doc_current {
            return;
        }
        match action {
            helpers::HelperAction::Insert(patches, at) => {
                t.apply_patches(patches);
                // Seleccionar el elemento recién insertado.
                if let Some(id) = t.doc.as_ref().and_then(|d| d.node_at_offset(at)) {
                    let jump = t.view == View::Text;
                    t.select(id, jump);
                    t.reveal_in_grid(id);
                }
            }
            helpers::HelperAction::Patch(patches) => t.apply_patches(patches),
        }
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let reveal = self.last_selection != (tab.id, tab.selected);
        let height = ui.available_height();
        let mut clicked = None;
        let mut jump = None;
        ui.label(RichText::new(with_icon(icon::TREE, l("Estructura", "Outline"))).font(theme::semibold(13.5)));
        ui.allocate_ui(egui::vec2(ui.available_width(), height * 0.55), |ui| {
            clicked = outline::show(ui, tab, reveal);
        });
        let tab = &self.tabs[self.active];
        ui.separator();
        ui.label(RichText::new(with_icon(icon::INFO, l("Información", "Info"))).font(theme::semibold(13.5)));
        egui::ScrollArea::vertical().id_salt("info").auto_shrink([false, false]).show(ui, |ui| {
            if tab.view == View::Schema {
                if let Some(st) = &tab.schema {
                    jump = schema_view::selected_info(ui, st);
                }
            } else {
                node_info(ui, tab);
            }
        });
        let tab_id = tab.id;
        let sel = tab.selected;
        self.last_selection = (tab_id, sel);
        let t = &mut self.tabs[self.active];
        if let Some(id) = clicked {
            let jump_text = t.view == View::Text;
            t.select(id, jump_text);
            self.last_selection = (tab_id, Some(id));
        }
        if let Some(def) = jump {
            self.jump_to_definition(self.active, def);
        }
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let n = self.messages.len();
            ui.selectable_value(&mut self.bottom, BottomTab::Messages, with_icon(icon::MESSAGES, &tr!("Mensajes ({n})", "Messages ({n})")));
            let vlabel = match self.tabs.get(self.active).and_then(|t| t.validation.as_ref()) {
                Some(v) if !v.issues.is_empty() => tr!("Validación ({})", "Validation ({})", v.issues.len()),
                _ => l("Validación", "Validation").to_string(),
            };
            ui.selectable_value(&mut self.bottom, BottomTab::Validation, with_icon(icon::VALIDATE, &vlabel));
            ui.selectable_value(&mut self.bottom, BottomTab::XPath, with_icon(icon::SEARCH, l("XPath / consulta", "XPath / query")));
            if self.bottom == BottomTab::Messages {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(l("Limpiar", "Clear")).clicked() {
                        self.messages.clear();
                    }
                });
            }
        });
        ui.separator();
        match self.bottom {
            BottomTab::Messages => self.messages_ui(ui),
            BottomTab::Validation => self.validation_ui(ui),
            BottomTab::XPath => self.xpath_ui(ui),
        }
    }

    fn messages_ui(&mut self, ui: &mut egui::Ui) {
        let mut jump = None;
        egui::ScrollArea::vertical()
            .id_salt("mensajes")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.messages.is_empty() {
                    ui.label(RichText::new(l("No hay mensajes.", "No messages.")).color(c().muted));
                }
                for m in &self.messages {
                    ui.horizontal(|ui| {
                        let (icon, color) = match m.level {
                            Level::Info => (icon::INFO, c().info),
                            Level::Ok => (icon::CHECK, c().ok),
                            Level::Warn => (icon::WARN, c().warn),
                            Level::Error => (icon::ERROR, c().error),
                        };
                        ui.label(RichText::new(icon).color(color));
                        ui.label(RichText::new(&m.time).small().monospace().color(c().muted));
                        ui.label(&m.text);
                        if let (Some(t), Some(off)) = (m.tab, m.offset) {
                            if ui.link(l("ir al error", "go to error")).clicked() {
                                jump = Some((t, off));
                            }
                        }
                    });
                }
            });
        if let Some((t, off)) = jump {
            self.jump_to_offset(t, off);
        }
    }

    fn xpath_ui(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let mut run = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("XPath 3.1").strong());
            let w = (ui.available_width() - 90.0).max(200.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut tab.xpath.expr)
                    .id(egui::Id::unique("xpath-expr"))
                    .font(egui::TextStyle::Monospace)
                    .hint_text(l("p. ej.  //libro[precio > 20]/titulo", "e.g.  //book[price > 20]/title"))
                    .desired_width(w),
            );
            if self.focus_xpath {
                r.request_focus();
                self.focus_xpath = false;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                run = true;
            }
            if ui.add(theme::primary_button(with_icon(icon::PLAY, l("Evaluar", "Evaluate")))).clicked() {
                run = true;
            }
        });
        if run {
            self.evaluate_xpath();
        }
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Some(result) = &tab.xpath.result else {
            ui.label(
                RichText::new(l("Escribe una expresión y pulsa Intro. Los nodos encontrados se resaltan en la cuadrícula y en el texto.", "Type an expression and press Enter. Matching nodes are highlighted in the grid and in the text."))
                    .color(c().muted),
            );
            return;
        };
        let mut select = None;
        match result {
            Err(e) => {
                ui.colored_label(c().error, format!("✖ {e}"));
            }
            Ok(items) => {
                ui.horizontal(|ui| {
                    let n = items.len();
                    let label = if n == 1 { l("1 resultado", "1 result").to_string() } else { tr!("{n} resultados", "{n} results") };
                    ui.label(RichText::new(label).strong());
                    ui.label(RichText::new(tr!("en {:.1} ms", "in {:.1} ms", tab.xpath.elapsed_ms)).color(c().muted));
                    if let Some(ns) = &tab.xpath.default_ns {
                        ui.label(
                            RichText::new(tr!("· espacio de nombres por defecto aplicado: {ns}", "· default namespace applied: {ns}"))
                                .small()
                                .color(c().muted),
                        );
                    }
                });
                let doc = tab.doc.as_ref();
                egui::ScrollArea::vertical().id_salt("xpath-res").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("xpath-tabla").striped(true).num_columns(4).spacing([12.0, 3.0]).show(ui, |ui| {
                        ui.label(RichText::new("#").strong());
                        ui.label(RichText::new(l("Tipo", "Type")).strong());
                        ui.label(RichText::new(l("Valor", "Value")).strong());
                        ui.label(RichText::new(l("Ubicación", "Location")).strong());
                        ui.end_row();
                        for (i, it) in items.iter().enumerate().take(2000) {
                            ui.label(RichText::new((i + 1).to_string()).color(c().muted).monospace());
                            match (it, doc) {
                                (XPathItem::Node(id), Some(doc)) => {
                                    let n = doc.node(*id);
                                    let kind = match n.kind {
                                        NodeKind::Element => l("elemento", "element"),
                                        NodeKind::Text => l("texto", "text"),
                                        NodeKind::Comment => l("comentario", "comment"),
                                        NodeKind::Pi => l("instrucción", "instruction"),
                                        NodeKind::Root => l("documento", "document"),
                                    };
                                    ui.label(RichText::new(kind).color(c().syn_element));
                                    ui.label(short_value(&node_string(doc, *id)));
                                    if ui.link(doc.xpath_of(*id)).clicked() {
                                        select = Some(*id);
                                    }
                                }
                                (XPathItem::Attribute(el, ai), Some(doc)) => {
                                    let a = &doc.node(*el).attributes[*ai];
                                    ui.label(RichText::new(l("atributo", "attribute")).color(c().syn_attr));
                                    ui.label(short_value(&a.value));
                                    if ui.link(format!("{}/@{}", doc.xpath_of(*el), a.name.display())).clicked() {
                                        select = Some(*el);
                                    }
                                }
                                (XPathItem::Value { text, type_name }, _) => {
                                    ui.label(RichText::new(type_name).color(c().syn_value));
                                    ui.label(RichText::new(short_value(text)).monospace());
                                    ui.label("");
                                }
                                _ => {
                                    ui.label("");
                                    ui.label("");
                                    ui.label("");
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            }
        }
        if let Some(id) = select {
            let jump = tab.view == View::Text;
            tab.select(id, jump);
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let Some(t) = self.tabs.get(self.active) else { return };
        let mut jump = None;
        let mut open_validation = false;
        ui.horizontal(|ui| {
            match &t.error {
                None => {
                    ui.label(RichText::new(l("✔ Bien formado", "✔ Well-formed")).color(c().ok));
                }
                Some(e) => {
                    if ui
                        .link(RichText::new(tr!("✖ Error en la línea {}, columna {}", "✖ Error at line {}, column {}", e.pos.line, e.pos.col)).color(c().error))
                        .on_hover_text(&e.message)
                        .clicked()
                    {
                        jump = Some((t.id, e.offset));
                    }
                }
            }
            if let Some(v) = &t.validation {
                ui.separator();
                if let Some(e) = &v.load_error {
                    if ui.link(RichText::new(l("⚠ Esquema no cargado", "⚠ Schema not loaded")).color(c().warn)).on_hover_text(e).clicked() {
                        open_validation = true;
                    }
                } else if v.issues.is_empty() {
                    let label = if v.kind == ValidationKind::SchemaCheck { l("✔ Esquema correcto", "✔ Schema correct") } else { l("✔ Válido", "✔ Valid") };
                    let mut text = RichText::new(label).color(c().ok);
                    if v.stale {
                        text = text.color(c().muted);
                    }
                    ui.label(text).on_hover_text(tr!("Según {}", "According to {}", v.label));
                } else {
                    let n = v.issues.len();
                    let label = if n == 1 { l("✖ 1 error de validación", "✖ 1 validation error").to_string() } else { tr!("✖ {n} errores de validación", "✖ {n} validation errors") };
                    if ui.link(RichText::new(label).color(c().error)).clicked() {
                        open_validation = true;
                    }
                }
            }
            ui.separator();
            if let Some(d) = &t.doc {
                let lc = d.lines.line_col(&t.source, t.cursor.min(t.source.len()));
                ui.label(tr!("Línea {}, columna {}", "Line {}, column {}", lc.line, lc.col));
                ui.separator();
                if let Some(sel) = t.selected {
                    // La ruta cuenta los hermanos anteriores: se calcula una vez por selección.
                    let key = (t.id, t.version, sel);
                    let path = match &self.status_path {
                        Some((k, p)) if *k == key => p.clone(),
                        _ => {
                            let p = d.xpath_of(sel);
                            self.status_path = Some((key, p.clone()));
                            p
                        }
                    };
                    ui.label(RichText::new(path).monospace().color(c().muted));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(t.encoding.label());
                ui.separator();
                ui.label(human_size(t.source.len()));
                if let Some(d) = &t.doc {
                    ui.separator();
                    ui.label(tr!("{} elementos", "{} elements", d.element_count()));
                }
            });
        });
        if let Some((tab, off)) = jump {
            self.jump_to_offset(tab, off);
        }
        if open_validation {
            self.bottom = BottomTab::Validation;
            self.settings.show_bottom = true;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.about {
            let r = egui::Modal::new(egui::Id::unique("acerca")).show(ctx, |ui| {
                ui.set_width(380.0);
                wordmark(ui, 26.0);
                ui.label(RichText::new("Structure without limits.").font(theme::semibold(15.0)));
                ui.label(RichText::new("The open-source XML workbench.").color(c().muted));
                ui.add_space(6.0);
                ui.label(tr!("Versión {}", "Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label(l("Vistas de texto, cuadrícula y diagrama de esquemas XSD, con XPath 3.1.", "Text, grid and XSD schema diagram views, with XPath 3.1."));
                ui.label(RichText::new(l("Hecho en Rust con egui, roxmltree y xee.", "Made in Rust with egui, roxmltree and xee.")).color(c().muted));
                ui.add_space(8.0);
                ui.button(l("Cerrar", "Close")).clicked()
            });
            if r.inner || r.should_close() {
                self.about = false;
            }
        }
        self.generate_dialog_ui(ctx);
        self.infer_dialog_ui(ctx);
        self.remote_dialog_ui(ctx);
        if self.shortcuts_help {
            let r = egui::Modal::new(egui::Id::unique("atajos")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.heading(l("Atajos de teclado", "Keyboard shortcuts"));
                egui::Grid::new("tabla-atajos").striped(true).show(ui, |ui| {
                    for (k, v) in [
                        ("Ctrl+N / Ctrl+O / Ctrl+S", l("Nuevo / Abrir / Guardar", "New / Open / Save")),
                        ("Ctrl+W", l("Cerrar documento", "Close document")),
                        ("Ctrl+Tab", l("Siguiente documento", "Next document")),
                        ("Ctrl+Z / Ctrl+Y", l("Deshacer / Rehacer", "Undo / Redo")),
                        ("Ctrl+1 / 2 / 3", l("Texto / Cuadrícula / Esquema", "Text / Grid / Schema")),
                        ("F7", l("Comprobar buen formato", "Check well-formedness")),
                        (l("Ctrl+Mayús+F", "Ctrl+Shift+F"), l("Formatear con sangría", "Pretty-print")),
                        ("F10", l("Evaluar XPath", "Evaluate XPath")),
                        (l("Doble clic", "Double-click"), l("Editar un valor o un nombre en la cuadrícula", "Edit a value or a name in the grid")),
                        (l("Clic derecho", "Right-click"), l("Añadir, duplicar o eliminar nodos", "Add, duplicate or delete nodes")),
                        (l("Ctrl + rueda", "Ctrl + wheel"), l("Zoom del diagrama", "Diagram zoom")),
                    ] {
                        ui.label(RichText::new(k).monospace());
                        ui.label(v);
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                ui.button(l("Cerrar", "Close")).clicked()
            });
            if r.inner || r.should_close() {
                self.shortcuts_help = false;
            }
        }
        if let Some(p) = &self.pending {
            let (title, what) = match p {
                Pending::CloseTab(i) => (
                    l("Cambios sin guardar", "Unsaved changes"),
                    tr!("«{}» tiene cambios sin guardar.", "“{}” has unsaved changes.", self.tabs.get(*i).map(|t| t.title.as_str()).unwrap_or("")),
                ),
                Pending::Exit => (l("Cambios sin guardar", "Unsaved changes"), l("Hay documentos con cambios sin guardar.", "Some documents have unsaved changes.").to_string()),
            };
            let mut choice = None;
            egui::Modal::new(egui::Id::unique("pendiente")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(title);
                ui.label(what);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if matches!(p, Pending::CloseTab(_)) && ui.button(l("Guardar", "Save")).clicked() {
                        choice = Some(0);
                    }
                    if ui.button(l("Descartar cambios", "Discard changes")).clicked() {
                        choice = Some(1);
                    }
                    if ui.button(l("Cancelar", "Cancel")).clicked() {
                        choice = Some(2);
                    }
                });
            });
            if let Some(c) = choice {
                match (self.pending.take().unwrap(), c) {
                    (Pending::CloseTab(i), 0) => {
                        self.active = i;
                        self.save_active(false);
                        if !self.tabs[i].dirty {
                            self.close_tab(i, true);
                        }
                    }
                    (Pending::CloseTab(i), 1) => self.close_tab(i, true),
                    (Pending::Exit, 1) => {
                        self.allow_exit = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    _ => {}
                }
            }
        }
    }
}

fn shortcut_button(ui: &mut egui::Ui, label: &str, keys: &str) -> bool {
    ui.add(egui::Button::new(label).shortcut_text(keys)).clicked()
}

fn short_value(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 90 {
        format!("{}…", one.chars().take(90).collect::<String>())
    } else {
        one
    }
}

fn node_string(doc: &Document, id: NodeId) -> String {
    let n = doc.node(id);
    match n.kind {
        NodeKind::Element => {
            let mut s = String::new();
            fn collect(doc: &Document, id: NodeId, s: &mut String) {
                for &c in &doc.node(id).children {
                    let cn = doc.node(c);
                    if cn.kind == NodeKind::Text {
                        s.push_str(&cn.text);
                    } else if cn.is_element() {
                        collect(doc, c, s);
                    }
                    if s.len() > 400 {
                        return;
                    }
                }
            }
            collect(doc, id, &mut s);
            s
        }
        _ => n.text.clone(),
    }
}

fn human_size(n: usize) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / 1024.0 / 1024.0)
    }
}

fn node_info(ui: &mut egui::Ui, tab: &DocTab) {
    let (Some(doc), Some(id)) = (tab.doc.as_ref(), tab.selected) else {
        ui.label(RichText::new(l("Selecciona un nodo en la cuadrícula, en el árbol o en el texto.", "Select a node in the grid, the outline or the text.")).color(c().muted));
        return;
    };
    let n = doc.node(id);
    if let Some(ai) = tab.selected_attr.filter(|&i| i < n.attributes.len()) {
        let a = &n.attributes[ai];
        ui.label(RichText::new(format!("= {}", a.name.display())).color(c().syn_attr).strong().size(15.0));
        egui::Grid::new("info-attr").num_columns(2).show(ui, |ui| {
            ui.label(RichText::new(l("Elemento", "Element")).color(c().muted));
            ui.label(n.name.display());
            ui.end_row();
            ui.label(RichText::new(l("Valor", "Value")).color(c().muted));
            ui.label(&a.value);
            ui.end_row();
            if let Some(ns) = &a.name.ns {
                ui.label(RichText::new(l("Espacio de nombres", "Namespace")).color(c().muted));
                ui.label(ns);
                ui.end_row();
            }
        });
        return;
    }
    let title = match n.kind {
        NodeKind::Element => RichText::new(format!("‹› {}", n.name.display())).color(c().syn_element),
        NodeKind::Text => RichText::new(l("Texto", "Text")),
        NodeKind::Comment => RichText::new(l("Comentario", "Comment")).color(c().syn_comment),
        NodeKind::Pi => RichText::new(tr!("Instrucción {}", "Instruction {}", n.name.local)).color(c().syn_pi),
        NodeKind::Root => RichText::new(l("Documento", "Document")),
    };
    ui.label(title.strong().size(15.0));
    let pos = doc.lines.line_col(&tab.source, n.range.start.min(tab.source.len()));
    egui::Grid::new("info-nodo").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
        ui.label(RichText::new("XPath").color(c().muted));
        ui.horizontal(|ui| {
            let xp = doc.xpath_of(id);
            ui.label(RichText::new(&xp).monospace().small());
            if ui.small_button(icon::COPY).on_hover_text(l("Copiar", "Copy")).clicked() {
                ui.ctx().copy_text(xp);
            }
        });
        ui.end_row();
        ui.label(RichText::new(l("Posición", "Position")).color(c().muted));
        ui.label(tr!("línea {}, columna {}", "line {}, column {}", pos.line, pos.col));
        ui.end_row();
        if let Some(ns) = &n.name.ns {
            ui.label(RichText::new(l("Espacio de nombres", "Namespace")).color(c().muted));
            ui.label(ns);
            ui.end_row();
        }
        if n.is_element() {
            ui.label(RichText::new(l("Atributos", "Attributes")).color(c().muted));
            ui.label(n.attributes.len().to_string());
            ui.end_row();
            ui.label(RichText::new(l("Elementos hijos", "Child elements")).color(c().muted));
            ui.label(doc.element_children(id).count().to_string());
            ui.end_row();
            if doc.is_simple_element(id) {
                ui.label(RichText::new(l("Texto", "Text")).color(c().muted));
                ui.label(short_value(&doc.simple_text(id)));
                ui.end_row();
            }
        } else {
            ui.label(RichText::new(l("Contenido", "Content")).color(c().muted));
            ui.label(short_value(&n.text));
            ui.end_row();
        }
    });
    if !n.attributes.is_empty() {
        ui.add_space(4.0);
        egui::Grid::new("info-attrs").striped(true).num_columns(2).show(ui, |ui| {
            for a in &n.attributes {
                ui.label(RichText::new(a.name.display()).color(c().syn_attr));
                ui.label(short_value(&a.value));
                ui.end_row();
            }
        });
    }
}

impl eframe::App for XmlHawkApp {
    /// La ventana se borra con el color de los paneles, que no pintan su fondo.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        c().panel.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // `cpu_usage` es lo que tardó el fotograma anterior, con su espera.
        if let Some(waited_now) = self.frame_limit(&ctx) {
            let waited_before = std::mem::replace(&mut self.frame_wait, waited_now);
            if let Some(p) = self.profile.as_mut() {
                p.frame(frame.info().cpu_usage.map(|t| (t - waited_before.as_secs_f32()).max(0.0)));
            }
        }
        self.flush_deferred_reparse(&ctx);
        self.shortcuts(&ctx);
        self.remote_downloads();
        self.ensure_assist_schema();
        self.ensure_schema_includes();

        // Archivos arrastrados a la ventana
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in dropped {
            self.open_path(&p);
        }

        // Cerrar la ventana con cambios sin guardar
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_exit && self.tabs.iter().any(|t| t.dirty) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Exit);
        }

        let title = match self.tabs.get(self.active) {
            Some(t) => format!("{} — XMLHawk", t.display_title()),
            None => "XMLHawk".to_string(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("herramientas").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("estado").show(ui, |ui| self.status_bar(ui));
        if self.settings.show_bottom {
            egui::Panel::bottom("inferior")
                .resizable(true)
                .default_size(170.0)
                .max_size(480.0)
                .min_size(90.0)
                .show(ui, |ui| self.bottom_panel(ui));
        }
        let helpers_useful = self.tabs.get(self.active).is_some_and(|t| !t.is_xsd());
        if self.settings.show_helpers && helpers_useful {
            egui::Panel::right("ayudantes")
                .resizable(true)
                .default_size(250.0)
                .min_size(190.0)
                .max_size(420.0)
                .show(ui, |ui| self.helpers_panel(ui));
        }
        if self.settings.show_left && !self.tabs.is_empty() {
            egui::Panel::left("izquierda")
                .resizable(true)
                .default_size(270.0)
                .min_size(180.0)
                .max_size(440.0)
                .show(ui, |ui| self.left_panel(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));
        self.dialogs(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }
}

/// Símbolo del logotipo (la X con el halcón), cargado una sola vez como textura.
fn mark_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("xmlhawk-simbolo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let png = eframe::icon_data::from_png_bytes(include_bytes!("../assets/xmlhawk-mark.png")).unwrap_or_default();
    let image = egui::ColorImage::from_rgba_unmultiplied([png.width as usize, png.height as usize], &png.rgba);
    let t = ctx.load_texture("xmlhawk-simbolo", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Logotipo: el símbolo, «XML» en el color del texto y «Hawk» en menta.
fn wordmark(ui: &mut egui::Ui, size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mark = mark_texture(ui.ctx());
        let h = size * 1.3;
        let w = h * mark.resolution_vec2().x / mark.resolution_vec2().y.max(1.0);
        ui.add(egui::Image::new((mark.id(), mark.resolution_vec2())).fit_to_exact_size(egui::vec2(w, h)));
        ui.add_space(size * 0.35);
        let hawk = if theme::is_dark() { MINT } else { MINT_DARK };
        ui.label(RichText::new("XML").font(theme::semibold(size)).color(c().text));
        ui.label(RichText::new("Hawk").font(theme::semibold(size)).color(hawk));
    });
}

/// Valores que permite el esquema para la celda que se va a editar.
fn value_options(t: &DocTab, target: &EditTarget) -> Vec<String> {
    let (Some(schema), Some(doc)) = (t.assist_schema.as_deref(), t.current_doc()) else { return Vec::new() };
    let assist = Assist::new(schema);
    match target {
        EditTarget::AttrValue(el, i) => {
            let Some(decl) = assist.decl_for_node(doc, *el) else { return Vec::new() };
            let a = &doc.node(*el).attributes[*i];
            assist.attribute_values(&decl, &a.name.local, a.name.ns.as_deref()).values
        }
        EditTarget::ElementText(el) => {
            assist.decl_for_node(doc, *el).map(|d| assist.element_values(&d).values).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}
