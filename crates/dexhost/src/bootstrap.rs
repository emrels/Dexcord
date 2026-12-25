//! Bootstrap initialization for Dexcord host (runs on separate thread).

use dexcore::{data_dir, DexError, DexResult};
use dexnative::ui::menu::{Menu, MenuAction, PluginRow};
use dexnative::ui::text::TextPainter;
use dexnative::NativeLayer;
use dexplugin::loader::PluginLoader;
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

/// Draw the management menu inside this Discord process. On a build that was
/// not verified nothing is patched and Discord runs unchanged.
pub fn initialize() -> DexResult<()> {
    info!("Starting Dexcord bootstrap");
    let discord_path = std::env::current_exe()?;
    let layer = match NativeLayer::initialize(&discord_path) {
        Ok(layer) => layer,
        Err(e) => {
            warn!("Native layer disabled: {e}. The proxy still works.");
            return Ok(());
        }
    };

    let loader = Arc::new(PluginLoader::new(
        data_dir().join("plugins"),
        data_dir().join("builtin-plugins"),
        false,
    )?);
    let mut manifests = loader.load_all()?;
    manifests.sort_by(|a, b| a.name.cmp(&b.name));
    let rows = manifests
        .into_iter()
        .map(|manifest| PluginRow {
            enabled: loader.is_enabled(&manifest.name),
            name: manifest.name,
            description: manifest.description,
        })
        .collect::<Vec<_>>();

    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")?;
    install(&layer, Menu::new(rows), TextPainter::new(&font)?, loader)?;
    info!("Menu installed for Discord {}", layer.build.version);
    Ok(())
}

/// Install once the Discord window exists.
fn install(
    layer: &NativeLayer,
    menu: Menu,
    text: TextPainter,
    loader: Arc<PluginLoader>,
) -> DexResult<()> {
    // The window appears a while after the process starts.
    for _ in 0..120 {
        if dexnative::overlay::has_window() {
            return dexnative::overlay::install(layer.build, menu, text, move |action| {
                let MenuAction::SetEnabled { name, enabled } = action;
                let saved = if *enabled {
                    loader.enable(name)
                } else {
                    loader.disable(name)
                };
                if let Err(e) = saved {
                    warn!("Could not save the state of plugin '{name}': {e}");
                }
            });
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(DexError::Injection {
        message: "Discord window never appeared".to_string(),
    })
}
