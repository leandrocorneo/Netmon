use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets/netmon.rc");
    println!("cargo:rerun-if-changed=assets/netmon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let target = std::env::var("TARGET").unwrap_or_default();
    let key = format!(
        "CARGO_TARGET_{}_LINKER",
        target.to_uppercase().replace('-', "_")
    );
    println!("cargo:rerun-if-env-changed={key}");
    let linker = std::env::var(&key).unwrap_or_default();
    if !linker.contains("zigcc") {
        println!(
            "cargo:warning=icon and manifest not embedded: build with `cargo zigbuild --release --target x86_64-pc-windows-gnu` (see README.md)"
        );
        return;
    }
    let rc = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/netmon.rc");
    println!("cargo:rustc-link-arg-bins={}", rc.display());
}
