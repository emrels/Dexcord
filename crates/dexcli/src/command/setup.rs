//! `setup` and `uninstall --all`.

use dexcli::{launch, persist_ca, remove_all as remove, set_up as prepare, start_menu};
use dexcli::{Footprint, UserRootStore};
use dexcore::{DexConfig, DexError, DexResult};
use std::path::{Path, PathBuf};

pub(crate) async fn set_up(config: &DexConfig) -> DexResult<()> {
    let mut proxy = config.proxy.clone();
    persist_ca(&mut proxy, &dexcore::data_dir());
    let program = std::env::current_exe()?;
    if !dexplugin::runtime::script_engine_path().is_file() {
        println!("Plugins also need the script engine: build it with dev/build-js.ps1.\n");
    }
    prepare(
        &proxy,
        &UserRootStore,
        start_menu().as_deref(),
        &program,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
    )
    .await
}

pub(crate) fn remove_all(discord_path: Option<PathBuf>, config: &DexConfig) -> DexResult<()> {
    let data_dir = dexcore::data_dir();
    // These are deleted whole: only ever Dexcord's own.
    if !is_dexcords(&data_dir) || !is_dexcords(&dexcore::config_dir()) {
        return Err(DexError::config(format!(
            "Not removing {}: it does not look like Dexcord's own folder",
            data_dir.display()
        )));
    }
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let discord = launch::resolve_phoenix_executable(
        discord_path.as_deref(),
        config.proxy.discord_path.as_deref(),
        local_app_data.as_deref(),
    );
    let mut proxy = config.proxy.clone();
    persist_ca(&mut proxy, &data_dir);
    let cert = proxy.ca_cert_path;
    let pem = cert.as_ref().map(|cert| cert.with_extension("pem"));
    let footprint = Footprint {
        ca_files: [cert, pem, proxy.ca_key_path]
            .into_iter()
            .flatten()
            .collect(),
        data_dir,
        config_dir: dexcore::config_dir(),
        start_menu: start_menu(),
        discord_dir: discord
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf)),
    };
    remove(
        &footprint,
        &UserRootStore,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
    )
    .map(|_| ())
}

/// Whether `folder` is directly in a folder of Dexcord's name.
fn is_dexcords(folder: &Path) -> bool {
    folder
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name.eq_ignore_ascii_case("Dexcord"))
}
