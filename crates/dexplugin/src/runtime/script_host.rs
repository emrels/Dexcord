//! Running a script plugin: the engine component, its two imports and loading
//! the plugin's file.

use super::log::{log_line, now_millis, truncate_message};
use super::{PluginState, SCRIPT_ENGINE_FILE, SCRIPT_ENGINE_VARIABLE};
use crate::script::Effect;
use dexcore::{DexError, DexResult};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use wasmtime::component::{Component, Linker};
use wasmtime::{Engine, Store, StoreContextMut};

/// Extra fuel for loading a script's file. It is not measured by the file's
/// size: what QuickJS takes to parse one grows faster than that. A file that
/// loops uses it all up in about half a second.
const LOAD_FUEL: u64 = 5_000_000_000;

/// Where the engine is looked for: what [`SCRIPT_ENGINE_VARIABLE`] names, or
/// beside the running program.
pub fn script_engine_path() -> PathBuf {
    std::env::var_os(SCRIPT_ENGINE_VARIABLE)
        .map(PathBuf::from)
        .or_else(|| {
            let beside = std::env::current_exe().ok()?;
            Some(beside.with_file_name(SCRIPT_ENGINE_FILE))
        })
        .unwrap_or_else(|| PathBuf::from(SCRIPT_ENGINE_FILE))
}

/// Most lines of a script's log kept for its author.
const MAX_KEPT_LINES: usize = 20;

/// The compiled script engine, the same for every script plugin.
pub(super) fn engine_component(engine: &Engine) -> DexResult<Component> {
    static COMPILED: OnceLock<Component> = OnceLock::new();
    if let Some(component) = COMPILED.get() {
        return Ok(component.clone());
    }
    let path = script_engine_path();
    let component = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| Component::new(engine, bytes).map_err(|e| format!("{e:#}")))
        .map_err(|why| {
            DexError::plugin(format!(
                "Script plugins cannot run, no engine at {}: {why}",
                path.display()
            ))
        })?;
    Ok(COMPILED.get_or_init(|| component).clone())
}

/// What the script engine imports. It is the same for every script: what a
/// plugin may do is decided for each request.
pub(super) fn linker(engine: &Engine) -> DexResult<Linker<PluginState>> {
    let mut linker = Linker::new(engine);
    let failed = |e| DexError::plugin(format!("Failed to define the script host: {e}"));
    let mut root = linker.root();
    root.func_wrap(
        "host",
        |mut store: StoreContextMut<'_, PluginState>, (request,): (String,)| {
            Ok((answer_script(store.data_mut(), &request),))
        },
    )
    .map_err(failed)?;
    root.func_wrap(
        "now-millis",
        |_store: StoreContextMut<'_, PluginState>, (): ()| Ok((now_millis(),)),
    )
    .map_err(failed)?;
    Ok(linker)
}

/// The JavaScript the TypeScript of `file` comes to.
async fn strip_types(
    store: &mut Store<PluginState>,
    instance: &wasmtime::component::Instance,
    name: &str,
    file: &str,
    source: String,
) -> DexResult<String> {
    let failed = |e: wasmtime::Error| DexError::plugin(format!("Plugin '{name}' failed: {e:#}"));
    let strip = instance
        .get_typed_func::<(String,), (Result<String, String>,)>(&mut *store, "strip")
        .map_err(failed)?;
    let (stripped,) = strip
        .call_async(&mut *store, (source,))
        .await
        .map_err(failed)?;
    strip.post_return_async(&mut *store).await.map_err(failed)?;
    stripped.map_err(|why| {
        // None of the file has run, so this holds only what is written in it.
        let why = truncate_message(&why).escape_debug().to_string();
        DexError::plugin(format!("Plugin '{name}' did not start: {file}: {why}"))
    })
}

/// Run a script plugin's `main` file, which registers its handlers and rules.
/// `files` holds it and what it can import.
pub(super) async fn load_script(
    store: &mut Store<PluginState>,
    instance: &wasmtime::component::Instance,
    name: &str,
    main: String,
    files: BTreeMap<String, String>,
) -> DexResult<()> {
    let failed = |e: wasmtime::Error| DexError::plugin(format!("Plugin '{name}' failed: {e:#}"));
    let left = store.get_fuel().map_err(failed)?;
    store
        .set_fuel(left.saturating_add(LOAD_FUEL))
        .map_err(failed)?;
    let mut stripped = Vec::with_capacity(files.len());
    for (file, source) in files {
        let source = if file.ends_with(".ts") {
            strip_types(store, instance, name, &file, source).await?
        } else {
            source
        };
        stripped.push((file, source));
    }
    let load = instance
        .get_typed_func::<(String, Vec<(String, String)>), (String,)>(&mut *store, "load")
        .map_err(failed)?;
    let (why,) = load
        .call_async(&mut *store, (main, stripped))
        .await
        .map_err(failed)?;
    load.post_return_async(&mut *store).await.map_err(failed)?;
    if why.is_empty() {
        Ok(())
    } else if store.data().for_author {
        // Its lines are kept: whoever prints them escapes each.
        let why = truncate_message(&why);
        Err(DexError::plugin(format!(
            "Plugin '{name}' did not start: {why}"
        )))
    } else if store.data().manifest.may_tell_private() {
        // The reason may be made of a stored message or of a name.
        Err(DexError::plugin(format!(
            "Plugin '{name}' did not start; its reason is not shown, as it may hold a message or a name"
        )))
    } else {
        // The script wrote it: keep it short and on one line.
        let why = truncate_message(&why).escape_debug().to_string();
        Err(DexError::plugin(format!(
            "Plugin '{name}' did not start: {why}"
        )))
    }
}

/// Carry out what a script asks for and give it the answer.
fn answer_script(state: &mut PluginState, request: &str) -> String {
    let (answer, effect) = state.script.ask(request);
    match effect {
        Effect::None | Effect::Answer(_) => {}
        Effect::Device(action) => {
            if let Err(why) = state.device.perform(&state.manifest.name, &action) {
                return serde_json::json!({ "error": why }).to_string();
            }
        }
        Effect::Show(scene) => state.scene.set(scene),
        Effect::Log { level, text, .. } if state.for_author => {
            if state.kept_log.len() < MAX_KEPT_LINES {
                let level = ["trace", "debug", "info", "warn"].get(level as usize);
                let text = truncate_message(&text);
                state
                    .kept_log
                    .push(format!("{}: {text}", level.unwrap_or(&"error")));
            }
        }
        // What it writes may hold a message or a name.
        Effect::Log { private: true, .. } => {}
        Effect::Log { level, text, .. } => log_line(level, &text),
    }
    answer
}
