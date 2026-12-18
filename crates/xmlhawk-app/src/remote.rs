//! Esquemas de Internet (`http://` y `https://`): se descargan en segundo plano
//! y se guardan en una caché en disco.
//!
//! La interfaz nunca espera a la red: [`get`] devuelve el texto si ya está en
//! la caché y, si no, empieza la descarga y responde [`Fetch::Pending`].
//!
//! Junto a cada esquema guardado hay un archivo `.meta` con su dirección, cuándo
//! se actualizó por última vez (descarga o versión nueva), cuándo se comprobó y
//! el `ETag` / `Last-Modified` que dio el servidor. Una vez al día por esquema se
//! pregunta al servidor si ha cambiado (petición condicional: si no hay cambios
//! responde 304 sin enviar el archivo); también se puede pedir a mano.
//!
//! Cuando una descarga o una actualización termina sube [`generation`] y se pide
//! repintar, para que quien use el esquema lo vuelva a cargar.

use crate::tab::decode;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use xmlhawk_core::tr;

/// Tamaño máximo de un esquema descargado.
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Cada cuánto se pregunta al servidor si un esquema ha cambiado.
const CHECK_EVERY: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// Descargándose ahora.
    Pending,
    /// La descarga de esquemas está desactivada.
    Disabled,
    Failed(String),
}

/// Lo que pasó con un esquema remoto, para avisar en los mensajes.
#[derive(Clone, Debug)]
pub enum Event {
    Downloaded(String),
    /// Había una versión nueva en el servidor.
    Updated(String),
    /// Error tal como lo da la red (sin traducir: el idioma es de cada hilo).
    Failed(String, String),
}

/// Datos guardados de un esquema descargado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub url: String,
    /// Última vez que cambió la copia guardada (segundos desde 1970).
    pub updated: u64,
    /// Última vez que se preguntó al servidor.
    pub checked: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Meta {
    fn to_text(&self) -> String {
        let mut s = format!("url {}\nupdated {}\nchecked {}\n", self.url, self.updated, self.checked);
        if let Some(e) = &self.etag {
            s.push_str(&format!("etag {e}\n"));
        }
        if let Some(l) = &self.last_modified {
            s.push_str(&format!("last-modified {l}\n"));
        }
        s
    }

    fn parse(text: &str) -> Meta {
        let mut m = Meta::default();
        for line in text.lines() {
            let (k, v) = line.split_once(' ').unwrap_or((line, ""));
            match k {
                "url" => m.url = v.to_string(),
                "updated" => m.updated = v.parse().unwrap_or(0),
                "checked" => m.checked = v.parse().unwrap_or(0),
                "etag" => m.etag = Some(v.to_string()),
                "last-modified" => m.last_modified = Some(v.to_string()),
                _ => {}
            }
        }
        m
    }
}

/// Un esquema de la caché, para listarlo.
#[derive(Clone, Debug)]
pub struct Entry {
    pub meta: Meta,
    pub path: PathBuf,
    pub size: u64,
    /// Comprobándose ahora.
    pub checking: bool,
    /// Error de la última comprobación de esta sesión.
    pub error: Option<String>,
}

#[derive(Default)]
struct States {
    /// Descargas en curso (aún sin copia guardada).
    pending: HashSet<String>,
    /// Comprobaciones en curso.
    checking: HashSet<String>,
    /// Ya comprobados en esta sesión (para no insistir si el servidor no responde).
    checked: HashSet<String>,
    /// Errores (sin traducir) de descargas o comprobaciones de esta sesión.
    failed: HashMap<String, String>,
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static STATES: Mutex<Option<States>> = Mutex::new(None);
static CONTEXT: OnceLock<eframe::egui::Context> = OnceLock::new();
static CACHE_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());

