// En Windows, sin ventana de consola en las versiones de distribución.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod grid_view;
mod helpers;
mod highlight;
mod outline;
mod remote;
mod samples;
mod schema_view;
mod tab;
mod text_layout;
mod text_view;
mod theme;
mod validation;

use eframe::egui;
use std::path::PathBuf;

/// Icono de la ventana y de la barra de tareas (el mismo que lleva el .exe).
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/xmlhawk.png")).unwrap_or_default()
}

/// En Windows el programa no tiene consola: con `XMLHAWK_PROFILE` se engancha a
/// la de la ventana desde la que se lanzó, para que se vean las medidas.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // SAFETY: llamada a la API de Windows sin punteros; si falla (no hay
    // consola) no pasa nada.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    if std::env::var_os("XMLHAWK_PROFILE").is_some() {
        attach_console();
    }
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // XMLHAWK_RENDERER=glow fuerza OpenGL si el controlador gráfico da problemas.
    let forced = std::env::var("XMLHAWK_RENDERER").ok();
    let renderer = match forced.as_deref() {
        Some("glow") | Some("opengl") => eframe::Renderer::Glow,
        _ => eframe::Renderer::Wgpu,
    };
    match run(renderer, files.clone()) {
        // Sin Direct3D 12 ni Vulkan (máquinas virtuales, controladores antiguos),
        // se vuelve a intentar con OpenGL.
        Err(e) if renderer == eframe::Renderer::Wgpu && forced.is_none() => {
            eprintln!("XMLHawk: wgpu no disponible ({e}); se usa OpenGL.");
            run(eframe::Renderer::Glow, files)
        }
        r => r,
    }
}

fn run(renderer: eframe::Renderer, files: Vec<PathBuf>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("XMLHawk")
            .with_app_id("xmlhawk")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([820.0, 520.0])
            .with_icon(icon())
            .with_drag_and_drop(true),
        renderer,
        ..Default::default()
    };
    eframe::run_native("XMLHawk", options, Box::new(move |cc| Ok(Box::new(app::XmlHawkApp::new(cc, files)))))
}
