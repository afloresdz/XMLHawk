//! Esquemas de Internet (`http://` y `https://`): se descargan en segundo plano
//! y se guardan en una caché en disco, para no volver a pedirlos.
//!
//! La interfaz nunca espera a la red: [`get`] devuelve el texto si ya está en
//! la caché y, si no, empieza la descarga y responde [`Fetch::Pending`]. Cuando
//! una descarga termina sube [`generation`] y se pide repintar, para que quien
//! lo necesite vuelva a cargar el esquema.

use crate::tab::decode;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use xmlhawk_core::tr;

/// Tamaño máximo de un esquema descargado.
const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// Descargándose ahora.
    Pending,
    /// La descarga de esquemas está desactivada.
    Disabled,
    Failed(String),
}

enum State {
    Pending,
    /// Error tal como lo da la red (sin traducir: el idioma es de cada hilo).
    Failed(String),
}

/// Mensaje de error de una descarga, en el idioma de la interfaz.
pub fn failure_message(url: &str, error: &str) -> String {
    tr!("No se pudo descargar {url}: {error}", "Could not download {url}: {error}")
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static STATES: Mutex<Option<HashMap<String, State>>> = Mutex::new(None);
static CONTEXT: OnceLock<eframe::egui::Context> = OnceLock::new();
static CACHE_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
/// Descargas terminadas que aún no se han contado: (dirección, error sin traducir).
static FINISHED: Mutex<Vec<(String, Option<String>)>> = Mutex::new(Vec::new());

/// Descargas terminadas desde la última llamada (para avisar en los mensajes).
pub fn take_finished() -> Vec<(String, Option<String>)> {
    std::mem::take(&mut *FINISHED.lock().unwrap())
}

/// Prepara el módulo: contexto para repintar al terminar una descarga.
pub fn init(ctx: &eframe::egui::Context, enabled: bool) {
    let _ = CONTEXT.set(ctx.clone());
    set_enabled(enabled);
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if on {
        // Volver a intentar las que fallaron.
        if let Some(m) = STATES.lock().unwrap().as_mut() {
            m.retain(|_, s| !matches!(s, State::Failed(_)));
        }
    }
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Sube cada vez que termina una descarga (bien o mal).
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// ¿Hay descargas en curso?
pub fn pending() -> bool {
    STATES.lock().unwrap().as_ref().is_some_and(|m| m.values().any(|s| matches!(s, State::Pending)))
}

pub fn is_remote(loc: &str) -> bool {
    let l = loc.trim().to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// Texto del esquema de `url`: de la caché o, si no está, empieza a descargarlo.
pub fn get(url: &str) -> Result<String, Fetch> {
    if let Some(path) = cache_path(url) {
        if let Ok(bytes) = std::fs::read(&path) {
            return Ok(decode(&bytes).0);
        }
    }
    let mut guard = STATES.lock().unwrap();
    let states = guard.get_or_insert_with(HashMap::new);
    match states.get(url) {
        Some(State::Pending) => return Err(Fetch::Pending),
        Some(State::Failed(e)) => return Err(Fetch::Failed(failure_message(url, e))),
        None => {}
    }
    if !is_enabled() {
        return Err(Fetch::Disabled);
    }
    states.insert(url.to_string(), State::Pending);
    let url = url.to_string();
    std::thread::spawn(move || {
        let result = download(&url).and_then(|bytes| {
            let path = cache_path(&url).ok_or_else(|| "no cache folder".to_string())?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, &bytes).map_err(|e| e.to_string())
        });
        {
            let mut guard = STATES.lock().unwrap();
            let states = guard.get_or_insert_with(HashMap::new);
            let error = match result {
                Ok(()) => {
                    states.remove(&url);
                    None
                }
                Err(e) => {
                    states.insert(url.clone(), State::Failed(e.clone()));
                    Some(e)
                }
            };
            FINISHED.lock().unwrap().push((url.clone(), error));
        }
        GENERATION.fetch_add(1, Ordering::Relaxed);
        if let Some(ctx) = CONTEXT.get() {
            ctx.request_repaint();
        }
    });
    Err(Fetch::Pending)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(format!("XMLHawk/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut().with_config().limit(MAX_BYTES).read_to_vec().map_err(|e| e.to_string())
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
    if let Some(m) = STATES.lock().unwrap().as_mut() {
        m.clear();
    }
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
}
