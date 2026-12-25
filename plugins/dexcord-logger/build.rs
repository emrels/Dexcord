//! Build script for dexcord-logger - generates WIT bindings.

use std::path::PathBuf;

use wit_bindgen_core::WorldGenerator;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Tell cargo to re-run if any .wit files change
    println!("cargo:rerun-if-changed=wit/");
    println!("cargo:rerun-if-changed=wit/dexcord-logger.wit");
    println!("cargo:rerun-if-changed=wit/dexcord-plugin/dexcord-plugin.wit");

    let wit_dir = PathBuf::from("wit");
    let plugin_wit_dir = wit_dir.join("dexcord-plugin");

    // Create a resolver and parse the WIT files
    let mut resolve = wit_parser::Resolve::default();

    // Push the plugin package first (it's a dependency)
    let (_plugin_pkg_id, _files) = resolve.push_path(&plugin_wit_dir)?;

    // Push the main package
    let (main_pkg_id, _files) = resolve.push_path(&wit_dir)?;

    // Select the world to generate
    let world = resolve.select_world(&[main_pkg_id], Some("logger"))?;

    // Create the generator with options
    let mut opts = wit_bindgen_rust::Opts::default();
    // Generate all interfaces (including imports)
    opts.generate_all = true;
    let mut generator = opts.build();

    // Generate the bindings
    let mut files = Default::default();
    generator.generate(&mut resolve, world, &mut files)?;

    // Write the generated bindings to OUT_DIR
    let out_dir = std::env::var("OUT_DIR")?;
    let dst = PathBuf::from(out_dir).join("generated.rs");
    let (_name, contents) = files.iter().next().unwrap();
    std::fs::write(&dst, contents)?;

    Ok(())
}
