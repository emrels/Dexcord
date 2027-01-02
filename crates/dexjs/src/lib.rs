//! The engine a script plugin runs in: QuickJS, with nothing but what
//! `prelude.js` gives the plugin;
//! `send.js` does its part for `messageSend`, `presence.js` for `presenceSend`,
//! `view.js` for `messageView`.

use rquickjs::{Context, Ctx, Function, Module, Object, Persistent, Runtime, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;

mod modules;
mod typescript;
mod wasi;

wit_bindgen::generate!({ path: "wit", world: "engine" });

/// Most memory a plugin's objects may take.
const MEMORY: usize = 32 * 1024 * 1024;
/// Deepest the script's own calls may go before it gets an exception.
const STACK: usize = 256 * 1024;

struct Loaded {
    // Fields drop in this order: the function before what it lives in.
    dispatch: Persistent<Function<'static>>,
    context: Context,
    /// Kept for as long as its context is used.
    _runtime: Runtime,
}

thread_local! {
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
}

struct Engine;

impl Guest for Engine {
    fn strip(source: String) -> Result<String, String> {
        typescript::strip(source)
    }

    fn load(main: String, files: Vec<(String, String)>) -> String {
        match start(main, files.into_iter().collect()) {
            Ok(loaded) => {
                LOADED.with(|slot| *slot.borrow_mut() = Some(loaded));
                String::new()
            }
            Err(why) => why,
        }
    }

    fn dispatch(event: String, data: String) -> String {
        LOADED.with(|slot| {
            let slot = slot.borrow();
            let Some(loaded) = slot.as_ref() else {
                return String::new();
            };
            loaded.context.with(|ctx| {
                let answer = loaded
                    .dispatch
                    .clone()
                    .restore(&ctx)
                    .and_then(|dispatch| dispatch.call::<_, String>((event, data)));
                run_jobs(&ctx);
                answer.unwrap_or_default()
            })
        })
    }
}

fn start(main: String, files: BTreeMap<String, String>) -> Result<Loaded, String> {
    let source = files.get(&main).cloned().ok_or("there is no main file")?;
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    modules::provide(&runtime, files);
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    let dispatch = context.with(|ctx| {
        let dispatch = run(&ctx, main, source).map_err(|error| describe(&ctx, error))?;
        run_jobs(&ctx);
        Ok::<_, String>(dispatch)
    })?;
    Ok(Loaded {
        dispatch,
        context,
        _runtime: runtime,
    })
}

/// Evaluate the plugin's main module and hand its default export the `dx`
/// object.
fn run<'js>(
    ctx: &Ctx<'js>,
    main: String,
    source: String,
) -> rquickjs::Result<Persistent<Function<'static>>> {
    let prepare: Function = ctx.eval(include_str!("prelude.js"))?;
    let ask = Function::new(ctx.clone(), |request: String| host(&request))?;
    let send_message: Function = ctx.eval(include_str!("send.js"))?;
    let send_presence: Function = ctx.eval(include_str!("presence.js"))?;
    let view_messages: Function = ctx.eval(include_str!("view.js"))?;
    let view_names: Function = ctx.eval(include_str!("names.js"))?;
    let parts: Object =
        prepare.call((ask, send_message, send_presence, view_messages, view_names))?;

    let (module, evaluated) = Module::declare(ctx.clone(), main, source)?.eval()?;
    evaluated.finish::<()>()?;
    let plugin: Function = module.get("default")?;
    let returned: Value = plugin.call((parts.get::<_, Object>("dx")?,))?;
    // An `async` function fails through what it returns.
    if let Some(promise) = returned.as_promise() {
        promise.finish::<Value>()?;
    }

    let dispatch: Function = parts.get("dispatch")?;
    Ok(Persistent::save(ctx, dispatch))
}

/// What a `finish` or a handler left for later, such as the rest of an `async`
/// function.
fn run_jobs(ctx: &Ctx<'_>) {
    // A job that throws stops the run; the ones behind it still have to go.
    while ctx.drain_jobs().is_err() {}
}

fn describe(ctx: &Ctx<'_>, error: rquickjs::Error) -> String {
    if !matches!(error, rquickjs::Error::Exception) {
        return error.to_string();
    }
    let thrown = ctx.catch();
    match thrown.as_exception() {
        Some(exception) => format!(
            "{}\n{}",
            exception.message().unwrap_or_default(),
            exception.stack().unwrap_or_default()
        ),
        None => "the plugin threw something that is not an Error".to_string(),
    }
}

export!(Engine);
