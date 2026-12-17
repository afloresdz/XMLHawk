//! Idioma de los mensajes (español / inglés).
//!
//! El idioma es por hilo: la interfaz trabaja en su hilo principal, y así las
//! pruebas que corren en paralelo no se pisan entre sí.
//!
//! - [`l`] elige entre dos textos fijos.
//! - [`tr!`](crate::tr) elige entre dos cadenas de formato.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Lang {
    #[default]
    Es,
    En,
}

impl Lang {
    /// Nombre del idioma en su propio idioma.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Es => "Español",
            Lang::En => "English",
        }
    }

    /// Idioma a partir de una etiqueta como `es-ES` o `en_US.UTF-8`.
    pub fn from_tag(tag: &str) -> Lang {
        if tag.to_ascii_lowercase().starts_with("es") { Lang::Es } else { Lang::En }
    }
}

thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::Es) };
}

pub fn set_lang(lang: Lang) {
    LANG.with(|l| l.set(lang));
}

pub fn lang() -> Lang {
    LANG.with(|l| l.get())
}

pub fn is_es() -> bool {
    lang() == Lang::Es
}

/// Elige el texto según el idioma activo.
pub fn l<'a>(es: &'a str, en: &'a str) -> &'a str {
    if is_es() { es } else { en }
}

/// Entrecomilla un nombre: «x» en español, “x” en inglés.
pub fn q(s: &str) -> String {
    if is_es() { format!("«{s}»") } else { format!("“{s}”") }
}

/// Como `format!`, con una cadena de formato por idioma:
/// `tr!("Abierto {nombre}", "Opened {nombre}")`.
#[macro_export]
macro_rules! tr {
    ($es:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_es() { format!($es $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_language() {
        let n = 3;
        assert_eq!(tr!("{n} errores", "{n} errors"), "3 errores");
        set_lang(Lang::En);
        assert_eq!(tr!("{n} errores", "{n} errors"), "3 errors");
        assert_eq!(l("Abrir", "Open"), "Open");
        set_lang(Lang::Es);
        assert_eq!(Lang::from_tag("es_ES.UTF-8"), Lang::Es);
        assert_eq!(Lang::from_tag("en-GB"), Lang::En);
    }
}
