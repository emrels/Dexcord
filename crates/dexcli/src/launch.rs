//! Helpers for the safe-mode Discord Phoenix launch flow.

use dexcore::{DexConfig, DexError, DexResult};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tracing::{error, info, warn};

use crate::injector::inject_until_loaded;

/// Resolve the Discord Phoenix executable to launch.
///
/// Precedence: CLI path, configured path, then newest
/// `%LOCALAPPDATA%\Discord\phoenix-*\Discord.exe` installation.
pub fn resolve_phoenix_executable(
    cli_path: Option<&Path>,
    configured_path: Option<&Path>,
    local_app_data: Option<&Path>,
) -> DexResult<PathBuf> {
    if let Some(path) = cli_path.or(configured_path) {
        return resolve_explicit_path(path);
    }

    let local_app_data = local_app_data.ok_or_else(|| {
        DexError::config(
            "LOCALAPPDATA is not set and no Discord path was provided; use --discord-path or proxy.discord_path",
        )
    })?;

    let install_root = local_app_data.join("Discord");
    find_phoenix_in_dir(&install_root).ok_or_else(|| {
        DexError::config(format!(
            "Discord Phoenix executable not found under {}; use --discord-path or proxy.discord_path",
            install_root.display()
        ))
    })
}

fn resolve_explicit_path(path: &Path) -> DexResult<PathBuf> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if path.is_dir() {
        if let Some(exe) = find_phoenix_in_dir(path) {
            return Ok(exe);
        }
        return Err(DexError::config(format!(
            "Discord executable (Discord.exe) not found in {}",
            path.display()
        )));
    }
    Err(DexError::config(format!(
        "Discord path does not exist: {}",
        path.display()
    )))
}

fn find_phoenix_in_dir(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut candidates: Vec<(Vec<u64>, String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(version_str) = name.strip_prefix("phoenix-") else {
            continue;
        };
        let candidate = entry.path().join("Discord.exe");
        if !candidate.is_file() {
            continue;
        }
        let version = version_str
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>();
        candidates.push((version, name.to_string(), candidate));
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    if let Some((_, _, path)) = candidates.pop() {
        return Some(path);
    }

    let direct = dir.join("Discord.exe");
    direct.is_file().then_some(direct)
}

/// Return the authority (host:port) Discord should use to reach the local proxy.
pub fn proxy_authority(bind_addr: &str, port: u16) -> String {
    let host = match bind_addr {
        "0.0.0.0" => "127.0.0.1",
        "::" | "[::]" => "::1",
        other => other,
    };
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Build the `--proxy-server` command-line argument for Discord.
pub fn proxy_server_arg(bind_addr: &str, port: u16) -> String {
    format!("--proxy-server=http://{}", proxy_authority(bind_addr, port))
}

/// Environment variables that turn off the reporters of Discord and of its
/// clip recorder, which reads them under its own prefix.
pub fn crash_report_env(block: bool) -> &'static [(&'static str, &'static str)] {
    if block {
        &[
            ("DISCORD_DESKTOP_CRASH_REPORTS", "0"),
            ("DISCORD_CLIPS_CRASH_REPORTS", "0"),
        ]
    } else {
        &[]
    }
}

/// Build arguments for the separate proxy child process.
pub fn proxy_command_args(
    config_path: &Path,
    bind_addr: &str,
    port: u16,
    no_plugins: bool,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--config"),
        config_path.as_os_str().to_os_string(),
        OsString::from("proxy"),
        OsString::from("--bind"),
        OsString::from(bind_addr),
        OsString::from("--port"),
        OsString::from(port.to_string()),
    ];
    if no_plugins {
        args.push(OsString::from("--no-plugins"));
    }
    args
}

/// Start Phoenix directly and inject the native layer. Nothing is proxied, so
/// there is no process to keep running afterwards.
pub async fn launch_menu_only(
    discord_path: Option<PathBuf>,
    config_path: &Path,
    config: &DexConfig,
) -> DexResult<()> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let phoenix = resolve_phoenix_executable(
        discord_path.as_deref(),
        config.proxy.discord_path.as_deref(),
        local_app_data.as_deref(),
    )?;
    let dexhost = std::env::current_exe()?.with_file_name("dexhost.dll");
    if !dexhost.exists() {
        return Err(DexError::config(
            "dexhost.dll not found next to dexcli; build the workspace first",
        ));
    }

    let mut command = tokio::process::Command::new(&phoenix);
    command.env(dexcore::CONFIG_PATH_VAR, std::path::absolute(config_path)?);
    command.envs(
        crash_report_env(config.privacy.block_crash_reports)
            .iter()
            .copied(),
    );
    if let Some(parent) = phoenix.parent() {
        command.current_dir(parent);
    }
    let discord = command.spawn()?;
    let pid = discord
        .id()
        .ok_or_else(|| DexError::injection("Failed to get Discord process ID".to_string()))?;

    // Give Discord a moment to load its initial modules.
    tokio::time::sleep(Duration::from_secs(2)).await;
    inject_until_loaded(pid, &dexhost)?;
    println!("Discord started with the Dexcord menu (PID: {pid})");
    Ok(())
}

