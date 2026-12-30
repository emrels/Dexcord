//! The order the user's plugins go in: the first is asked first, gets room in a
//! row first and wins where two set the same thing. It is kept beside the
//! grants, where no plugin can write it.

use crate::settings::replace_file;
use dexcore::DexResult;
use std::path::{Path, PathBuf};

const FILE: &str = "plugin-order.json";

/// The order of the plugins under one folder.
#[derive(Debug, Clone)]
pub struct Order {
    file: PathBuf,
}

impl Order {
    pub fn new(plugins_dir: &Path) -> Self {
        Self {
            file: plugins_dir.join(FILE),
        }
    }

    /// The names that have a place, first to last.
    pub fn read(&self) -> Vec<String> {
        let read = match std::fs::read_to_string(&self.file) {
            Ok(content) => serde_json::from_str(&content).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(e) => Err(e.to_string()),
        };
        read.unwrap_or_else(|e| {
            tracing::warn!(
                path = %self.file.display(),
                "Plugins go by name, the file of their order cannot be read: {e}"
            );
            Vec::new()
        })
    }

    pub fn write(&self, names: &[String]) -> DexResult<()> {
        replace_file(&self.file, &serde_json::to_string_pretty(names)?)?;
        Ok(())
    }

    /// Take away the place of `name`, in whatever case it is written: the
    /// plugin's folder is the same one to Windows.
    pub fn forget(&self, name: &str) -> DexResult<()> {
        let mut names = self.read();
        let had = names.len();
        names.retain(|placed| !placed.eq_ignore_ascii_case(name));
        match names.len() == had {
            true => Ok(()),
            false => self.write(&names),
        }
    }

    /// Put `items` in order; those without a place follow, by name.
    pub fn sort<T>(&self, items: &mut [T], name: impl Fn(&T) -> &str) {
        let names = self.read();
        items.sort_by_cached_key(|item| {
            let name = name(item);
            let place = names.iter().position(|placed| placed == name);
            (place.unwrap_or(usize::MAX), name.to_string())
        });
    }
}
