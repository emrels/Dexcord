//! Fetches the plugins' panels from the proxy and reports presses to it.

use dexcore::scene::{ui_pipe_name, Scene, UiReply, UiRequest};
use dexnative::overlay;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeServerSessionId;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;

const INTERVAL: Duration = Duration::from_millis(100);
/// Wait before looking for the proxy again.
const RETRY: Duration = Duration::from_secs(1);
/// Longest reply that is read.
const MAX_REPLY: u64 = 4 * 1024 * 1024;
/// Lets the server learn who Discord runs as, but not act as that user.
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;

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
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(ui_pipe_name())?;
    if !same_session(&pipe) {
        return Err(std::io::Error::other("the pipe belongs to another session"));
    }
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
        if (&mut pipe).take(MAX_REPLY).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let reply: UiReply = serde_json::from_str(&line)?;
        let mut scenes = reply.scenes;
        scenes.retain(|scene| {
            let panels = scene.panels.clone();
            let styles = scene.styles.clone();
            let slots = scene.slots.clone();
            let menu = scene.menu.clone();
            let scene = Scene {
                panels,
                styles,
                slots,
                menu,
            };
            scene.check().is_ok()
        });
        overlay::set_scenes(scenes);
        // A press goes out at once.
        overlay::wait_for_press(INTERVAL);
    }
}

/// Whether the server runs in this Windows session: another account could
/// have taken the pipe's name first.
fn same_session(pipe: &std::fs::File) -> bool {
    let handle = HANDLE(pipe.as_raw_handle().cast());
    let (mut server, mut own) = (0, 0);
    // SAFETY: `handle` is the open client end of a pipe, and both results are
    // written to local variables.
    unsafe {
        GetNamedPipeServerSessionId(handle, &mut server).is_ok()
            && ProcessIdToSessionId(GetCurrentProcessId(), &mut own).is_ok()
            && server == own
    }
}
