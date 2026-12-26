//! Fetches the plugins' panels from the proxy and reports presses to it.

use dexcore::scene::{ui_pipe_name, UiReply, UiRequest};
use dexnative::overlay;
use std::io::{BufRead, BufReader, Write};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_millis(100);
/// Wait before looking for the proxy again.
const RETRY: Duration = Duration::from_secs(1);

/// Keep the panels on screen in step with the proxy, for as long as Discord
/// runs. Without a proxy, nothing is shown.
pub fn follow() {
    loop {
        if let Err(e) = exchange() {
            tracing::debug!("No plugin panels: {e}");
        }
        overlay::set_scenes(Vec::new());
        // Presses nobody received are not replayed later.
        overlay::take_presses();
        std::thread::sleep(RETRY);
    }
}

/// Talk to the proxy until the connection ends.
fn exchange() -> std::io::Result<()> {
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(ui_pipe_name())?;
    // One request, then its reply: a synchronous pipe handle cannot read and
    // write at once.
    let mut pipe = BufReader::new(pipe);
    let mut line = String::new();
    loop {
        let request = UiRequest {
            events: overlay::take_presses(),
        };
        let mut request = serde_json::to_string(&request)?;
        request.push('\n');
        pipe.get_mut().write_all(request.as_bytes())?;
        line.clear();
        if pipe.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let reply: UiReply = serde_json::from_str(&line)?;
        overlay::set_scenes(reply.scenes);
        std::thread::sleep(INTERVAL);
    }
}
