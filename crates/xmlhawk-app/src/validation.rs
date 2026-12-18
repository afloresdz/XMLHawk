//! Carga de esquemas para validar y asignación de un esquema a un documento.

use xmlhawk_core::tr;
use crate::remote;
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
    /// Una dirección `http://` o `https://` (se descarga y se guarda en caché).
    Remote(String),
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::File(p) => p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            Source::Sample(n) => n.clone(),
            Source::Remote(u) => {
                let path = u.split(['?', '#']).next().unwrap_or(u);
                path.trim_end_matches('/').rsplit('/').next().unwrap_or(u).to_string()
            }
        }
    }

    fn key(&self) -> String {
        match self {
            Source::File(p) => {
                let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                format!("archivo:{}", p.display())
            }
            Source::Sample(n) => format!("ejemplo:{n}"),
            Source::Remote(u) => format!("url:{u}"),
        }
    }
}

/// Resuelve la ubicación de un esquema (`schemaLocation`) respecto a `base`.
pub fn resolve_location(base: Option<&Source>, loc: &str) -> Result<Source, String> {
    let loc = loc.trim();
    if remote::is_remote(loc) {
        return Ok(Source::Remote(loc.to_string()));
    }
    if let Some(Source::Remote(b)) = base {
        // Relativa a un esquema descargado: otra dirección del mismo servidor.
        return Ok(Source::Remote(remote::join(b, loc)));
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
        Some(Source::Remote(_)) => unreachable!(),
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
    let parts = load_parts(roots.into_iter().map(|(s, c)| (s, c, None)).collect(), open_text, false)?;
    Ok(parts.merged())
}

/// Un archivo de esquema cargado, sin combinar con los demás.
pub struct Part {
    pub source: Source,
    /// Cómo se llegó a él (`None` en los archivos de partida).
    pub kind: Option<IncludeKind>,
    /// Sus componentes llevan `src` = posición en la lista + 1.
    pub schema: Schema,
}

/// Archivos de esquema cargados por separado, en el orden en que se cargaron.
pub struct Parts {
    pub parts: Vec<Part>,
    /// Inclusiones que no se pudieron cargar.
    pub warnings: Vec<String>,
}

impl Parts {
    /// Todos los componentes en un solo esquema.
    pub fn merged(self) -> Loaded {
        let mut merged: Option<Schema> = None;
        let mut files = Vec::new();
        for p in self.parts {
            files.push(p.source.label());
            match merged.as_mut() {
                Some(m) => m.merge(p.schema),
                None => merged = Some(p.schema),
            }
        }
        Loaded { schema: merged.unwrap_or_default(), files, warnings: self.warnings }
    }
}

/// Como [`load`], pero devuelve cada archivo por separado. Cada raíz lleva
/// cómo se llegó a ella: `None` si es un esquema de partida, o el
/// `xs:include`/`xs:import` de un documento (entonces, si falta, es un aviso
/// y no un error). Con `lenient`, un
/// archivo que no se puede leer o no es un esquema se anota como aviso y se
/// sigue con los demás (para mostrar lo que sí se pudo cargar).
pub fn load_parts(
    roots: Vec<(Source, Option<String>, Option<IncludeKind>)>,
    open_text: &dyn Fn(&Path) -> Option<String>,
    lenient: bool,
) -> Result<Parts, String> {
    let mut queue: Vec<(Source, Option<String>, Option<IncludeKind>, bool)> =
        roots.into_iter().map(|(s, c, k)| (s, c, k, k.is_none())).collect();
    queue.reverse();
    let mut seen = HashSet::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut warnings = Vec::new();
    while let Some((src, chameleon, kind, is_root)) = queue.pop() {
        if !seen.insert(src.key()) {
            continue;
        }
        let index = u16::try_from(parts.len() + 1).unwrap_or(u16::MAX);
        let schema = match read_schema(&src, chameleon, index, open_text) {
            Ok(s) => s,
            // Al validar, un archivo incluido que no existe es un aviso, pero uno
            // mal formado o que no es un esquema es un error.
            Err((unreadable, msg)) if lenient || (unreadable && !is_root) => {
                warnings.push(msg);
                continue;
            }
            Err((_, msg)) => return Err(msg),
        };
        for inc in &schema.includes {
            let Some(loc) = &inc.location else { continue };
            match resolve_location(Some(&src), loc) {
                Ok(s) => {
                    let cham = match inc.kind {
                        IncludeKind::Import => None,
                        _ => schema.target_ns.clone(),
                    };
                    queue.push((s, cham, Some(inc.kind), false));
                }
                Err(w) => {
                    // El espacio de nombres xml: se acepta siempre, no hace falta su esquema.
                    if inc.namespace.as_deref() != Some(XML_NS) {
                        warnings.push(w);
                    }
                }
            }
        }
        parts.push(Part { source: src, kind, schema });
    }
    Ok(Parts { parts, warnings })
}

/// Lee y analiza un archivo de esquema; sus componentes llevan `src` = `index`.
/// El error indica si el archivo no se pudo leer (`true`) o no es válido.
fn read_schema(
    src: &Source,
    chameleon: Option<String>,
    index: u16,
    open_text: &dyn Fn(&Path) -> Option<String>,
) -> Result<Schema, (bool, String)> {
    let text = match src {
        Source::File(p) => match open_text(p) {
            Some(t) => t,
            None => match std::fs::read(p) {
                Ok(bytes) => decode(&bytes).0,
                Err(e) => return Err((true, tr!("No se puede leer el esquema {}: {e}", "Cannot read the schema {}: {e}", p.display()))),
            },
        },
        Source::Sample(n) => match samples::get(n) {
            Some(t) => t.to_string(),
            None => return Err((true, tr!("No se encuentra el esquema {n}", "Schema {n} not found"))),
        },
        Source::Remote(u) => match remote::get(u) {
            Ok(t) => t,
            Err(remote::Fetch::Pending) => return Err((true, tr!("Descargando el esquema {u}…", "Downloading the schema {u}…"))),
            Err(remote::Fetch::Disabled) => {
                return Err((
                    true,
                    tr!(
                        "No se descargan esquemas de Internet ({u}). Actívalo en XML → Descargar esquemas de Internet.",
                        "Schemas are not downloaded from the Internet ({u}). Turn it on in XML → Download schemas from the Internet."
                    ),
                ))
            }
            Err(remote::Fetch::Failed(m)) => return Err((true, m)),
        },
    };
    let doc = Document::parse(&text).map_err(|e| {
        (false, tr!("El esquema {} no está bien formado: {} (línea {}, columna {})", "The schema {} is not well-formed: {} (line {}, column {})",
            src.label(),
            e.message,
            e.pos.line,
            e.pos.col
        ))
    })?;
    Schema::from_document_src(&doc, chameleon, index)
        .ok_or_else(|| (false, tr!("{} no es un esquema XSD (su raíz no es xs:schema)", "{} is not an XSD schema (its root is not xs:schema)", src.label())))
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

    /// Los incluidos de un XSD por separado (para el diagrama): cada uno con su
    /// `src`, y los que faltan como aviso.
    #[test]
    fn loads_included_parts() {
        let dir = std::env::temp_dir().join(format!("xmlhawk-partes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("a.xsd"),
            r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:include schemaLocation="b.xsd"/>
                 <xs:complexType name="A"><xs:sequence><xs:element name="x" type="xs:string"/></xs:sequence></xs:complexType></xs:schema>"#,
        )
        .unwrap();
        std::fs::write(dir.join("b.xsd"), r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:simpleType name="B"><xs:restriction base="xs:string"/></xs:simpleType></xs:schema>"#).unwrap();
        std::fs::write(dir.join("roto.xsd"), "<xs:schema").unwrap();
        let roots = |names: &[&str]| -> Vec<(Source, Option<String>, Option<IncludeKind>)> {
            names.iter().map(|n| (Source::File(dir.join(n)), None, Some(IncludeKind::Include))).collect()
        };
        let p = load_parts(roots(&["a.xsd", "falta.xsd"]), &|_| None, true).unwrap();
        assert_eq!(p.parts.iter().map(|p| p.source.label()).collect::<Vec<_>>(), ["a.xsd", "b.xsd"]);
        assert_eq!(p.parts[0].schema.complex_types[0].src, 1);
        assert_eq!(p.parts[1].schema.simple_types[0].src, 2);
        assert_eq!(p.parts[1].kind, Some(IncludeKind::Include));
        assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
        // Al validar: falta un incluido → aviso; uno mal formado → error.
        assert!(load_parts(roots(&["a.xsd", "falta.xsd"]), &|_| None, false).is_ok());
        assert!(load_parts(roots(&["roto.xsd"]), &|_| None, false).is_err());
        assert!(load_parts(roots(&["roto.xsd"]), &|_| None, true).is_ok());
        // Un esquema de partida que falta sigue siendo un error.
        assert!(load(vec![(Source::File(dir.join("falta.xsd")), None)], &|_| None).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