/// Run the launch flow: spawn the proxy child process, wait for it
/// to accept connections, launch Phoenix with `--proxy-server`, optionally
/// inject the native layer, and terminate both processes when Phoenix exits
/// or Ctrl+C is received.
pub async fn run_launch(
    discord_path: Option<PathBuf>,
    no_native: bool,
    no_plugins: bool,
    config_path: &Path,
    config: &DexConfig,
) -> DexResult<()> {
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let phoenix = resolve_phoenix_executable(
        discord_path.as_deref(),
        config.proxy.discord_path.as_deref(),
        local_app_data.as_deref(),
    )?;

    let bind_addr = config.proxy.bind_addr.as_str();
    let port = config.proxy.port;
    let authority = proxy_authority(bind_addr, port);
    let proxy_url = format!("http://{authority}");

    let current_exe = std::env::current_exe()?;
    let args = proxy_command_args(config_path, bind_addr, port, no_plugins);

    info!(proxy = %proxy_url, "Starting proxy process");
    let mut proxy = tokio::process::Command::new(&current_exe)
        .args(&args)
        .spawn()?;
    // Without this a killed launcher leaves the proxy holding its port.
    let _tied = match proxy.raw_handle().map(crate::injector::tie_to_this_process) {
        Some(Err(e)) => {
            tracing::warn!("The proxy may outlive a killed launcher: {e}");
            None
        }
        guard => guard.and_then(Result::ok),
    };

    if let Err(err) = wait_for_proxy_ready(&mut proxy, &authority, Duration::from_secs(10)).await {
        let _ = proxy.start_kill();
        let _ = proxy.wait().await;
        return Err(err);
    }

    let proxy_arg = proxy_server_arg(bind_addr, port);
    info!(
        discord = %phoenix.display(),
        argument = %proxy_arg,
        "Launching Discord Phoenix"
    );

    let mut discord_command = tokio::process::Command::new(&phoenix);
    discord_command.arg(&proxy_arg);
    discord_command.env(dexcore::CONFIG_PATH_VAR, std::path::absolute(config_path)?);
    discord_command.envs(
        crash_report_env(config.privacy.block_crash_reports)
            .iter()
            .copied(),
    );
    if let Some(parent) = phoenix.parent() {
        discord_command.current_dir(parent);
    }

    let mut discord = match discord_command.spawn() {
        Ok(child) => child,
        Err(err) => {
            let _ = proxy.start_kill();
            let _ = proxy.wait().await;
            return Err(err.into());
        }
    };

    // Get Discord process ID for potential native injection
    let discord_pid = discord
        .id()
        .ok_or_else(|| DexError::injection("Failed to get Discord process ID".to_string()))?;

    println!("Proxy ready at {proxy_url}");
    println!("Phoenix: {} (PID: {})", phoenix.display(), discord_pid);

    // Native injection if enabled
    if !no_native {
        println!("Native injection: enabled");
        info!("Waiting for Discord to initialize before injection...");
        // Give Discord a moment to start up and load initial modules
        tokio::time::sleep(Duration::from_secs(2)).await;

        // Locate dexhost.dll next to the CLI executable
        let dexhost_path = current_exe
            .parent()
            .map(|p| p.join("dexhost.dll"))
            .unwrap_or_else(|| PathBuf::from("dexhost.dll"));

        if dexhost_path.exists() {
            info!("Injecting native layer from {}", dexhost_path.display());
            match inject_until_loaded(discord_pid, &dexhost_path) {
                Ok(()) => {
                    info!("Native layer injected successfully");
                    println!("Native layer: injected");
                }
                Err(e) => {
                    error!("Native injection failed: {}", e);
                    println!("Native layer: FAILED - {}", e);
                    // Continue in proxy-only mode as fallback
                }
            }
        } else {
            warn!(
                "dexhost.dll not found at {}, skipping native injection",
                dexhost_path.display()
            );
            println!("Native layer: NOT FOUND (dexhost.dll missing)");
        }
    } else {
        println!("Native injection: disabled (safe mode)");
    }

    println!("Press Ctrl+C to stop Dexcord and Discord...");

    enum LaunchExit {
        Discord(std::io::Result<std::process::ExitStatus>),
        Proxy(std::io::Result<std::process::ExitStatus>),
        Interrupt,
    }

    let exit = tokio::select! {
        status = discord.wait() => LaunchExit::Discord(status),
        status = proxy.wait() => LaunchExit::Proxy(status),
        _ = tokio::signal::ctrl_c() => LaunchExit::Interrupt,
    };

    match exit {
        LaunchExit::Discord(Ok(status)) => info!("Discord exited: {status}"),
        LaunchExit::Discord(Err(err)) => warn!("Failed waiting for Discord: {err}"),
        LaunchExit::Proxy(Ok(status)) => warn!("Proxy process exited before Discord: {status}"),
        LaunchExit::Proxy(Err(err)) => warn!("Failed waiting for proxy process: {err}"),
        LaunchExit::Interrupt => info!("Interrupt received, shutting down"),
    }

    let _ = discord.start_kill();
    let _ = discord.wait().await;
    let _ = proxy.start_kill();
    let _ = proxy.wait().await;

    println!("\nStopped proxy and Discord.");
    Ok(())
}

async fn wait_for_proxy_ready(
    proxy: &mut tokio::process::Child,
    authority: &str,
    timeout: Duration,
) -> DexResult<()> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Some(status) = proxy.try_wait()? {
            return Err(DexError::proxy(format!(
                "Proxy process exited before accepting connections ({status})"
            )));
        }
        if tokio::net::TcpStream::connect(authority).await.is_ok() {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(DexError::proxy(format!(
                "Timed out waiting for proxy at {authority}"
            )));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
