fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=codex-monitor.ico");
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("app.manifest");
    let target = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target == "msvc" {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    } else if target == "gnu" {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let rc = out.join("manifest.rc");
        let obj = out.join("manifest.o");
        let icon = manifest.with_file_name("codex-monitor.ico");
        std::fs::write(&rc, format!("1 24 \"{}\"\n101 ICON \"{}\"\n",
            manifest.display().to_string().replace('\\', "/"),
            icon.display().to_string().replace('\\', "/"))).unwrap();
        assert!(std::process::Command::new("windres").arg("-i").arg(&rc).arg("-o").arg(&obj)
            .arg("-O").arg("coff").status().expect("windres is required for GNU Windows builds").success());
        println!("cargo:rustc-link-arg={}", obj.display());
    }
}
