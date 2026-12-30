//! Bootstrap initialization for Dexcord host (runs on separate thread).

use crate::{consent, settings};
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

    let data = data_dir();
    let loader = consent::read_plugins(&data)?;
    let listed = rows(&loader);

    let themes = load_themes(&data_dir().join("themes"));
    let chosen = data_dir().join("theme.txt");
    let name = std::fs::read_to_string(&chosen).unwrap_or_default();
    let selected = themes.iter().position(|t| t.name == name).unwrap_or(0);
    dexnative::overlay::set_theme(themes[selected].clone());
    let names = themes.iter().map(|t| t.name.clone()).collect();
    let accents = themes.iter().map(|t| t.accent).collect();
    let menu = Menu::new(listed)
        .with_themes(names, selected)
        .with_accents(accents);

    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")?;
    let text = TextPainter::new(&font)?;
    install(&layer, menu, text, data.clone(), themes, chosen)?;
    std::thread::spawn(crate::panels::follow);
    // Shows what is installed from now on, and asks about its permissions.
    let changed = |loader: PluginLoader| {
        dexnative::overlay::update(rows(&loader), consent::waiting(&loader));
    };
    std::thread::spawn(move || consent::follow(data, Arc::new(changed)));
    info!("Menu installed for Discord {}", layer.build.version);
    Ok(())
}

/// Carry out what the user did in the menu about `plugin`. The folders are read
/// afresh: a plugin may have been installed since Discord started.
fn answer(
    data: &std::path::Path,
    plugin: &str,
    act: impl FnOnce(&PluginLoader) -> Result<(), Box<dyn std::error::Error>>,
) {
    let done = consent::read_plugins(data)
        .map_err(Into::into)
        .and_then(|loader| act(&loader));
    if let Err(e) = done {
        warn!("Could not save what was chosen for plugin '{plugin}': {e}");
    }
}

/// The plugins as the menu lists them.
fn rows(loader: &PluginLoader) -> Vec<PluginRow> {
    let mut manifests = loader.plugins();
    manifests.sort_by(|a, b| a.name.cmp(&b.name));
    (manifests.into_iter())
        .map(|manifest| {
            let locked = loader.accepted(&manifest.name).is_none();
            let access = consent::request(&manifest, loader.granted(&manifest.name).as_ref());
            PluginRow {
                enabled: loader.is_enabled(&manifest.name),
                locked,
                settings: settings::rows(loader, &manifest.name),
                access: Some(access).filter(|access| !access.asked.is_empty()),
                description: match locked {
                    true => "Off: not allowed yet, press to review".to_string(),
                    false => manifest.description,
                },
                name: manifest.name,
            }
        })
        .collect()
}

/// Install once the Discord window exists.
fn install(
    layer: &NativeLayer,
    menu: Menu,
    text: TextPainter,
    data: PathBuf,
    themes: Vec<Theme>,
    chosen: PathBuf,
) -> DexResult<()> {
    // The window appears a while after the process starts, or much later when
    // Discord starts minimised or in the tray.
    while !dexnative::overlay::has_window() {
        std::thread::sleep(Duration::from_millis(500));
    }
    dexnative::overlay::install(layer.build, menu, text, move |action| match action {
        MenuAction::Allow { plugin, granted } => answer(&data, plugin, |loader| {
            let manifest = loader.get(plugin).ok_or("no such plugin")?;
            Ok(loader.give(plugin, consent::grant(&manifest, granted))?)
        }),
        MenuAction::Refuse { plugin } | MenuAction::Revoke { plugin } => {
            answer(&data, plugin, |loader| {
                loader.revoke(plugin)?;
                Ok(())
            })
        }
        MenuAction::SetPermission {
            plugin,
            permission,
            held,
        } => answer(&data, plugin, |loader| {
            Ok(consent::set_permission(loader, plugin, permission, *held)?)
        }),
        MenuAction::SetEnabled { name, enabled } => answer(&data, name, |loader| {
            if *enabled {
                Ok(loader.enable(name)?)
            } else {
                Ok(loader.disable(name)?)
            }
        }),
        MenuAction::SetSetting { plugin, key, value } => answer(&data, plugin, |loader| {
            Ok(settings::save(loader, plugin, key, value)?)
        }),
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
