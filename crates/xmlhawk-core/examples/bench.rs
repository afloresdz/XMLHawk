//! Mide las operaciones del núcleo con catálogos grandes generados.
//!
//! ```text
//! cargo run --release -p xmlhawk-core --example bench [libros…]
//! ```
//! Por defecto: 5 000, 50 000 y 250 000 libros (≈ 1, 10 y 50 MB).

use std::time::Instant;
use xmlhawk_core::doc::Document;
use xmlhawk_core::infer::{infer_schema, InferOptions};
use xmlhawk_core::xsd::Schema;

const XSD: &str = include_str!("../../../samples/catalogo.xsd");
const XML: &str = include_str!("../../../samples/catalogo.xml");

/// Catálogo válido con `n` libros: el ejemplo con su primer libro repetido.
fn catalog(n: usize) -> String {
    let start = XML.find("  <libro ").unwrap();
    let end = XML[start..].find("</libro>\n").unwrap() + start + "</libro>\n".len();
    let book = &XML[start..end];
    let mut out = String::with_capacity(XML.len() + book.len() * n);
    out.push_str(&XML[..start]);
    for i in 0..n {
        let isbn = format!("978{:010}", i);
        out.push_str(&book.replacen("9788401234567", &isbn, 1));
    }
    // El resto del ejemplo (otros libros y la revista) tras los generados.
    out.push_str(&XML[end..]);
    out
}

/// Con `XMLHAWK_BENCH_ONLY=<texto>` solo se miden las operaciones cuyo nombre lo
/// contiene (para perfilar una sola).
fn time<T>(label: &str, f: impl FnOnce() -> T) -> Option<T> {
    if let Ok(only) = std::env::var("XMLHAWK_BENCH_ONLY") {
        if !label.contains(only.as_str()) && !label.starts_with("analizar") && !label.starts_with("roxmltree") && !label.starts_with("índice") {
            return None;
        }
    }
    let t = Instant::now();
    let r = f();
    println!("  {label:<34} {:>9.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    Some(r)
}

fn main() {
    let sizes: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let sizes = if sizes.is_empty() { vec![5_000, 50_000, 250_000] } else { sizes };
    let schema = Schema::from_document(&Document::parse(XSD).unwrap()).unwrap();
    for n in sizes {
        let text = catalog(n);
        println!("{n} libros · {:.1} MB", text.len() as f64 / 1e6);
        time("roxmltree solo", || roxmltree::Document::parse_with_options(&text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map(|d| d.descendants().count()).unwrap());
        time("índice de líneas", || xmlhawk_core::doc::LineIndex::new(&text).line_count());
        let doc = time("analizar (Document::parse)", || Document::parse(&text).unwrap()).unwrap();
        time("contar elementos", || doc.element_count());
        let issues = time("validar con el XSD", || xmlhawk_core::validate::validate(&doc, &schema));
        if let Some(issues) = issues {
            assert!(issues.is_empty(), "{:?}", issues.first().map(|i| &i.message));
        }
        time("XPath count(//libro)", || xmlhawk_core::xpath::evaluate(&doc, "count(//libro)").unwrap());
        time("XPath //libro[anio > 2018]/titulo", || xmlhawk_core::xpath::evaluate(&doc, "//libro[anio > 2018]/titulo").unwrap());
        let prepared = time("XPath: preparar documento", || xmlhawk_core::xpath::Prepared::new(&doc).unwrap());
        if let Some(mut p) = prepared {
            time("XPath (preparado) count(//libro)", || p.evaluate(&doc, "count(//libro)").unwrap());
            time("XPath (preparado) //libro[anio > 2018]/titulo", || p.evaluate(&doc, "//libro[anio > 2018]/titulo").unwrap());
        }
        if let Ok(extra) = std::env::var("XMLHAWK_BENCH_XPATH") {
            for e in extra.split(";;") {
                time(&format!("XPath {e}"), || xmlhawk_core::xpath::evaluate(&doc, e).unwrap());
            }
        }
        time("ayudantes: hijos de la raíz", || {
            let assist = xmlhawk_core::assist::Assist::new(&schema);
            let root = doc.root_element().unwrap();
            let decl = assist.decl_for_node(&doc, root).unwrap();
            let kids: Vec<(Option<&str>, &str)> =
                doc.element_children(root).map(|k| (doc.node(k).name.ns.as_deref(), doc.node(k).name.local.as_str())).collect();
            assist.children(&decl, &kids)
        });
        time("formatear (pretty_print)", || xmlhawk_core::format::pretty_print(&text, &doc, "  "));
        time("inferir XSD", || infer_schema(&[&doc], &InferOptions::default()).unwrap());
        println!();
    }
}
