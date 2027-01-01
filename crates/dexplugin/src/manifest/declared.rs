//! The `[settings.<key>]` tables of a manifest, kept as the schema and defaults
//! everything else reads settings by.

use super::PluginManifest;
use crate::settings::validate_against_schema;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Most settings a plugin may declare: they all have to fit on one page of
/// Dexcord's menu.
const MAX_SETTINGS: usize = 12;
/// Longest title, option and text default of a setting, in characters, and
/// longest text in an entry of a list.
const MAX_TITLE: usize = 100;
const MAX_DEFAULT: usize = 1000;
/// Most options of a choice, fields of a list's entries and entries of a list.
const MAX_OPTIONS: usize = 25;
const MAX_FIELDS: usize = 8;
const MAX_ENTRIES: usize = 100;

#[derive(Deserialize)]
pub(super) struct Declared {
    #[serde(default)]
    pub(super) settings: BTreeMap<String, DeclaredSetting>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeclaredSetting {
    #[serde(rename = "type")]
    kind: Kind,
    title: Option<String>,
    default: Option<toml::Value>,
    /// What a `choice` is chosen from.
    options: Option<Vec<String>>,
    /// Bounds of a `number` or an `integer`.
    min: Option<toml::Value>,
    max: Option<toml::Value>,
    /// What each entry of a `list` holds, by name.
    fields: Option<BTreeMap<String, Scalar>>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    String,
    Number,
    Integer,
    Boolean,
    Choice,
    List,
}

/// What a field of a list's entry can be.
#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Scalar {
    String,
    Number,
    Boolean,
}

impl PluginManifest {
    /// Keep the declared settings as a schema.
    pub(super) fn declare_settings(
        &mut self,
        settings: BTreeMap<String, DeclaredSetting>,
    ) -> DexResult<()> {
        let refuse = |why: String| {
            let name = self.name.escape_debug();
            Err(DexError::plugin(format!("Plugin '{name}': {why}")))
        };
        if settings.is_empty() {
            return Ok(());
        }
        if self.settings_schema.is_some() || self.default_settings.is_some() {
            return refuse("declare settings in [settings] tables only".to_string());
        }
        if settings.len() > MAX_SETTINGS {
            return refuse(format!("more than {MAX_SETTINGS} settings"));
        }
        let mut properties = Map::new();
        for (key, setting) in settings {
            if !is_plain(&key) {
                return refuse(format!(
                    "the setting name \"{}\" may hold letters, digits, - and _",
                    key.escape_debug()
                ));
            }
            match property(&key, setting) {
                Ok(property) => properties.insert(key, property),
                Err(why) => return refuse(why),
            };
        }
        let schema = json!({ "type": "object", "properties": Value::Object(properties) });
        self.settings_schema = Some(schema);
        Ok(())
    }
}

fn is_plain(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    !name.is_empty() && name.chars().all(plain)
}

/// The schema of one setting, with its title and default.
fn property(key: &str, setting: DeclaredSetting) -> Result<Value, String> {
    let kind = setting.kind;
    let bounded = matches!(kind, Kind::Number | Kind::Integer);
    let stray = [
        ("options", setting.options.is_some() && kind != Kind::Choice),
        ("min", setting.min.is_some() && !bounded),
        ("max", setting.max.is_some() && !bounded),
        ("fields", setting.fields.is_some() && kind != Kind::List),
    ];
    if let Some((name, _)) = stray.iter().find(|(_, stray)| *stray) {
        return Err(format!(
            "\"{key}\" is of a type that takes no `{name}`: options are a choice's, \
             min and max a number's, fields a list's"
        ));
    }
    let mut property = match kind {
        Kind::String => json!({ "type": "string" }),
        Kind::Boolean => json!({ "type": "boolean" }),
        Kind::Number => bounds(key, "number", setting.min, setting.max)?,
        Kind::Integer => bounds(key, "integer", setting.min, setting.max)?,
        Kind::Choice => choice(key, setting.options)?,
        Kind::List => list(key, setting.fields)?,
    };
    let default = match (setting.default, kind) {
        (Some(default), _) => serde_json::to_value(default).map_err(|e| e.to_string())?,
        (None, Kind::List) => json!([]),
        (None, _) => return Err(format!("\"{key}\" has no default")),
    };
    let title = setting.title.unwrap_or_else(|| key.to_string());
    let text = default.as_str().map_or(0, |text| text.chars().count());
    if title.chars().count() > MAX_TITLE || text > MAX_DEFAULT {
        return Err(format!("the title or default of \"{key}\" is too long"));
    }
    if validate_against_schema(&property, &default).is_err() {
        return Err(format!("the default of \"{key}\" is not of its type"));
    }
    property["title"] = title.into();
    property["default"] = default;
    Ok(property)
}

fn bounds(
    key: &str,
    of: &str,
    min: Option<toml::Value>,
    max: Option<toml::Value>,
) -> Result<Value, String> {
    let mut property = json!({ "type": of });
    let fits = |bound: &toml::Value| match bound {
        toml::Value::Integer(_) => true,
        toml::Value::Float(bound) => of == "number" && bound.is_finite(),
        _ => false,
    };
    for (name, bound) in [("minimum", &min), ("maximum", &max)] {
        let Some(bound) = bound else {
            continue;
        };
        if !fits(bound) {
            return Err(format!("a bound of \"{key}\" is not of its type"));
        }
        property[name] = serde_json::to_value(bound).map_err(|e| e.to_string())?;
    }
    let (low, high) = (property["minimum"].as_f64(), property["maximum"].as_f64());
    if low.zip(high).is_some_and(|(low, high)| low > high) {
        return Err(format!("the min of \"{key}\" is over its max"));
    }
    Ok(property)
}

fn choice(key: &str, options: Option<Vec<String>>) -> Result<Value, String> {
    let options = options.unwrap_or_default();
    if options.is_empty() || options.len() > MAX_OPTIONS {
        return Err(format!("\"{key}\" takes 1 to {MAX_OPTIONS} options"));
    }
    for (at, option) in options.iter().enumerate() {
        let length = option.chars().count();
        if length == 0 || length > MAX_TITLE || options[..at].contains(option) {
            return Err(format!(
                "the options of \"{key}\" are different texts of 1 to {MAX_TITLE} characters"
            ));
        }
    }
    Ok(json!({ "type": "string", "enum": options }))
}

fn list(key: &str, fields: Option<BTreeMap<String, Scalar>>) -> Result<Value, String> {
    let fields = fields.unwrap_or_default();
    let named = fields.keys().all(|name| is_plain(name));
    if fields.is_empty() || fields.len() > MAX_FIELDS || !named {
        return Err(format!(
            "\"{key}\" takes 1 to {MAX_FIELDS} fields, named with letters, digits, - and _"
        ));
    }
    let names: Vec<&String> = fields.keys().collect();
    let mut properties = Map::new();
    for (name, of) in &fields {
        let mut field = json!({ "type": of });
        if matches!(of, Scalar::String) {
            field["maxLength"] = MAX_DEFAULT.into();
        }
        properties.insert(name.clone(), field);
    }
    Ok(json!({
        "type": "array",
        "maxItems": MAX_ENTRIES,
        "items": {
            "type": "object",
            "additionalProperties": false,
            "required": names,
            "properties": properties,
        },
    }))
}
