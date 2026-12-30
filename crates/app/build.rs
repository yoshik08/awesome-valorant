//! What Windows reads from the exe itself: its icon and its version. The manifest comes with GPUI.

use std::fmt::Write;

fn main() {
    println!("cargo:rerun-if-changed=windows");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").expect("set by cargo");
    let mut four: Vec<u16> = version.split(['.', '-', '+']).filter_map(|n| n.parse().ok()).take(3).collect();
    four.resize(4, 0);
    let numbers = four.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let mut rc = String::from("#pragma code_page(65001)\n1 ICON \"windows/app.ico\"\n");
    _ = write!(rc, "1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904B0\"\n  BEGIN\n");
    for (k, v) in [
        ("FileDescription", "Awesome Valorant"),
        ("ProductName", "Awesome Valorant"),
        ("CompanyName", "yoshik08"),
        ("OriginalFilename", "awesome-valorant.exe"),
        ("LegalCopyright", "Not affiliated with Riot Games."),
        ("FileVersion", &version),
        ("ProductVersion", &version),
    ] {
        _ = writeln!(rc, "   VALUE \"{k}\", \"{v}\"");
    }
    rc.push_str("  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x409, 1200\n END\nEND\n");
    let file = std::path::Path::new(&std::env::var("OUT_DIR").expect("set by cargo")).join("app.rc");
    std::fs::write(&file, rc).expect("OUT_DIR can be written");
    let here = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
    embed_resource::compile(&file, embed_resource::ParamsIncludeDirs([here])).manifest_optional().expect("the resource compiler works");
}
