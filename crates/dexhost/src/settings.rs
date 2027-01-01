//! Plugin settings as the menu shows them, and its changes written back.

use dexcore::{DexError, DexResult};
use dexnative::ui::settings_page::{Control, Setting, SettingValue};
use dexplugin::fields::{plain, FieldKind};
use dexplugin::loader::PluginLoader;
use serde_json::Value;

/// Most characters of a label or value the menu is given: it measures the whole
/// of them in every frame.
const SHOWN: usize = 100;

fn shown(text: String) -> String {
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => text[..end].to_string(),
        None => text,
    }
}

/// The controls of a plugin's settings page.
pub fn rows(loader: &PluginLoader, plugin: &str) -> Vec<Setting> {
    loader
        .setting_fields(plugin)
        .into_iter()
        .map(|field| Setting {
            key: field.key,
            label: shown(field.label),
            control: match field.kind {
                FieldKind::Toggle(on) => Control::Toggle(on),
                FieldKind::Choice { options, selected } => Control::Choice {
                    options: options.iter().map(plain).collect(),
                    selected,
                },
                FieldKind::Number { value, min, max } => Control::Number { value, min, max },
                FieldKind::List(entries) => Control::Fixed(match entries.len() {
                    1 => "1 entry".to_string(),
                    count => format!("{count} entries"),
                }),
                FieldKind::Fixed(value) => Control::Fixed(shown(value)),
            },
        })
        .collect()
}

/// Persist what the menu changed.
pub fn save(loader: &PluginLoader, plugin: &str, key: &str, value: &SettingValue) -> DexResult<()> {
    let value = match value {
        SettingValue::Toggle(on) => Value::Bool(*on),
        SettingValue::Number(number) => Value::from(*number),
        // The menu holds labels; the value itself comes from the schema.
        SettingValue::Choice(index) => loader
            .setting_fields(plugin)
            .into_iter()
            .find(|field| field.key == key)
            .and_then(|field| match field.kind {
                FieldKind::Choice { mut options, .. } if *index < options.len() => {
                    Some(options.swap_remove(*index))
                }
                _ => None,
            })
            .ok_or_else(|| DexError::plugin(format!("No such choice for setting '{key}'")))?,
    };
    loader.set_setting(plugin, key, value)
}
