//! Embute no .exe do Windows o ícone do app e os dados que o Explorer mostra (nome e versão).
//! Nos outros sistemas não faz nada: lá o ícone vem do .desktop e do tema hicolor.

use std::env;
use std::path::Path;

const ICON: &str = "assets/icon/k86-config.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join(ICON);
    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon.to_str().expect("caminho do ícone em UTF-8"))
        .set("ProductName", "Configurador K86")
        .set("FileDescription", "Configurador K86")
        .set("OriginalFilename", "k86-config.exe")
        .set("InternalName", "k86-config");
    // FileVersion e ProductVersion ficam com a versão do Cargo.toml (a release ajusta antes de compilar).

    if let Err(e) = res.compile_for("k86-config") {
        // No Windows com MSVC (o CI das releases) o ícone é obrigatório. Compilando para Windows
        // em outro sistema (./package.sh --win), sem o compilador de recursos o .exe sai sem ícone.
        if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") && cfg!(windows) {
            panic!("não deu para embutir o ícone no .exe: {e}");
        }
        println!("cargo:warning=o .exe vai sair sem ícone ({e}); instale o mingw-w64 (windres) para embuti-lo");
    }
}
