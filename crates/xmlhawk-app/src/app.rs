//! Ventana principal de XMLHawk.

use crate::grid_view::{self, GridAction};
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
    /// Tema oscuro (el de la marca) o claro.
    dark: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { recent: Vec::new(), show_left: true, show_bottom: true, dark: true }
    }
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
    focus_xpath: bool,
    allow_exit: bool,
    untitled: u32,
    window_title: String,
}

const NEW_DOC: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<raiz>\n  <elemento atributo=\"valor\">texto</elemento>\n</raiz>\n";

fn sc(mods: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods, key)
}
const CTRL: Modifiers = Modifiers::COMMAND;
fn ctrl_shift() -> Modifiers {
    Modifiers::COMMAND | Modifiers::SHIFT
}

fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Hora UTC; suficiente para ordenar los mensajes de la sesión.
    format!("{:02}:{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60, secs % 60)
}

impl XmlHawkApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        let settings: Settings = cc.storage.and_then(|s| eframe::get_value(s, eframe::APP_KEY)).unwrap_or_default();
        theme::setup(&cc.egui_ctx, settings.dark);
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
            focus_xpath: false,
            allow_exit: false,
            untitled: 0,
            window_title: String::new(),
        };
        for f in files {
            app.open_path(&f);
        }
        if app.tabs.is_empty() {
            app.open_sample(samples::CATALOGO_XSD_NAME);
            app.open_sample(samples::CATALOGO_XML_NAME);
            app.msg(Level::Info, "Bienvenido a XMLHawk. Se han abierto dos ejemplos: un catálogo XML y su esquema XSD.", None, None);
        }
        app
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
        let mut t = DocTab::new(id, format!("Sin título {}.xml", self.untitled), NEW_DOC.to_string(), None, Encoding::Utf8 { bom: false });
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
                    self.msg(Level::Info, format!("Abierto {title}"), Some(id), None);
                } else if let Some((m, pos, off)) = err {
                    self.msg(
                        Level::Error,
                        format!("{title}: no está bien formado — {m} (línea {}, columna {})", pos.line, pos.col),
                        Some(id),
                        Some(off),
                    );
                    self.bottom = BottomTab::Messages;
                }
            }
            Err(e) => self.msg(Level::Error, format!("No se pudo abrir {}: {e}", path.display()), None, None),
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
            .set_title("Abrir documento XML")
            .add_filter("Documentos XML", &["xml", "xsd", "xsl", "xslt", "svg", "wsdl", "rss", "atom", "xhtml", "config", "csproj", "plist", "kml", "gpx", "dita"])
            .add_filter("Todos los archivos", &["*"]);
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
                .set_title("Guardar como")
                .set_file_name(&tab.title)
                .add_filter("Documentos XML", &["xml", "xsd", "xsl", "xslt"])
                .add_filter("Todos los archivos", &["*"]);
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
                self.msg(Level::Ok, format!("Guardado {title}"), Some(id), None);
            }
            Err(e) => self.msg(Level::Error, format!("No se pudo guardar {title}: {e}"), Some(id), None),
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
                    format!("{title}: no está bien formado — {m} (línea {}, columna {})", pos.line, pos.col),
                    Some(id),
                    Some(off),
                );
            }
            None => {
                let n = tab.doc.as_ref().map(|d| d.element_count()).unwrap_or(0);
                let extra = if tab.is_xsd() { " Es un esquema XSD." } else { "" };
                self.msg(Level::Ok, format!("{title}: el documento está bien formado ({n} elementos).{extra}"), Some(id), None);
            }
        }
        self.bottom = BottomTab::Messages;
        self.settings.show_bottom = true;
    }

    fn pretty_print(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Some(doc) = tab.current_doc() else {
            let id = tab.id;
            self.msg(Level::Warn, "No se puede formatear: el documento no está bien formado.", Some(id), None);
            return;
        };
        let unit = xmlhawk_core::edit::indent_unit(&tab.source, doc);
        let out = xmlhawk_core::format::pretty_print(&tab.source, doc, &unit);
        tab.replace_all(out);
        let id = tab.id;
        self.msg(Level::Ok, "Documento formateado con sangría.", Some(id), None);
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
            self.msg(Level::Warn, "El documento no indica ningún esquema (xsi:noNamespaceSchemaLocation o xsi:schemaLocation).", Some(id), None);
            return;
        };
        match tab.path.as_ref().and_then(|p| p.parent()).map(|d| d.join(&loc)) {
            Some(p) if p.exists() => self.open_path(&p),
            _ => {
                if samples::get(&loc).is_some() {
                    self.open_sample(&loc);
                } else {
                    self.msg(Level::Warn, format!("No se encuentra el esquema «{loc}»."), Some(id), None);
                }
            }
        }
    }

    fn evaluate_xpath(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let expr = tab.xpath.expr.trim().to_string();
        if expr.is_empty() {
            return;
        }
        let Some(doc) = tab.current_doc() else {
            tab.xpath.result = Some(Err("El documento no está bien formado.".into()));
            return;
        };
        let start = std::time::Instant::now();
        match xpath::evaluate(doc, &expr) {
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
            self.msg(Level::Error, format!("{title}: no se puede validar porque no está bien formado."), Some(id), off);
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
                        roots.push((s, cham));
                    }
                    Err(w) => {
                        if inc.namespace.as_deref() != Some("http://www.w3.org/XML/1998/namespace") {
                            warnings.push(w);
                        }
                    }
                }
            }
            let loaded = if roots.is_empty() {
                Ok(schemas::Loaded { schema: Schema::default(), files: Vec::new(), warnings: Vec::new() })
            } else {
                schemas::load(roots, &opener)
            };
            match loaded {
                Ok(l) => {
                    warnings.extend(l.warnings.iter().cloned());
                    let label = if l.files.is_empty() { title.clone() } else { format!("{title} y {} incluidos", l.files.len()) };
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
                    format!("{title} no indica ningún esquema. Usa XML → Asignar esquema… para elegir uno."),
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
            (Some(e), _, _) => self.msg(Level::Error, format!("{title}: no se pudo cargar el esquema. {e}"), Some(id), None),
            (None, 0, ValidationKind::Instance) => {
                self.msg(Level::Ok, format!("{title} es válido según {}.", state.label), Some(id), None)
            }
            (None, 0, ValidationKind::SchemaCheck) => {
                self.msg(Level::Ok, format!("{title}: el esquema es correcto; todas sus referencias se resuelven."), Some(id), None)
            }
            (None, n, ValidationKind::Instance) => self.msg(
                Level::Error,
                format!("{title} no es válido según {}: {n} {}.", state.label, if n == 1 { "error" } else { "errores" }),
                Some(id),
                None,
            ),
            (None, n, ValidationKind::SchemaCheck) => self.msg(
                Level::Error,
                format!("{title}: {n} {} en el esquema.", if n == 1 { "problema" } else { "problemas" }),
                Some(id),
                None,
            ),
        }
        self.bottom = if state.is_valid() { BottomTab::Messages } else { BottomTab::Validation };
        self.settings.show_bottom = true;
        self.tabs[self.active].validation = Some(state);
    }

    /// Elige un XSD y lo indica en el documento (xsi:noNamespaceSchemaLocation o xsi:schemaLocation).
    fn assign_schema(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let id = tab.id;
        if tab.is_xsd() {
            self.msg(Level::Warn, "Este documento ya es un esquema XSD.", Some(id), None);
            return;
        }
        if tab.current_doc().is_none() {
            self.msg(Level::Warn, "Corrige primero los errores de formato del documento.", Some(id), None);
            return;
        }
        let mut dlg = rfd::FileDialog::new()
            .set_title("Asignar esquema XSD")
            .add_filter("Esquemas XSD", &["xsd"])
            .add_filter("Todos los archivos", &["*"]);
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
        self.msg(Level::Info, format!("Esquema asignado: {loc}"), Some(id), None);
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
                        "Pulsa F8 para validar el documento contra su esquema XSD. En un XSD, F8 comprueba que todas sus referencias se resuelven.",
                    )
                    .color(c().muted),
                );
                if ui.add(theme::primary_button(with_icon(icon::VALIDATE, "Validar (F8)"))).clicked() {
                    rerun = true;
                }
            }
            Some(v) => {
                ui.horizontal(|ui| {
                    if let Some(e) = &v.load_error {
                        ui.colored_label(c().warn, format!("⚠ {e}"));
                    } else if v.issues.is_empty() {
                        let text = match v.kind {
                            ValidationKind::Instance => format!("✔ Válido según {}", v.label),
                            ValidationKind::SchemaCheck => "✔ Esquema correcto: todas las referencias se resuelven".to_string(),
                        };
                        ui.colored_label(c().ok, text);
                    } else {
                        let n = v.issues.len();
                        let what = if n == 1 { "1 error".to_string() } else { format!("{n} errores") };
                        let text = match v.kind {
                            ValidationKind::Instance => format!("✖ {what} según {}", v.label),
                            ValidationKind::SchemaCheck => format!("✖ {what} en el esquema"),
                        };
                        ui.colored_label(c().error, RichText::new(text).strong());
                    }
                    if v.stale {
                        ui.label(RichText::new("(sin actualizar: el texto tiene errores de formato)").small().color(c().muted));
                    } else if v.schema.is_some() {
                        ui.label(RichText::new("· se actualiza al editar").small().color(c().muted));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(with_icon(icon::ERASE, "Quitar marcas")).clicked() {
                            clear = true;
                        }
                        if ui.small_button(with_icon(icon::REFRESH, "Volver a validar")).clicked() {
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
            ui.menu_button("Archivo", |ui| {
                ui.set_min_width(230.0);
                if shortcut_button(ui, "Nuevo", "Ctrl+N") {
                    self.new_document();
                    ui.close();
                }
                if shortcut_button(ui, "Abrir…", "Ctrl+O") {
                    ui.close();
                    self.open_dialog();
                }
                ui.menu_button("Ejemplos", |ui| {
                    for name in [samples::CATALOGO_XML_NAME, samples::CATALOGO_XSD_NAME] {
                        if ui.button(name).clicked() {
                            self.open_sample(name);
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Recientes", |ui| {
                    if self.settings.recent.is_empty() {
                        ui.label(RichText::new("(ninguno)").color(c().muted));
                    }
                    for r in self.settings.recent.clone() {
                        if ui.button(&r).clicked() {
                            self.open_path(Path::new(&r));
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if shortcut_button(ui, "Guardar", "Ctrl+S") {
                    ui.close();
                    self.save_active(false);
                }
                if shortcut_button(ui, "Guardar como…", "Ctrl+Mayús+S") {
                    ui.close();
                    self.save_active(true);
                }
                if shortcut_button(ui, "Cerrar", "Ctrl+W") {
                    self.close_tab(self.active, false);
                    ui.close();
                }
                ui.separator();
                if ui.button("Salir").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    ui.close();
                }
            });
            ui.menu_button("Editar", |ui| {
                ui.set_min_width(230.0);
                let (can_undo, can_redo) = self.tabs.get(self.active).map(|t| (t.can_undo(), t.can_redo())).unwrap_or((false, false));
                if ui.add_enabled(can_undo, egui::Button::new("Deshacer").shortcut_text("Ctrl+Z")).clicked() {
                    self.tabs[self.active].undo();
                    ui.close();
                }
                if ui.add_enabled(can_redo, egui::Button::new("Rehacer").shortcut_text("Ctrl+Y")).clicked() {
                    self.tabs[self.active].redo();
                    ui.close();
                }
                ui.separator();
                let sel = self.tabs.get(self.active).and_then(|t| t.selected.zip(t.doc.as_ref()));
                if ui.add_enabled(sel.is_some(), egui::Button::new("Copiar XPath del nodo seleccionado")).clicked() {
                    if let Some((id, doc)) = sel {
                        ui.ctx().copy_text(doc.xpath_of(id));
                    }
                    ui.close();
                }
            });
            ui.menu_button("Vista", |ui| {
                ui.set_min_width(230.0);
                let is_xsd = self.tabs.get(self.active).is_some_and(|t| t.is_xsd());
                for (label, v, key, enabled) in [
                    ("Texto", View::Text, "Ctrl+1", true),
                    ("Cuadrícula", View::Grid, "Ctrl+2", true),
                    ("Esquema", View::Schema, "Ctrl+3", is_xsd),
                ] {
                    if ui.add_enabled(enabled, egui::Button::new(label).shortcut_text(key)).clicked() {
                        if let Some(t) = self.tabs.get_mut(self.active) {
                            t.view = v;
                        }
                        ui.close();
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.settings.show_left, "Panel de estructura e información");
                ui.checkbox(&mut self.settings.show_bottom, "Panel de mensajes y XPath");
                ui.separator();
                if ui.checkbox(&mut self.settings.dark, "Tema oscuro").changed() {
                    theme::set_dark(ui.ctx(), self.settings.dark);
                }
            });
            ui.menu_button("XML", |ui| {
                ui.set_min_width(260.0);
                if shortcut_button(ui, "Comprobar buen formato", "F7") {
                    self.check_well_formed();
                    ui.close();
                }
                if shortcut_button(ui, "Validar con el esquema", "F8") {
                    ui.close();
                    self.validate_active();
                }
                if ui.button("Asignar esquema…").clicked() {
                    ui.close();
                    self.assign_schema();
                }
                ui.separator();
                if shortcut_button(ui, "Formatear con sangría", "Ctrl+Mayús+F") {
                    self.pretty_print();
                    ui.close();
                }
                if ui.button("Abrir el esquema asignado").clicked() {
                    self.open_assigned_schema();
                    ui.close();
                }
                ui.separator();
                if shortcut_button(ui, "Evaluar XPath…", "F10") {
                    self.bottom = BottomTab::XPath;
                    self.settings.show_bottom = true;
                    self.focus_xpath = true;
                    ui.close();
                }
            });
            ui.menu_button("Ayuda", |ui| {
                if ui.button("Atajos de teclado").clicked() {
                    self.shortcuts_help = true;
                    ui.close();
                }
                if ui.button("Acerca de XMLHawk").clicked() {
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
            if ui.button(with_icon(icon::NEW, "Nuevo")).on_hover_text("Nuevo documento (Ctrl+N)").clicked() {
                self.new_document();
            }
            if ui.button(with_icon(icon::OPEN, "Abrir")).on_hover_text("Abrir (Ctrl+O)").clicked() {
                self.open_dialog();
            }
            if ui.button(with_icon(icon::SAVE, "Guardar")).on_hover_text("Guardar (Ctrl+S)").clicked() {
                self.save_active(false);
            }
            ui.separator();
            let (can_undo, can_redo) = self.tabs.get(self.active).map(|t| (t.can_undo(), t.can_redo())).unwrap_or((false, false));
            if ui.add_enabled(can_undo, egui::Button::new(icon::UNDO)).on_hover_text("Deshacer (Ctrl+Z)").clicked() {
                self.tabs[self.active].undo();
            }
            if ui.add_enabled(can_redo, egui::Button::new(icon::REDO)).on_hover_text("Rehacer (Ctrl+Y)").clicked() {
                self.tabs[self.active].redo();
            }
            ui.separator();
            if ui.button(with_icon(icon::CHECK, "Buen formato")).on_hover_text("Comprobar que el XML está bien formado (F7)").clicked() {
                self.check_well_formed();
            }
            if ui.add(theme::primary_button(with_icon(icon::VALIDATE, "Validar"))).on_hover_text("Validar contra el esquema XSD (F8)").clicked() {
                self.validate_active();
            }
            if ui.button(with_icon(icon::FORMAT, "Formatear")).on_hover_text("Formatear con sangría (Ctrl+Mayús+F)").clicked() {
                self.pretty_print();
            }
            if ui.button(with_icon(icon::SEARCH, "XPath")).on_hover_text("Evaluar una expresión XPath 3.1 (F10)").clicked() {
                self.bottom = BottomTab::XPath;
                self.settings.show_bottom = true;
                self.focus_xpath = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (glyph, tip) = if self.settings.dark { (icon::SUN, "Tema claro") } else { (icon::MOON, "Tema oscuro") };
                if ui.button(glyph).on_hover_text(tip).clicked() {
                    self.settings.dark = !self.settings.dark;
                    theme::set_dark(ui.ctx(), self.settings.dark);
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
                                    None => r.on_hover_text("Documento sin guardar"),
                                };
                                if r.clicked() {
                                    self.active = i;
                                }
                                if r.middle_clicked() {
                                    close = Some(i);
                                }
                                if ui
                                    .add(egui::Button::new(RichText::new(icon::CLOSE).size(12.0).color(c().muted)).frame(false))
                                    .on_hover_text("Cerrar")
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
                (icon::CODE, "Texto", View::Text),
                (icon::TABLE, "Cuadrícula", View::Grid),
                (icon::SCHEMA, "Esquema", View::Schema),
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
                let r = if v == View::Schema { r.on_disabled_hover_text("Disponible para documentos XSD") } else { r };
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
                if ui.button("Abrir un documento…").clicked() {
                    self.open_dialog();
                }
                if ui.button("Nuevo documento").clicked() {
                    self.new_document();
                }
                if ui.button("Ver los ejemplos").clicked() {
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
                text_view::show(ui, &mut self.tabs[active], cache);
            }
            View::Grid => {
                let actions = grid_view::show(ui, &mut self.tabs[active]);
                self.apply_grid_actions(ui.ctx(), actions);
            }
            View::Schema => {
                if let Some(n) = schema_view::show(ui, &mut self.tabs[active]) {
                    let t = &mut self.tabs[active];
                    t.select(n, true);
                    t.view = View::Text;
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
                    GridAction::StartEdit(e) => new_edit = Some(e),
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

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let reveal = self.last_selection != (tab.id, tab.selected);
        let height = ui.available_height();
        let mut clicked = None;
        let mut jump = None;
        ui.label(RichText::new(with_icon(icon::TREE, "Estructura")).font(theme::semibold(13.5)));
        ui.allocate_ui(egui::vec2(ui.available_width(), height * 0.55), |ui| {
            clicked = outline::show(ui, tab, reveal);
        });
        ui.separator();
        ui.label(RichText::new(with_icon(icon::INFO, "Información")).font(theme::semibold(13.5)));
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
        if let Some(n) = jump {
            t.select(n, true);
            t.view = View::Text;
        }
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let n = self.messages.len();
            ui.selectable_value(&mut self.bottom, BottomTab::Messages, with_icon(icon::MESSAGES, &format!("Mensajes ({n})")));
            let vlabel = match self.tabs.get(self.active).and_then(|t| t.validation.as_ref()) {
                Some(v) if !v.issues.is_empty() => format!("Validación ({})", v.issues.len()),
                _ => "Validación".to_string(),
            };
            ui.selectable_value(&mut self.bottom, BottomTab::Validation, with_icon(icon::VALIDATE, &vlabel));
            ui.selectable_value(&mut self.bottom, BottomTab::XPath, with_icon(icon::SEARCH, "XPath / consulta"));
            if self.bottom == BottomTab::Messages {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Limpiar").clicked() {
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
                    ui.label(RichText::new("No hay mensajes.").color(c().muted));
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
                            if ui.link("ir al error").clicked() {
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
                    .hint_text("p. ej.  //libro[precio > 20]/titulo")
                    .desired_width(w),
            );
            if self.focus_xpath {
                r.request_focus();
                self.focus_xpath = false;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                run = true;
            }
            if ui.add(theme::primary_button(with_icon(icon::PLAY, "Evaluar"))).clicked() {
                run = true;
            }
        });
        if run {
            self.evaluate_xpath();
        }
        let Some(tab) = self.tabs.get_mut(self.active) else { return };
        let Some(result) = &tab.xpath.result else {
            ui.label(
                RichText::new("Escribe una expresión y pulsa Intro. Los nodos encontrados se resaltan en la cuadrícula y en el texto.")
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
                    let label = if n == 1 { "1 resultado".to_string() } else { format!("{n} resultados") };
                    ui.label(RichText::new(label).strong());
                    ui.label(RichText::new(format!("en {:.1} ms", tab.xpath.elapsed_ms)).color(c().muted));
                    if let Some(ns) = &tab.xpath.default_ns {
                        ui.label(
                            RichText::new(format!("· espacio de nombres por defecto aplicado: {ns}"))
                                .small()
                                .color(c().muted),
                        );
                    }
                });
                let doc = tab.doc.as_ref();
                egui::ScrollArea::vertical().id_salt("xpath-res").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("xpath-tabla").striped(true).num_columns(4).spacing([12.0, 3.0]).show(ui, |ui| {
                        ui.label(RichText::new("#").strong());
                        ui.label(RichText::new("Tipo").strong());
                        ui.label(RichText::new("Valor").strong());
                        ui.label(RichText::new("Ubicación").strong());
                        ui.end_row();
                        for (i, it) in items.iter().enumerate().take(2000) {
                            ui.label(RichText::new((i + 1).to_string()).color(c().muted).monospace());
                            match (it, doc) {
                                (XPathItem::Node(id), Some(doc)) => {
                                    let n = doc.node(*id);
                                    let kind = match n.kind {
                                        NodeKind::Element => "elemento",
                                        NodeKind::Text => "texto",
                                        NodeKind::Comment => "comentario",
                                        NodeKind::Pi => "instrucción",
                                        NodeKind::Root => "documento",
                                    };
                                    ui.label(RichText::new(kind).color(c().syn_element));
                                    ui.label(short_value(&node_string(doc, *id)));
                                    if ui.link(doc.xpath_of(*id)).clicked() {
                                        select = Some(*id);
                                    }
                                }
                                (XPathItem::Attribute(el, ai), Some(doc)) => {
                                    let a = &doc.node(*el).attributes[*ai];
                                    ui.label(RichText::new("atributo").color(c().syn_attr));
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
                    ui.label(RichText::new("✔ Bien formado").color(c().ok));
                }
                Some(e) => {
                    if ui
                        .link(RichText::new(format!("✖ Error en la línea {}, columna {}", e.pos.line, e.pos.col)).color(c().error))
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
                    if ui.link(RichText::new("⚠ Esquema no cargado").color(c().warn)).on_hover_text(e).clicked() {
                        open_validation = true;
                    }
                } else if v.issues.is_empty() {
                    let label = if v.kind == ValidationKind::SchemaCheck { "✔ Esquema correcto" } else { "✔ Válido" };
                    let mut text = RichText::new(label).color(c().ok);
                    if v.stale {
                        text = text.color(c().muted);
                    }
                    ui.label(text).on_hover_text(format!("Según {}", v.label));
                } else {
                    let n = v.issues.len();
                    let label = if n == 1 { "✖ 1 error de validación".to_string() } else { format!("✖ {n} errores de validación") };
                    if ui.link(RichText::new(label).color(c().error)).clicked() {
                        open_validation = true;
                    }
                }
            }
            ui.separator();
            if let Some(d) = &t.doc {
                let lc = d.lines.line_col(&t.source, t.cursor.min(t.source.len()));
                ui.label(format!("Línea {}, columna {}", lc.line, lc.col));
                ui.separator();
                if let Some(sel) = t.selected {
                    ui.label(RichText::new(d.xpath_of(sel)).monospace().color(c().muted));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(t.encoding.label());
                ui.separator();
                ui.label(human_size(t.source.len()));
                if let Some(d) = &t.doc {
                    ui.separator();
                    ui.label(format!("{} elementos", d.element_count()));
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
                ui.label(format!("Versión {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label("Vistas de texto, cuadrícula y diagrama de esquemas XSD, con XPath 3.1.");
                ui.label(RichText::new("Hecho en Rust con egui, roxmltree y xee.").color(c().muted));
                ui.add_space(8.0);
                ui.button("Cerrar").clicked()
            });
            if r.inner || r.should_close() {
                self.about = false;
            }
        }
        if self.shortcuts_help {
            let r = egui::Modal::new(egui::Id::unique("atajos")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.heading("Atajos de teclado");
                egui::Grid::new("tabla-atajos").striped(true).show(ui, |ui| {
                    for (k, v) in [
                        ("Ctrl+N / Ctrl+O / Ctrl+S", "Nuevo / Abrir / Guardar"),
                        ("Ctrl+W", "Cerrar documento"),
                        ("Ctrl+Tab", "Siguiente documento"),
                        ("Ctrl+Z / Ctrl+Y", "Deshacer / Rehacer"),
                        ("Ctrl+1 / 2 / 3", "Texto / Cuadrícula / Esquema"),
                        ("F7", "Comprobar buen formato"),
                        ("Ctrl+Mayús+F", "Formatear con sangría"),
                        ("F10", "Evaluar XPath"),
                        ("Doble clic", "Editar un valor o un nombre en la cuadrícula"),
                        ("Clic derecho", "Añadir, duplicar o eliminar nodos"),
                        ("Ctrl + rueda", "Zoom del diagrama"),
                    ] {
                        ui.label(RichText::new(k).monospace());
                        ui.label(v);
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                ui.button("Cerrar").clicked()
            });
            if r.inner || r.should_close() {
                self.shortcuts_help = false;
            }
        }
        if let Some(p) = &self.pending {
            let (title, what) = match p {
                Pending::CloseTab(i) => (
                    "Cambios sin guardar",
                    format!("«{}» tiene cambios sin guardar.", self.tabs.get(*i).map(|t| t.title.as_str()).unwrap_or("")),
                ),
                Pending::Exit => ("Cambios sin guardar", "Hay documentos con cambios sin guardar.".to_string()),
            };
            let mut choice = None;
            egui::Modal::new(egui::Id::unique("pendiente")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(title);
                ui.label(what);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if matches!(p, Pending::CloseTab(_)) && ui.button("Guardar").clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Descartar cambios").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancelar").clicked() {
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
        ui.label(RichText::new("Selecciona un nodo en la cuadrícula, en el árbol o en el texto.").color(c().muted));
        return;
    };
    let n = doc.node(id);
    if let Some(ai) = tab.selected_attr.filter(|&i| i < n.attributes.len()) {
        let a = &n.attributes[ai];
        ui.label(RichText::new(format!("= {}", a.name.display())).color(c().syn_attr).strong().size(15.0));
        egui::Grid::new("info-attr").num_columns(2).show(ui, |ui| {
            ui.label(RichText::new("Elemento").color(c().muted));
            ui.label(n.name.display());
            ui.end_row();
            ui.label(RichText::new("Valor").color(c().muted));
            ui.label(&a.value);
            ui.end_row();
            if let Some(ns) = &a.name.ns {
                ui.label(RichText::new("Espacio de nombres").color(c().muted));
                ui.label(ns);
                ui.end_row();
            }
        });
        return;
    }
    let title = match n.kind {
        NodeKind::Element => RichText::new(format!("‹› {}", n.name.display())).color(c().syn_element),
        NodeKind::Text => RichText::new("Texto"),
        NodeKind::Comment => RichText::new("Comentario").color(c().syn_comment),
        NodeKind::Pi => RichText::new(format!("Instrucción {}", n.name.local)).color(c().syn_pi),
        NodeKind::Root => RichText::new("Documento"),
    };
    ui.label(title.strong().size(15.0));
    let pos = doc.lines.line_col(&tab.source, n.range.start.min(tab.source.len()));
    egui::Grid::new("info-nodo").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
        ui.label(RichText::new("XPath").color(c().muted));
        ui.horizontal(|ui| {
            let xp = doc.xpath_of(id);
            ui.label(RichText::new(&xp).monospace().small());
            if ui.small_button(icon::COPY).on_hover_text("Copiar").clicked() {
                ui.ctx().copy_text(xp);
            }
        });
        ui.end_row();
        ui.label(RichText::new("Posición").color(c().muted));
        ui.label(format!("línea {}, columna {}", pos.line, pos.col));
        ui.end_row();
        if let Some(ns) = &n.name.ns {
            ui.label(RichText::new("Espacio de nombres").color(c().muted));
            ui.label(ns);
            ui.end_row();
        }
        if n.is_element() {
            ui.label(RichText::new("Atributos").color(c().muted));
            ui.label(n.attributes.len().to_string());
            ui.end_row();
            ui.label(RichText::new("Elementos hijos").color(c().muted));
            ui.label(doc.element_children(id).count().to_string());
            ui.end_row();
            if doc.is_simple_element(id) {
                ui.label(RichText::new("Texto").color(c().muted));
                ui.label(short_value(&doc.simple_text(id)));
                ui.end_row();
            }
        } else {
            ui.label(RichText::new("Contenido").color(c().muted));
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
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);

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

/// Logotipo tipográfico: «XML» en el color del texto y «Hawk» en menta.
fn wordmark(ui: &mut egui::Ui, size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let hawk = if theme::is_dark() { MINT } else { MINT_DARK };
        ui.label(RichText::new("XML").font(theme::semibold(size)).color(c().text));
        ui.label(RichText::new("Hawk").font(theme::semibold(size)).color(hawk));
    });
}
