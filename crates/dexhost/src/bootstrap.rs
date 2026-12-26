//! Bootstrap initialization for Dexcord host (runs on separate thread).

use crate::settings;
use dexcore::{data_dir, DexResult};
use dexnative::ui::menu::{Menu, MenuAction, PluginRow};
use dexnative::ui::text::TextPainter;
use dexnative::ui::theme::{load_themes, Theme};
use dexnative::NativeLayer;
use dexplugin::loader::PluginLoader;
use std::path::PathBuf;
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
            settings: settings::rows(&loader, &manifest.name),
            name: manifest.name,
            description: manifest.description,
        })
        .collect::<Vec<_>>();

    let themes = load_themes(&data_dir().join("themes"));
    let chosen = data_dir().join("theme.txt");
    let name = std::fs::read_to_string(&chosen).unwrap_or_default();
    let selected = themes.iter().position(|t| t.name == name).unwrap_or(0);
    dexnative::overlay::set_theme(themes[selected].clone());
    let names = themes.iter().map(|t| t.name.clone()).collect();
    let accents = themes.iter().map(|t| t.accent).collect();
    let muted = data_dir().join("muted");
    let menu = Menu::new(rows)
        .with_themes(names, selected)
        .with_accents(accents)
        .with_sound(!muted.exists());

    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")?;
    let text = TextPainter::new(&font)?;
    install(&layer, menu, text, loader, themes, (chosen, muted))?;
    std::thread::spawn(crate::panels::follow);
    info!("Menu installed for Discord {}", layer.build.version);
    Ok(())
}

/// Install once the Discord window exists.
fn install(
    layer: &NativeLayer,
    menu: Menu,
    text: TextPainter,
    loader: Arc<PluginLoader>,
    themes: Vec<Theme>,
    (chosen, muted): (PathBuf, PathBuf),
) -> DexResult<()> {
    // The window appears a while after the process starts, or much later when
    // Discord starts minimised or in the tray.
    while !dexnative::overlay::has_window() {
        std::thread::sleep(Duration::from_millis(500));
    }
    dexnative::overlay::install(layer.build, menu, text, move |action| match action {
        MenuAction::SetEnabled { name, enabled } => {
            let saved = if *enabled {
                loader.enable(name)
            } else {
                loader.disable(name)
            };
            if let Err(e) = saved {
                warn!("Could not save the state of plugin '{name}': {e}");
            }
        }
        MenuAction::SetSetting { plugin, key, value } => {
            if let Err(e) = settings::save(&loader, plugin, key, value) {
                warn!("Could not save a setting of plugin '{plugin}': {e}");
            }
        }
        MenuAction::SetSound(on) => {
            // The file's presence is the setting.
            let saved = if *on {
                std::fs::remove_file(&muted)
            } else {
                std::fs::write(&muted, b"")
            };
            if let Err(e) = saved {
                warn!("Could not save the sound setting: {e}");
            }
        }
        MenuAction::SetTheme(index) => {
            if let Some(theme) = themes.get(*index) {
                dexnative::overlay::set_theme(theme.clone());
                if let Err(e) = std::fs::write(&chosen, &theme.name) {
                    warn!("Could not save the theme choice: {e}");
                }
            }
        }
    })
}
