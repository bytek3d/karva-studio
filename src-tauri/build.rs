use std::path::PathBuf;
use std::process::Command;

fn main() {
    build_shell_dll();
    tauri_build::build()
}

/// Windows'ta Gezgin küçük resim DLL'i (crates/shell-ext) ayrı bir cargo çağrısıyla `shell` profilinde
/// (panic=unwind) derlenir ve exe'ye gömülür (`SHELL_DLL` ortam değişkeni ile include_bytes).
fn build_shell_dll() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().to_path_buf();
    for p in ["crates/shell-ext/src", "crates/shell-ext/Cargo.toml", "crates/mesh-core/src", "crates/mesh-core/Cargo.toml"] {
        println!("cargo:rerun-if-changed={}", root.join(p).display());
    }
    let target_dir = root.join("target").join("shell-build");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&root)
        .args(["build", "-p", "karva-shell", "--lib", "--profile", "shell", "--target-dir"])
        .arg(&target_dir);
    if let Ok(t) = std::env::var("TARGET") {
        cmd.args(["--target", &t]);
    }
    // dış derlemenin ayarları iç çağrıya sızmasın
    for (k, _) in std::env::vars() {
        if (k.starts_with("CARGO_") && k != "CARGO_HOME") || k == "RUSTFLAGS" || k == "RUSTC_WRAPPER" || k == "RUSTC_WORKSPACE_WRAPPER" {
            cmd.env_remove(k);
        }
    }
    let st = cmd.status().expect("shell DLL derlemesi başlatılamadı");
    assert!(st.success(), "shell DLL derlenemedi");
    let triple = std::env::var("TARGET").unwrap();
    let dll = target_dir.join(&triple).join("shell").join("karva_shell.dll");
    assert!(dll.exists(), "DLL bulunamadı: {}", dll.display());
    println!("cargo:rustc-env=SHELL_DLL={}", dll.display());
}
