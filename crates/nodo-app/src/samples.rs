//! Documentos de ejemplo incluidos en el programa.

pub const CATALOGO_XML_NAME: &str = "catalogo.xml";
pub const CATALOGO_XSD_NAME: &str = "catalogo.xsd";

const CATALOGO_XML: &str = include_str!("../../../samples/catalogo.xml");
const CATALOGO_XSD: &str = include_str!("../../../samples/catalogo.xsd");

pub fn get(name: &str) -> Option<&'static str> {
    match name {
        CATALOGO_XML_NAME => Some(CATALOGO_XML),
        CATALOGO_XSD_NAME => Some(CATALOGO_XSD),
        _ => None,
    }
}
