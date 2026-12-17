// Build script for dexside - links with dwmapi.def for export forwarding.

use std::env;
use std::path::PathBuf;

fn main() {
    let _out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let def_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("dwmapi.def");

    // Tell cargo to link with the .def file for export forwarding
    println!("cargo:rustc-link-arg=/DEF:{}", def_path.display());
    println!("cargo:rerun-if-changed=dwmapi.def");
}
