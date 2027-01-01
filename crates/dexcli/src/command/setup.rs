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
    let footprint = Footprint {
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

/// A shortcut's window closes with the program: let what went wrong be read.
pub(crate) fn show_until_enter(error: &DexError) {
    println!("\nDexcord did not start: {error}\nPress Enter to close this window.");
    let mut line = String::new();
    if let Err(e) = std::io::stdin().read_line(&mut line) {
        tracing::warn!("Cannot wait for Enter: {e}");
    }
}
