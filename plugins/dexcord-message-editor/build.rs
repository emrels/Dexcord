//! Build script for dexcord-message-editor - generates WIT bindings.

use std::path::PathBuf;

use wit_bindgen_core::WorldGenerator;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=wit/");
    println!("cargo:rerun-if-changed=wit/dexcord-message-editor.wit");
    println!("cargo:rerun-if-changed=wit/dexcord-plugin/dexcord-plugin.wit");

    let wit_dir = PathBuf::from("wit");
    let plugin_wit_dir = wit_dir.join("dexcord-plugin");

    let mut resolve = wit_parser::Resolve::default();
    let (_plugin_pkg_id, _files) = resolve.push_path(&plugin_wit_dir)?;
    let (main_pkg_id, _files) = resolve.push_path(&wit_dir)?;
    let world = resolve.select_world(&[main_pkg_id], Some("message-editor"))?;

    let mut opts = wit_bindgen_rust::Opts::default();
    opts.generate_all = true;
    let mut generator = opts.build();

    let mut files = Default::default();
    generator.generate(&mut resolve, world, &mut files)?;

    let out_dir = std::env::var("OUT_DIR")?;
    let dst = PathBuf::from(out_dir).join("generated.rs");
    let (_name, contents) = files
        .iter()
        .next()
        .ok_or("generator produced no bindings")?;
    std::fs::write(&dst, contents)?;

    Ok(())
}