fn with_states<R>(f: impl FnOnce(&mut States) -> R) -> R {
    let mut guard = STATES.lock().unwrap();
    f(guard.get_or_insert_with(States::default))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Fecha y hora local, `2026-12-18 06:12`.
pub fn format_time(secs: u64) -> String {
    use chrono::{DateTime, Local};
    match DateTime::from_timestamp(secs as i64, 0) {
        Some(t) if secs > 0 => t.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string(),
        _ => "—".into(),
    }
}

/// Lo ocurrido con los esquemas remotos desde la última llamada.
pub fn take_events() -> Vec<Event> {
    std::mem::take(&mut *EVENTS.lock().unwrap())
}

/// Mensaje de error de una descarga, en el idioma de la interfaz.
pub fn failure_message(url: &str, error: &str) -> String {
    tr!("No se pudo descargar {url}: {error}", "Could not download {url}: {error}")
}

/// Prepara el módulo: contexto para repintar al terminar una descarga.
pub fn init(ctx: &eframe::egui::Context, enabled: bool) {
    let _ = CONTEXT.set(ctx.clone());
    set_enabled(enabled);
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if on {
        // Volver a intentar lo que falló.
        with_states(|s| {
            s.failed.clear();
            s.checked.clear();
        });
    }
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Sube cada vez que termina una descarga o cambia una copia guardada.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// ¿Hay descargas en curso?
pub fn pending() -> bool {
    with_states(|s| !s.pending.is_empty())
}

pub fn is_remote(loc: &str) -> bool {
    let l = loc.trim().to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

fn finish(event: Option<Event>, changed: bool) {
    if let Some(e) = event {
        EVENTS.lock().unwrap().push(e);
    }
    if changed {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Texto del esquema de `url`: de la caché o, si no está, empieza a descargarlo.
/// Si la copia guardada lleva más de un día sin comprobarse, se pregunta al
/// servidor en segundo plano (y se sigue usando la copia mientras tanto).
pub fn get(url: &str) -> Result<String, Fetch> {
    if let Some(path) = cache_path(url) {
        if let Ok(bytes) = std::fs::read(&path) {
            let meta = read_meta(&path, url);
            if now().saturating_sub(meta.checked) >= CHECK_EVERY {
                start_check(url, false);
            }
            return Ok(decode(&bytes).0);
        }
    }
    let state = with_states(|s| {
        if s.pending.contains(url) {
            Err(Fetch::Pending)
        } else if let Some(e) = s.failed.get(url) {
            Err(Fetch::Failed(failure_message(url, e)))
        } else if !is_enabled() {
            Err(Fetch::Disabled)
        } else {
            s.pending.insert(url.to_string());
            Ok(())
        }
    });
    state?;
    let url = url.to_string();
    std::thread::spawn(move || {
        let result = fetch(&url, None).and_then(|r| match r {
            Response::Body(bytes, meta) => store(&url, &bytes, meta),
            Response::NotModified => Err("304".into()),
        });
        let event = with_states(|s| {
            s.pending.remove(&url);
            match result {
                Ok(()) => {
                    s.checked.insert(url.clone());
                    Event::Downloaded(url.clone())
                }
                Err(e) => {
                    s.failed.insert(url.clone(), e.clone());
                    Event::Failed(url.clone(), e)
                }
            }
        });
        finish(Some(event), true);
    });
    Err(Fetch::Pending)
}

/// Pregunta al servidor si estos esquemas han cambiado, aunque se hayan
/// comprobado hace poco. Solo los que ya están en la caché.
pub fn check_now(urls: impl IntoIterator<Item = String>) {
    for u in urls {
        start_check(&u, true);
    }
}

/// Comprueba todos los esquemas de la caché.
pub fn check_all() {
    check_now(entries().into_iter().map(|e| e.meta.url));
}

fn start_check(url: &str, force: bool) {
    if !is_enabled() {
        return;
    }
    let go = with_states(|s| {
        if s.checking.contains(url) || s.pending.contains(url) || (!force && s.checked.contains(url)) {
            return false;
        }
        s.checking.insert(url.to_string());
        s.failed.remove(url);
        true
    });
    if !go {
        return;
    }
    let url = url.to_string();
    std::thread::spawn(move || {
        let Some(path) = cache_path(&url) else { return };
        let old_meta = read_meta(&path, &url);
        let result = fetch(&url, Some(&old_meta)).and_then(|r| match r {
            // Sin cambios: solo se anota la comprobación.
            Response::NotModified => {
                write_meta(&path, &Meta { checked: now(), ..old_meta.clone() })?;
                Ok(false)
            }
            Response::Body(bytes, meta) => {
                let same = std::fs::read(&path).is_ok_and(|old| old == bytes);
                if same {
                    write_meta(&path, &Meta { updated: old_meta.updated, ..meta })?;
                    Ok(false)
                } else {
                    store(&url, &bytes, meta)?;
                    Ok(true)
                }
            }
        });
        let (event, changed) = with_states(|s| {
            s.checking.remove(&url);
            s.checked.insert(url.clone());
            match result {
                Ok(true) => (Some(Event::Updated(url.clone())), true),
                Ok(false) => (None, false),
                Err(e) => {
                    // Se sigue usando la copia guardada; el error se ve en la lista.
                    s.failed.insert(url.clone(), e);
                    (None, false)
                }
            }
        });
        finish(event, changed);
    });
}

enum Response {
    Body(Vec<u8>, Meta),
    NotModified,
}

/// Descarga `url`. Con `known`, la petición es condicional (`If-None-Match`,
/// `If-Modified-Since`) y el servidor puede responder que no hay cambios.
fn fetch(url: &str, known: Option<&Meta>) -> Result<Response, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(format!("XMLHawk/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut req = agent.get(url);
    if let Some(m) = known {
        if let Some(e) = &m.etag {
            req = req.header("If-None-Match", e);
        }
        if let Some(l) = &m.last_modified {
            req = req.header("If-Modified-Since", l);
        }
    }
    let mut resp = req.call().map_err(|e| e.to_string())?;
    if resp.status().as_u16() == 304 {
        return Ok(Response::NotModified);
    }
    let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let t = now();
    let meta = Meta { url: url.to_string(), updated: t, checked: t, etag: header("etag"), last_modified: header("last-modified") };
    let bytes = resp.body_mut().with_config().limit(MAX_BYTES).read_to_vec().map_err(|e| e.to_string())?;
    Ok(Response::Body(bytes, meta))
}

/// Guarda el esquema y sus datos en la caché.
fn store(url: &str, bytes: &[u8], meta: Meta) -> Result<(), String> {
    let path = cache_path(url).ok_or_else(|| "no cache folder".to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    write_meta(&path, &meta)
}

fn meta_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".meta");
    PathBuf::from(p)
}

/// Datos guardados de un esquema; si no hay (cachés antiguas), la fecha del archivo.
fn read_meta(path: &Path, url: &str) -> Meta {
    match std::fs::read_to_string(meta_path(path)) {
        Ok(t) => Meta::parse(&t),
        Err(_) => {
            let mtime = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Meta { url: url.to_string(), updated: mtime, checked: 0, etag: None, last_modified: None }
        }
    }
}

fn write_meta(path: &Path, meta: &Meta) -> Result<(), String> {
    std::fs::write(meta_path(path), meta.to_text()).map_err(|e| e.to_string())
}

/// Datos de `url` si está en la caché.
pub fn meta(url: &str) -> Option<Meta> {
    let path = cache_path(url)?;
    path.exists().then(|| read_meta(&path, url))
}

/// Todos los esquemas de la caché, ordenados por dirección.
pub fn entries() -> Vec<Entry> {
    let Some(dir) = cache_dir() else { return Vec::new() };
    let mut out = Vec::new();
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "meta") {
                let Ok(text) = std::fs::read_to_string(&p) else { continue };
                let meta = Meta::parse(&text);
                let file = p.with_extension("");
                let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
                out.push(Entry { meta, path: file, size, checking: false, error: None });
            }
        }
    }
    with_states(|s| {
        for e in &mut out {
            e.checking = s.checking.contains(&e.meta.url);
            e.error = s.failed.get(&e.meta.url).cloned();
        }
    });
    out.sort_by(|a, b| a.meta.url.cmp(&b.meta.url));
    out
}

/// ¿Se está comprobando algún esquema?
pub fn checking() -> bool {
    with_states(|s| !s.checking.is_empty())
}

/// Carpeta de la caché de esquemas descargados.
pub fn cache_dir() -> Option<PathBuf> {
    CACHE_DIR.get_or_init(|| eframe::storage_dir("xmlhawk").map(|d| d.join("schemas"))).clone()
}

/// Dónde se guarda `url` en la caché. Se imita la estructura de la dirección
/// (`servidor/ruta/archivo.xsd`) para que, al abrir un esquema descargado, sus
/// inclusiones relativas también se encuentren en la caché.
pub fn cache_path(url: &str) -> Option<PathBuf> {
    let mut path = cache_dir()?;
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let (rest, query) = match rest.split_once(['?', '#']) {
        Some((r, q)) => (r, Some(q)),
        None => (rest, None),
    };
    let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..").collect();
    for (i, seg) in segments.iter().enumerate() {
        let mut name = sanitize(seg);
        if i + 1 == segments.len() {
            if let Some(q) = query {
                name = format!("{name}-{:016x}", fnv(q));
            }
            if i == 0 {
                // Solo el servidor: sin archivo.
                path.push(name);
                name = "index.xsd".into();
            }
        }
        path.push(name);
    }
    Some(path)
}

fn sanitize(s: &str) -> String {
    let s = s.replace("%20", " ");
    let out: String = s.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') { '_' } else { c }).collect();
    let out = out.trim_end_matches(['.', ' ']).to_string();
    if out.is_empty() { "_".into() } else { out }
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

/// Vacía la caché de esquemas descargados.
pub fn clear_cache() -> std::io::Result<()> {
    with_states(|s| {
        s.failed.clear();
        s.checked.clear();
    });
    match cache_dir() {
        Some(d) if d.exists() => std::fs::remove_dir_all(d),
        _ => Ok(()),
    }
}

/// Resuelve `loc` respecto a la dirección `base` (`http://…/dir/a.xsd`).
pub fn join(base: &str, loc: &str) -> String {
    let loc = loc.trim();
    if is_remote(loc) {
        return loc.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("http", base));
    let (host, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let path = path.split(['?', '#']).next().unwrap_or("/").to_string();
    let joined = if let Some(rest) = loc.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    } else if loc.starts_with('/') {
        loc.to_string()
    } else {
        let dir = &path[..path.rfind('/').map(|i| i + 1).unwrap_or(0)];
        format!("{dir}{loc}")
    };
    // Normalizar «.» y «..».
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let mut p = parts.join("/");
    if !p.starts_with('/') {
        p.insert(0, '/');
    }
    format!("{scheme}://{host}{p}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_relative_locations() {
        let b = "https://example.org/schemas/v1/main.xsd";
        assert_eq!(join(b, "types.xsd"), "https://example.org/schemas/v1/types.xsd");
        assert_eq!(join(b, "./sub/a.xsd"), "https://example.org/schemas/v1/sub/a.xsd");
        assert_eq!(join(b, "../common/c.xsd"), "https://example.org/schemas/common/c.xsd");
        assert_eq!(join(b, "/root.xsd"), "https://example.org/root.xsd");
        assert_eq!(join(b, "http://other.org/x.xsd"), "http://other.org/x.xsd");
        assert_eq!(join(b, "//cdn.org/x.xsd"), "https://cdn.org/x.xsd");
    }

    #[test]
    fn cache_paths_mirror_urls() {
        let Some(dir) = cache_dir() else { return };
        let p = cache_path("https://example.org/schemas/v1/main.xsd").unwrap();
        assert_eq!(p, dir.join("example.org").join("schemas").join("v1").join("main.xsd"));
        let q = cache_path("http://example.org:8080/get?id=7").unwrap();
        assert!(q.starts_with(dir.join("example.org_8080")), "{q:?}");
        assert_ne!(q, cache_path("http://example.org:8080/get?id=8").unwrap());
        // Las inclusiones relativas del archivo en caché caen junto a él.
        let inc = cache_path(&join("https://example.org/schemas/v1/main.xsd", "types.xsd")).unwrap();
        assert_eq!(inc.parent(), p.parent());
    }

    #[test]
    fn meta_round_trip() {
        let m = Meta {
            url: "https://example.org/a b.xsd".into(),
            updated: 1_766_000_000,
            checked: 1_766_090_000,
            etag: Some("W/\"abc 1\"".into()),
            last_modified: Some("Wed, 21 Oct 2026 07:28:00 GMT".into()),
        };
        assert_eq!(Meta::parse(&m.to_text()), m);
        let bare = Meta { etag: None, last_modified: None, ..m.clone() };
        assert_eq!(Meta::parse(&bare.to_text()), bare);
    }
}
