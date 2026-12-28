//! TypeScript with its types blanked out, which leaves every line and column of
//! the rest where it was. Nothing is type-checked.

use std::sync::{Arc, Mutex};
use swc_common::errors::{DiagnosticBuilder, Emitter, Handler};
use swc_common::{sync::Lrc, SourceMap};
use swc_ts_fast_strip::{operate, Mode, Options};

/// Keeps the first thing said to be wrong, with its line.
struct First {
    found: Arc<Mutex<Option<String>>>,
    lines: Lrc<SourceMap>,
}

impl Emitter for First {
    fn emit(&mut self, db: &mut DiagnosticBuilder<'_>) {
        let Ok(mut found) = self.found.lock() else {
            return;
        };
        found.get_or_insert_with(|| match db.span.primary_span() {
            Some(span) if !span.is_dummy() => {
                let at = self.lines.lookup_char_pos(span.lo);
                let column = at.col.0 + 1;
                format!("line {}, column {column}: {}", at.line, db.message())
            }
            _ => db.message(),
        });
    }
}

/// The JavaScript a module's TypeScript comes to, or why it has none: it does
/// not parse, or uses syntax that means more than a type, such as `enum`.
pub fn strip(source: String) -> Result<String, String> {
    let lines: Lrc<SourceMap> = Default::default();
    let found = Arc::default();
    let first = First {
        found: Arc::clone(&found),
        lines: lines.clone(),
    };
    let handler = Handler::with_emitter(false, false, Box::new(first));
    let options = Options {
        module: Some(true),
        filename: None,
        parser: Default::default(),
        mode: Mode::StripOnly,
        transform: None,
        deprecated_ts_module_as_error: None,
        source_map: false,
    };
    match operate(&lines, &handler, source, options) {
        Ok(output) => Ok(output.code),
        Err(error) => {
            let said = found.lock().ok().and_then(|mut found| found.take());
            Err(said.unwrap_or(error.message))
        }
    }
}
