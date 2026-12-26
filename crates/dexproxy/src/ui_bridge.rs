//! Serves the plugins' panels to the native layer inside Discord.

use crate::PluginProxyInterceptor;
use dexcore::scene::{UiReply, UiRequest};
use dexcore::DexResult;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

/// Longest request line that is read.
const MAX_REQUEST: u64 = 64 * 1024;

/// Answer one client at a time on the pipe `name`: take its button presses and
/// reply with the current panels. Runs until dropped.
///
/// The pipe is local only, and creating it fails if something else already
/// holds the name.
pub async fn serve_ui(name: String, interceptor: Arc<PluginProxyInterceptor>) -> DexResult<()> {
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&name)?;
    loop {
        server.connect().await?;
        if let Err(e) = answer(&mut server, &interceptor).await {
            tracing::debug!("UI client gone: {e}");
        }
        server.disconnect()?;
    }
}

async fn answer(
    server: &mut NamedPipeServer,
    interceptor: &PluginProxyInterceptor,
) -> DexResult<()> {
    let mut reader = BufReader::new(server);
    let mut line = String::new();
    loop {
        line.clear();
        if (&mut reader).take(MAX_REQUEST).read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let request: UiRequest = serde_json::from_str(&line)?;
        for event in &request.events {
            interceptor.ui_event(event).await;
        }
        let reply = UiReply {
            scenes: interceptor.scenes().await,
        };
        let mut reply = serde_json::to_string(&reply)?;
        reply.push('\n');
        reader.get_mut().write_all(reply.as_bytes()).await?;
    }
}
