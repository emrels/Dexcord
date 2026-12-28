//! Serves the plugins' panels to the native layer inside Discord.

use crate::PluginProxyInterceptor;
use dexcore::scene::{UiReply, UiRequest};
use dexcore::{DexError, DexResult};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};

/// Longest request line that is read.
const MAX_REQUEST: u64 = 64 * 1024;
/// A client silent for this long makes room for the next one.
const SILENCE: Duration = Duration::from_secs(5);
/// Access for whoever owns the pipe (the user running the proxy) and nobody
/// else.
const ACCESS: PCWSTR = w!("D:P(A;;GA;;;OW)");

/// Answer one client at a time on the pipe `name`: take its button presses and
/// reply with the current panels. Runs until dropped.
///
/// The pipe is local, open to this user only, and creating it fails if
/// something else already holds the name.
pub async fn serve_ui(name: String, interceptor: Arc<PluginProxyInterceptor>) -> DexResult<()> {
    let mut server = create(&name)?;
    loop {
        // A client that left before it was accepted is not the pipe's end.
        if let Err(e) = server.connect().await {
            tracing::debug!("UI client lost: {e}");
            server.disconnect()?;
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        }
        if let Err(e) = answer(&mut server, &interceptor).await {
            tracing::debug!("UI client gone: {e}");
        }
        server.disconnect()?;
    }
}

fn create(name: &str) -> DexResult<NamedPipeServer> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: a valid literal, and a location for the descriptor's address.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            ACCESS,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(|e| DexError::config(format!("Pipe access rule: {e}")))?;
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: `attributes` and its descriptor live through the call.
    let server = unsafe {
        ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, std::ptr::addr_of_mut!(attributes).cast())
    };
    // SAFETY: allocated by the conversion above and not used again.
    let _ = unsafe { LocalFree(HLOCAL(descriptor.0)) };
    Ok(server?)
}

/// How long a reply waits for plugins to handle the presses it answers.
const PRESS_WAIT: Duration = Duration::from_millis(50);

async fn answer(
    server: &mut NamedPipeServer,
    interceptor: &Arc<PluginProxyInterceptor>,
) -> DexResult<()> {
    let mut reader = BufReader::new(server);
    let mut line = String::new();
    loop {
        line.clear();
        let mut limited = (&mut reader).take(MAX_REQUEST);
        let read = tokio::time::timeout(SILENCE, limited.read_line(&mut line))
            .await
            .map_err(|_| DexError::config("UI client fell silent"))??;
        if read == 0 {
            return Ok(());
        }
        let request: UiRequest = serde_json::from_str(&line)?;
        let handled: Vec<_> = request
            .events
            .into_iter()
            .map(|event| {
                let interceptor = interceptor.clone();
                tokio::spawn(async move { interceptor.ui_event(&event).await })
            })
            .collect();
        // What a press changes usually fits in this reply. A busy plugin is
        // not waited for, so it cannot hold up the others' panels.
        if !handled.is_empty() {
            let _ = tokio::time::timeout(PRESS_WAIT, async {
                for event in handled {
                    let _ = event.await;
                }
            })
            .await;
        }
        let reply = UiReply {
            scenes: interceptor.scenes().await,
        };
        let mut reply = serde_json::to_string(&reply)?;
        reply.push('\n');
        reader.get_mut().write_all(reply.as_bytes()).await?;
    }
}
