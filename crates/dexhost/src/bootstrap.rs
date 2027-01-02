//! Bootstrap initialization for Dexcord host (runs on separate thread).

use crate::{consent, details, preferences, settings};
use dexcore::{data_dir, DexResult};
use dexnative::ui::menu::{Menu, MenuAction, PluginRow};
use dexnative::ui::text::TextPainter;
use dexnative::ui::theme::{load_themes, Theme};
use dexnative::NativeLayer;
use dexplugin::loader::PluginLoader;
use dexplugin::record::changed_since_install;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tracing::{info, warn};

const ICON_FONT: &str = r"C:\Windows\Fonts\segmdl2.ttf";

/// The plugins as last read from their folders, which the watcher replaces.
type Current = Arc<Mutex<Arc<PluginLoader>>>;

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
    let loader = Arc::new(consent::read_plugins(&data)?);
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")?;
    // Measures the menu's lines apart from the painter that draws them.
    let ruler = TextPainter::new(&font)?;
    let listed = rows(&loader, &ruler);
    let current: Current = Arc::new(Mutex::new(loader));

    let themes = load_themes(&data_dir().join("themes"));
    let chosen = data_dir().join("theme.txt");
    let name = std::fs::read_to_string(&chosen).unwrap_or_default();
    let selected = themes.iter().position(|t| t.name == name).unwrap_or(0);
    dexnative::overlay::set_theme(themes[selected].clone());
    let names = themes.iter().map(|t| t.name.clone()).collect();
    let accents = themes.iter().map(|t| t.accent).collect();
    let versions = vec![
        ("Dexcord".to_string(), env!("CARGO_PKG_VERSION").to_string()),
        ("Discord".to_string(), layer.build.version.to_string()),
    ];
    let menu = Menu::new(listed)
        .with_themes(names, selected)
        .with_accents(accents)
        .with_preferences(preferences::read(), versions);

    let mut text = TextPainter::new(&font)?;
    // Without them the menu shows its words alone.
    match std::fs::read(ICON_FONT) {
        Ok(icons) => text = text.with_icons(&icons)?,
        Err(e) => warn!("The menu is drawn without icons: {e}"),
    }
    install(&layer, menu, text, current.clone(), themes, chosen)?;
    std::thread::spawn(crate::panels::follow);
    // Shows what is installed from now on, and asks about its permissions.
    let changed = move |loader: PluginLoader| {
        let loader = Arc::new(loader);
        *current.lock().unwrap_or_else(PoisonError::into_inner) = loader.clone();
        dexnative::overlay::update(rows(&loader, &ruler), consent::waiting(&loader));
    };
    std::thread::spawn(move || consent::follow(data, changed));
    info!("Menu installed for Discord {}", layer.build.version);
    Ok(())
}

/// Carry out what the user did in the menu about `plugin`. This runs on
/// Discord's UI thread, so it works with the plugins already read.
fn answer(
    current: &Current,
    plugin: &str,
    act: impl FnOnce(&PluginLoader) -> Result<(), Box<dyn std::error::Error>>,
) {
    let loader = current
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Err(e) = act(&loader) {
        warn!("Could not save what was chosen for plugin '{plugin}': {e}");
    }
}

/// The plugins as the menu lists them.
fn rows(loader: &PluginLoader, ruler: &TextPainter) -> Vec<PluginRow> {
    let data = data_dir();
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
                details: details::of(loader, &data, &manifest, ruler),
                // One that is not allowed can be asked about, whatever it asks.
                access: Some(access).filter(|access| locked || !access.asked.is_empty()),
                description: match loader.get_loaded(&manifest.name) {
                    _ if locked => "Off: not allowed yet, press to review".to_string(),
                    Some(plugin) if changed_since_install(&data, &plugin) => {
                        "Changed since it was installed".to_string()
                    }
                    _ => manifest.description,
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
    current: Current,
    themes: Vec<Theme>,
    chosen: PathBuf,
) -> DexResult<()> {
    // The window appears a while after the process starts, or much later when
    // Discord starts minimised or in the tray.
    while !dexnative::overlay::has_window() {
        std::thread::sleep(Duration::from_millis(500));
    }
    dexnative::overlay::install(layer.build, menu, text, move |action| {
        match action {
            MenuAction::Allow { plugin, granted } => answer(&current, plugin, |loader| {
                loader.get(plugin).ok_or("no such plugin")?;
                Ok(loader.allow(plugin, consent::grant(granted))?)
            }),
            MenuAction::Refuse { plugin } | MenuAction::Revoke { plugin } => {
                answer(&current, plugin, |loader| {
                    loader.revoke(plugin)?;
                    Ok(())
                })
            }
            MenuAction::SetPermission {
                plugin,
                permission,
                held,
            } => answer(&current, plugin, |loader| {
                Ok(consent::set_permission(loader, plugin, permission, *held)?)
            }),
            MenuAction::SetEnabled { name, enabled } => answer(&current, name, |loader| {
                if *enabled {
                    Ok(loader.enable(name)?)
                } else {
                    Ok(loader.disable(name)?)
                }
            }),
            MenuAction::SetSetting { plugin, key, value } => answer(&current, plugin, |loader| {
                Ok(settings::save(loader, plugin, key, value)?)
            }),
            MenuAction::SetPreference { key, on } => {
                return preferences::save(key, *on)
                    .inspect_err(|e| warn!("Could not save the setting '{key}': {e}"))
                    .is_ok();
            }
            MenuAction::SetTheme(index) => {
                if let Some(theme) = themes.get(*index) {
                    dexnative::overlay::set_theme(theme.clone());
                    if let Err(e) = std::fs::write(&chosen, &theme.name) {
                        warn!("Could not save the theme choice: {e}");
                    }
                }
            }
        }
        true
    })
}
