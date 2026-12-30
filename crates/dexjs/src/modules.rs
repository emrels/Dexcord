//! What a plugin's `import` reaches: its own files, by a path from the file
//! that imports, and nothing else.

use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::{module::Declared, Ctx, Error, Module, Runtime};
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone)]
struct Files(Rc<BTreeMap<String, String>>);

/// Let the modules of `runtime` import `files`.
pub fn provide(runtime: &Runtime, files: BTreeMap<String, String>) {
    let files = Files(Rc::new(files));
    runtime.set_loader(files.clone(), files);
}

/// The path `name` comes to from the file `base`, if it stays in the folder.
fn from(base: &str, name: &str) -> Option<String> {
    if !name.starts_with("./") && !name.starts_with("../") {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in name.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

impl Resolver for Files {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        let found = from(base, name).filter(|path| self.0.contains_key(path));
        found.ok_or_else(|| {
            Error::new_resolving_message(
                base,
                name,
                "only the plugin's own files can be imported, by a path such as ./name.ts",
            )
        })
    }
}

impl Loader for Files {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        match self.0.get(name) {
            Some(source) => Module::declare(ctx.clone(), name, source.as_str()),
            None => Err(Error::new_loading(name)),
        }
    }
}
