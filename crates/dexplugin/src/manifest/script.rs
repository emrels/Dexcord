//! What only a script plugin's manifest says: its file, its permissions and
//! its settings.

use super::{printable, PluginManifest};
use crate::api;
use crate::capability::Permission;
use crate::permission;
use crate::settings::validate_against_schema;
use dexcore::{DexError, DexResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// Most settings a script plugin may declare: they all have to fit on one page
/// of Dexcord's menu.
const MAX_SETTINGS: usize = 12;
/// Longest title and text default of a setting, in characters.
const MAX_TITLE: usize = 100;
const MAX_DEFAULT: usize = 1000;

/// What is read of a manifest before the rest of it is.
#[derive(Deserialize)]
pub(super) struct Written {
    #[serde(default)]
    name: String,
    main: Option<String>,
    api: Option<u32>,
}

impl Written {
    pub(super) fn check_api(&self) -> DexResult<()> {
        match self.main.as_ref().and_then(|_| api::refusal(self.api)) {
            Some(why) => {
                let name = printable(&self.name);
                Err(DexError::plugin(format!("Plugin '{name}': {why}")))
            }
            None => Ok(()),
        }
    }
}

/// The `[settings.<key>]` tables of a script plugin's manifest.
#[derive(Deserialize)]
pub(super) struct Declared {
    #[serde(default)]
    pub(super) settings: BTreeMap<String, DeclaredSetting>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DeclaredSetting {
    #[serde(rename = "type")]
    kind: SettingType,
    title: Option<String>,
    default: toml::Value,
}

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum SettingType {
    String,
    Number,
    Boolean,
}

impl PluginManifest {
    /// Check what a script plugin says of itself and set the capabilities its
    /// permissions need.
    pub(super) fn take_permissions(&mut self) -> DexResult<()> {
        let refuse = |why: String| {
            let name = self.name.escape_debug();
            Err(DexError::plugin(format!("Plugin '{name}': {why}")))
        };
        let Some(main) = &self.main else {
            if !self.held().is_empty() || !self.reasons.is_empty() {
                return refuse("permissions are for a plugin with `main`".to_string());
            }
            return Ok(());
        };
        // It is copied and read by this name: nothing outside the folder.
        let script = main.ends_with(".js") || main.ends_with(".ts");
        let named = crate::package::is_file_name(main);
        if Path::new(main).file_name() != Some(main.as_ref()) || !named || !script {
            return refuse("`main` is a .js or .ts file in the plugin's folder".to_string());
        }
        if !self.capabilities.is_empty() {
            return refuse("a plugin with `main` lists permissions, not capabilities".to_string());
        }
        // Deletions are told to those that read messages: alone, the right to
        // keep one could never be used. What is required cannot lean on what
        // may be refused.
        let held = self.held();
        let lacks_reading = |permissions: &[Permission]| {
            permission::allows(permissions, Permission::MessagesKeep)
                && !permission::allows(permissions, Permission::MessagesRead)
        };
        if lacks_reading(&self.permissions) || lacks_reading(&held) {
            return refuse("\"messages.keep\" needs \"messages.read\" as well".to_string());
        }
        // Each optional one can be refused by itself: it shares nothing with
        // another that is asked for.
        for (at, optional) in self.optional_permissions.iter().enumerate() {
            let others = self.optional_permissions.iter().skip(at + 1);
            if let Some(other) =
                (self.permissions.iter().chain(others)).find(|other| other.overlaps(*optional))
            {
                return refuse(format!(
                    "the permissions \"{}\" and \"{}\" overlap, and one of them is optional",
                    optional.name(),
                    other.name()
                ));
            }
        }
        for permission in &held {
            if permission.capability().is_none() {
                return refuse(format!(
                    "the permission \"{}\" is not available yet",
                    permission.name()
                ));
            }
        }
        self.capabilities = held.iter().filter_map(|p| p.capability()).collect();
        Ok(())
    }

    /// Everything it may use while the user refuses nothing: what it requires
    /// and what it can do without.
    pub fn held(&self) -> Vec<Permission> {
        let mut held = self.permissions.clone();
        held.extend(&self.optional_permissions);
        held
    }

    /// The plugin as it runs once the user has refused `refused` of what it can
    /// do without. What it requires stays. An optional permission goes whole if
    /// any of it is refused.
    pub fn without(&self, refused: &[Permission]) -> Self {
        let mut manifest = self.clone();
        manifest
            .optional_permissions
            .retain(|optional| !refused.iter().any(|no| no.overlaps(*optional)));
        // Without reading there is nothing to keep.
        if !permission::allows(&manifest.held(), Permission::MessagesRead) {
            manifest
                .optional_permissions
                .retain(|optional| *optional != Permission::MessagesKeep);
        }
        if manifest.main.is_some() {
            let held = manifest.held();
            manifest
                .reasons
                .retain(|name, _| held.iter().any(|permission| permission.name() == name));
            manifest.capabilities = (manifest.held().iter())
                .filter_map(|permission| permission.capability())
                .collect();
        }
        manifest
    }

    /// Every permission a plugin asks for comes with its author's reason.
    pub(super) fn check_reasons(&self) -> DexResult<()> {
        let refuse = |why: String| {
            let name = self.name.escape_debug();
            Err(DexError::plugin(format!("Plugin '{name}': {why}")))
        };
        let held = self.held();
        if let Some(silent) = (held.iter()).find(|p| !self.reasons.contains_key(p.name())) {
            return refuse(format!(
                "[reasons] does not say why it needs \"{}\"",
                silent.name()
            ));
        }
        if let Some(unasked) = (self.reasons.keys())
            .find(|reason| !held.iter().any(|permission| permission.name() == *reason))
        {
            return refuse(format!(
                "[reasons] explains \"{}\", which is not asked for",
                unasked.escape_debug()
            ));
        }
        Ok(())
    }

    /// Keep a script plugin's settings as the schema and defaults everything
    /// else reads settings by.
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
        if self.main.is_none() {
            return refuse("[settings] tables are for a plugin with `main`".to_string());
        }
        if self.settings_schema.is_some() || self.default_settings.is_some() {
            return refuse("declare settings in [settings] tables only".to_string());
        }
        if settings.len() > MAX_SETTINGS {
            return refuse(format!("more than {MAX_SETTINGS} settings"));
        }
        let mut properties = Map::new();
        for (key, setting) in settings {
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            if key.is_empty() || !key.chars().all(plain) {
                return refuse(format!(
                    "the setting name \"{}\" may hold letters, digits, - and _",
                    key.escape_debug()
                ));
            }
            let title = setting.title.unwrap_or_else(|| key.clone());
            let default = serde_json::to_value(setting.default)?;
            let text = default.as_str().map_or(0, |text| text.chars().count());
            if title.chars().count() > MAX_TITLE || text > MAX_DEFAULT {
                return refuse(format!("the title or default of \"{key}\" is too long"));
            }
            let property = json!({ "type": setting.kind, "title": title, "default": default });
            if validate_against_schema(&property, &default).is_err() {
                return refuse(format!("the default of \"{key}\" is not of its type"));
            }
            properties.insert(key, property);
        }
        let schema = json!({ "type": "object", "properties": Value::Object(properties) });
        self.settings_schema = Some(schema);
        Ok(())
    }
}
