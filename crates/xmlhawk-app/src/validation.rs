//! Carga de esquemas para validar y asignación de un esquema a un documento.

use xmlhawk_core::tr;
use crate::samples;
use crate::tab::decode;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use xmlhawk_core::doc::Document;
use xmlhawk_core::edit::{self, Patch};
use xmlhawk_core::validate::XSI_NS;
use xmlhawk_core::xsd::{IncludeKind, Schema};

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// Dónde está un esquema.
#[derive(Clone, Debug)]
pub enum Source {
    File(PathBuf),
    /// Uno de los ejemplos incluidos en el programa.
    Sample(String),
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::File(p) => p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            Source::Sample(n) => n.clone(),
        }
    }

    fn key(&self) -> String {
        match self {
            Source::File(p) => {
                let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                format!("archivo:{}", p.display())
            }
            Source::Sample(n) => format!("ejemplo:{n}"),
        }
    }
}

/// Resuelve la ubicación de un esquema (`schemaLocation`) respecto a `base`.
pub fn resolve_location(base: Option<&Source>, loc: &str) -> Result<Source, String> {
    let loc = loc.trim();
    let lower = loc.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Err(tr!("No se descargan esquemas de Internet: {loc}", "Schemas are not downloaded from the Internet: {loc}"));
    }
    let local = if let Some(rest) = loc.strip_prefix("file:///") {
        // file:///C:/dir/a.xsd en Windows, file:///home/a.xsd en Linux
        if rest.chars().nth(1) == Some(':') { rest.to_string() } else { format!("/{rest}") }
    } else if let Some(rest) = loc.strip_prefix("file://") {
        rest.to_string()
    } else {
        loc.to_string()
    };
    let local = local.replace("%20", " ");
    let p = Path::new(&local);
    if p.is_absolute() {
        return Ok(Source::File(p.to_path_buf()));
    }
    match base {
        Some(Source::File(b)) => Ok(Source::File(b.parent().unwrap_or(Path::new(".")).join(p))),
        Some(Source::Sample(_)) | None => {
            let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if samples::get(&name).is_some() {
                Ok(Source::Sample(name))
            } else if base.is_none() {
                Err(tr!("Guarda el documento para poder resolver la ruta relativa «{loc}»", "Save the document to resolve the relative path “{loc}”"))
            } else {
                Err(tr!("No se encuentra «{loc}»", "“{loc}” not found"))
            }
        }
    }
}

/// Esquemas cargados y combinados.
pub struct Loaded {
    /// Todos los componentes de todos los archivos.
    pub schema: Schema,
    /// Archivos cargados (para mostrar).
    pub files: Vec<String>,
    /// Inclusiones que no se pudieron cargar.
    pub warnings: Vec<String>,
}

impl Loaded {
    pub fn label(&self) -> String {
        match self.files.len() {
            0 => String::new(),
            1 => self.files[0].clone(),
            n => tr!("{} y {} más", "{} and {} more", self.files[0], n - 1),
        }
    }
}

/// Carga los esquemas indicados y, recursivamente, los que incluyen o importan.
/// `open_text` devuelve el texto de un archivo si está abierto en el editor
/// (así se valida contra la versión que se está editando, aunque no esté guardada).
pub fn load(roots: Vec<(Source, Option<String>)>, open_text: &dyn Fn(&Path) -> Option<String>) -> Result<Loaded, String> {
    let mut queue: Vec<(Source, Option<String>, bool)> = roots.into_iter().map(|(s, c)| (s, c, true)).collect();
    queue.reverse();
    let mut seen = HashSet::new();
    let mut merged: Option<Schema> = None;
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    while let Some((src, chameleon, is_root)) = queue.pop() {
        if !seen.insert(src.key()) {
            continue;
        }
        let text = match &src {
            Source::File(p) => match open_text(p) {
                Some(t) => t,
                None => match std::fs::read(p) {
                    Ok(bytes) => decode(&bytes).0,
                    Err(e) => {
                        let msg = tr!("No se puede leer el esquema {}: {e}", "Cannot read the schema {}: {e}", p.display());
                        if is_root {
                            return Err(msg);
                        }
                        warnings.push(msg);
                        continue;
                    }
                },
            },
            Source::Sample(n) => match samples::get(n) {
                Some(t) => t.to_string(),
                None => return Err(tr!("No se encuentra el esquema {n}", "Schema {n} not found")),
            },
        };
        let doc = Document::parse(&text).map_err(|e| {
            tr!("El esquema {} no está bien formado: {} (línea {}, columna {})", "The schema {} is not well-formed: {} (line {}, column {})",
                src.label(),
                e.message,
                e.pos.line,
                e.pos.col
            )
        })?;
        let Some(schema) = Schema::from_document_with(&doc, chameleon) else {
            return Err(tr!("{} no es un esquema XSD (su raíz no es xs:schema)", "{} is not an XSD schema (its root is not xs:schema)", src.label()));
        };
        for inc in &schema.includes {
            let Some(loc) = &inc.location else { continue };
            match resolve_location(Some(&src), loc) {
                Ok(s) => {
                    let cham = match inc.kind {
                        IncludeKind::Import => None,
                        _ => schema.target_ns.clone(),
                    };
                    queue.push((s, cham, false));
                }
                Err(w) => {
                    // El espacio de nombres xml: se acepta siempre, no hace falta su esquema.
                    if inc.namespace.as_deref() != Some(XML_NS) {
                        warnings.push(w);
                    }
                }
            }
        }
        files.push(src.label());
        match merged.as_mut() {
            Some(m) => m.merge(schema),
            None => merged = Some(schema),
        }
    }
    Ok(Loaded { schema: merged.unwrap_or_default(), files, warnings })
}

