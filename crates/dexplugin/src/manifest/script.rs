//! What a manifest says of its script: the file and the permissions.

use super::{printable, PluginManifest};
use crate::api;
use crate::capability::Permission;
use crate::permission;
use dexcore::{DexError, DexResult};
use serde::Deserialize;
use std::path::Path;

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

impl PluginManifest {
    /// Check what a script plugin says of itself and set the capabilities its
    /// permissions need.
    pub(super) fn take_permissions(&mut self) -> DexResult<()> {
        let refuse = |why: String| {
            let name = self.name.escape_debug();
            Err(DexError::plugin(format!("Plugin '{name}': {why}")))
        };
        let main = &self.main;
        if main.is_empty() {
            return refuse(
                "it has no `main`: a plugin is a JavaScript or TypeScript file, compiled \
                 plugins are not supported"
                    .to_string(),
            );
        }
        // It is copied and read by this name: nothing outside the folder.
        let script = crate::package::is_script(main);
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
        let held = manifest.held();
        manifest
            .reasons
            .retain(|name, _| held.iter().any(|permission| permission.name() == name));
        manifest.capabilities = (held.iter())
            .filter_map(|permission| permission.capability())
            .collect();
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
}
