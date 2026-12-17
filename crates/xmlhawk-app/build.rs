// Incrusta el icono y los datos del programa en el .exe de Windows.
fn main() {
    println!("cargo:rerun-if-changed=assets/xmlhawk.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        #[cfg(windows)]
        embed();
        #[cfg(not(windows))]
        embed_cross();
    }
}

#[cfg(windows)]
fn embed() {
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/xmlhawk.ico");
    res.set("FileDescription", "XMLHawk - editor XML grafico");
    res.set("ProductName", "XMLHawk");
    res.compile().expect("no se pudo incrustar el icono");
}

/// Compilación cruzada desde Linux con MinGW: se usa windres directamente.
#[cfg(not(windows))]
fn embed_cross() {
    use std::process::Command;
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = out.join("xmlhawk.rc");
    let ico = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/xmlhawk.ico");
    let version = env!("CARGO_PKG_VERSION");
    let v: Vec<&str> = version.split('.').collect();
    let comma = format!("{},{},{},0", v[0], v[1], v[2]);
    std::fs::write(
        &rc,
        format!(
            "1 ICON \"{}\"\n1 VERSIONINFO\nFILEVERSION {comma}\nPRODUCTVERSION {comma}\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040A04B0\"\n  BEGIN\n   VALUE \"FileDescription\", \"XMLHawk - editor XML grafico\"\n   VALUE \"ProductName\", \"XMLHawk\"\n   VALUE \"FileVersion\", \"{version}\"\n   VALUE \"ProductVersion\", \"{version}\"\n  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x040A, 1200\n END\nEND\n",
            ico.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    let obj = out.join("xmlhawk_res.o");
    let status = Command::new("x86_64-w64-mingw32-windres")
        .args(["-O", "coff", "-i"])
        .arg(&rc)
        .arg("-o")
        .arg(&obj)
        .status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
        _ => println!("cargo:warning=No se encontró windres: el .exe no llevará icono"),
    }
}
