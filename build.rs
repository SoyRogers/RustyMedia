fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("app.o");
    assert!(std::process::Command::new("windres")
        .args(["app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-arg={}", out.display());
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=rustymedia.ico");
}