/// Ubicaciones de esquema que indica un documento en su elemento raíz.
pub fn schema_locations(doc: &Document) -> Vec<String> {
    let Some(root) = doc.root_element() else { return Vec::new() };
    let mut out = Vec::new();
    for a in &doc.node(root).attributes {
        if a.name.ns.as_deref() != Some(XSI_NS) {
            continue;
        }
        match a.name.local.as_str() {
            "noNamespaceSchemaLocation" => {
                if !a.value.trim().is_empty() {
                    out.push(a.value.trim().to_string());
                }
            }
            "schemaLocation" => {
                // Pares «espacio-de-nombres ubicación»
                for (i, tok) in a.value.split_whitespace().enumerate() {
                    if i % 2 == 1 {
                        out.push(tok.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Ruta de `to` relativa a la carpeta `from_dir`, con barras normales.
pub fn relative_path(from_dir: &Path, to: &Path) -> String {
    let from: Vec<Component> = from_dir.components().collect();
    let target: Vec<Component> = to.components().collect();
    let common = from.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let shares_root = common > 0 && matches!(from.first(), Some(c) if Some(c) == target.first());
    if !shares_root {
        return to.to_string_lossy().replace('\\', "/");
    }
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from.len() {
        parts.push("..".into());
    }
    for c in &target[common..] {
        parts.push(c.as_os_str().to_string_lossy().into_owned());
    }
    parts.join("/")
}

/// Parches que asignan un esquema al documento (atributo xsi en la raíz).
pub fn assign_patches(doc: &Document, location: &str) -> Vec<Patch> {
    let Some(root) = doc.root_element() else { return Vec::new() };
    let n = doc.node(root);
    let (attr_local, value) = match &n.name.ns {
        Some(ns) => ("schemaLocation", format!("{ns} {location}")),
        None => ("noNamespaceSchemaLocation", location.to_string()),
    };
    if let Some(i) = n.attributes.iter().position(|a| a.name.ns.as_deref() == Some(XSI_NS) && a.name.local == attr_local) {
        // `set_attribute_value` necesita el texto solo para saber las comillas;
        // aquí basta con reemplazar el rango del valor.
        let a = &n.attributes[i];
        return vec![Patch::new(a.value_range.clone(), edit::escape_attr(&value, '"').replace('\'', "&apos;"))];
    }
    let prefix = doc
        .in_scope_namespaces(root)
        .into_iter()
        .find(|(p, u)| p.is_some() && u == XSI_NS)
        .and_then(|(p, _)| p);
    // Se usa `add_attribute` solo para obtener la posición de inserción.
    let mut patch = edit::add_attribute(doc, root, "xsi", "");
    let mut text = String::new();
    if prefix.is_none() {
        text.push_str(&format!(" xmlns:xsi=\"{XSI_NS}\""));
    }
    let p = prefix.unwrap_or_else(|| "xsi".to_string());
    text.push_str(&format!(" {p}:{attr_local}=\"{}\"", edit::escape_attr(&value, '"')));
    patch.text = text;
    vec![patch]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(relative_path(Path::new("/a/b"), Path::new("/a/b/c.xsd")), "c.xsd");
        assert_eq!(relative_path(Path::new("/a/b"), Path::new("/a/x/c.xsd")), "../x/c.xsd");
    }

    #[test]
    fn assigns_schema_attribute() {
        let src = "<r a=\"1\"><x/></r>";
        let doc = Document::parse(src).unwrap();
        let mut s = src.to_string();
        edit::apply(&mut s, assign_patches(&doc, "esq.xsd"));
        assert_eq!(
            s,
            "<r a=\"1\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"esq.xsd\"><x/></r>"
        );
        let doc = Document::parse(&s).unwrap();
        assert_eq!(schema_locations(&doc), vec!["esq.xsd".to_string()]);
        let mut s2 = s.clone();
        edit::apply(&mut s2, assign_patches(&doc, "otro.xsd"));
        assert!(s2.contains("xsi:noNamespaceSchemaLocation=\"otro.xsd\"") && !s2.contains("esq.xsd"));

        let src = "<r xmlns=\"urn:r\"/>";
        let doc = Document::parse(src).unwrap();
        let mut s = src.to_string();
        edit::apply(&mut s, assign_patches(&doc, "r.xsd"));
        assert!(s.contains("xsi:schemaLocation=\"urn:r r.xsd\""), "{s}");
    }

    #[test]
    fn loads_sample_schema() {
        let l = load(vec![(Source::Sample("catalogo.xsd".into()), None)], &|_| None).unwrap();
        assert_eq!(l.files, vec!["catalogo.xsd".to_string()]);
        assert!(l.schema.find_element("catalogo").is_some());
    }

    #[test]
    fn loads_includes_from_disk() {
        let dir = std::env::temp_dir().join(format!("xmlhawk-prueba-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(
            dir.join("principal.xsd"),
            r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:t="urn:t" targetNamespace="urn:t">
                 <xs:include schemaLocation="sub/tipos.xsd"/>
                 <xs:element name="r" type="t:T"/></xs:schema>"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("sub/tipos.xsd"),
            r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:complexType name="T"/></xs:schema>"#,
        )
        .unwrap();
        let l = load(vec![(Source::File(dir.join("principal.xsd")), None)], &|_| None).unwrap();
        assert_eq!(l.files.len(), 2);
        // Inclusión «camaleón»: el tipo adopta el espacio de nombres del que incluye.
        assert_eq!(l.schema.complex_types[0].ns.as_deref(), Some("urn:t"));
        let doc = Document::parse(r#"<r xmlns="urn:t"/>"#).unwrap();
        assert!(xmlhawk_core::validate::validate(&doc, &l.schema).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
