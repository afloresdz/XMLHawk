// En Windows, sin ventana de consola en las versiones de distribución.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod grid_view;
mod highlight;
mod outline;
mod samples;
mod schema_view;
mod tab;
mod text_view;
mod theme;
mod validation;

use eframe::egui;
use std::path::PathBuf;

/// Icono de la ventana: un pequeño árbol de nodos sobre fondo azul.
fn icon() -> egui::IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];
    let bg = [0x1f, 0x5a, 0xa6];
    let seg = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| -> f32 {
        let (abx, aby) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        let (dx, dy) = (p.0 - (a.0 + t * abx), p.1 - (a.1 + t * aby));
        (dx * dx + dy * dy).sqrt()
    };
    let nodes = [(18.0, 18.0), (46.0, 24.0), (46.0, 46.0)];
    let lines = [((18.0, 18.0), (18.0, 46.0)), ((18.0, 46.0), (46.0, 46.0)), ((18.0, 24.0), (46.0, 24.0))];
    for y in 0..S {
        for x in 0..S {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            // Cuadrado redondeado
            let r = 12.0;
            let qx = (p.0 - 32.0).abs() - (32.0 - r);
            let qy = (p.1 - 32.0).abs() - (32.0 - r);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - r;
            let inside = (0.5 - d).clamp(0.0, 1.0);
            let mut c = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
            let mut white: f32 = 0.0;
            for (a, b) in lines {
                white = white.max((2.5 - seg(p, a, b)).clamp(0.0, 1.0));
            }
            for n in nodes {
                let dist = ((p.0 - n.0).powi(2) + (p.1 - n.1).powi(2)).sqrt();
                white = white.max((7.0 - dist).clamp(0.0, 1.0));
            }
            for ch in &mut c {
                *ch = *ch * (1.0 - white) + 255.0 * white;
            }
            let i = (y * S + x) * 4;
            rgba[i] = c[0] as u8;
            rgba[i + 1] = c[1] as u8;
            rgba[i + 2] = c[2] as u8;
            rgba[i + 3] = (inside * 255.0) as u8;
        }
    }
    egui::IconData { rgba, width: S as u32, height: S as u32 }
}

fn main() -> eframe::Result {
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // XMLHAWK_RENDERER=glow fuerza OpenGL si el controlador gráfico da problemas.
    let renderer = match std::env::var("XMLHAWK_RENDERER").as_deref() {
        Ok("glow") | Ok("opengl") => eframe::Renderer::Glow,
        _ => eframe::Renderer::Wgpu,
    };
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
