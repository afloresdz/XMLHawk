//! Núcleo de XMLHawk, un editor XML gráfico.
//!
//! - [`assist`]: ayudantes de entrada (elementos, atributos y valores permitidos).
//! - [`doc`]: modelo del documento con la posición de cada nodo en el texto.
//! - [`edit`]: ediciones expresadas como parches sobre el texto.
//! - [`format`]: formateo con sangría.
//! - [`xpath`]: evaluación de XPath 3.1.
//! - [`xsd`]: modelo de esquemas XSD y árbol del diagrama.
//! - [`validate`]: validación contra un esquema XSD.

pub mod assist;
pub mod doc;
pub mod edit;
pub mod format;
pub mod i18n;
pub mod validate;
pub mod xpath;
pub mod xsd;

pub use doc::{Document, NodeId, NodeKind, WellFormedError};
