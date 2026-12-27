//! Tests for `dexcli` safe-mode launch helpers.

use dexcli::{
    crash_report_env, proxy_authority, proxy_command_args, proxy_server_arg,
    resolve_phoenix_executable,
};
use dexcore::DexConfig;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

fn write_fake_exe(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent directory");
    }
    fs::write(path, b"stub").expect("write fake executable");
}

#[test]
fn proxy_authority_maps_wildcard_binds_to_loopback() {
    assert_eq!(proxy_authority("127.0.0.1", 8080), "127.0.0.1:8080");
    assert_eq!(proxy_authority("0.0.0.0", 8080), "127.0.0.1:8080");
    assert_eq!(proxy_authority("::", 8080), "[::1]:8080");
    assert_eq!(proxy_authority("[::]", 8080), "[::1]:8080");
    assert_eq!(proxy_authority("::1", 8080), "[::1]:8080");
}

#[test]
fn crash_reports_are_blocked_unless_the_config_says_otherwise() {
    assert!(DexConfig::default().privacy.block_crash_reports);
    assert_eq!(
        crash_report_env(true),
        [
            ("DISCORD_DESKTOP_CRASH_REPORTS", "0"),
            ("DISCORD_CLIPS_CRASH_REPORTS", "0"),
        ]
    );

    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("config.toml");
    fs::write(&path, "[privacy]\nblock_crash_reports = false\n").expect("write config");
    let config = DexConfig::load_or_default(&path).expect("load config");
    assert!(crash_report_env(config.privacy.block_crash_reports).is_empty());
}

#[test]
fn proxy_server_arg_uses_http_proxy_url() {
    assert_eq!(
        proxy_server_arg("127.0.0.1", 8080),
        "--proxy-server=http://127.0.0.1:8080"
    );
    assert_eq!(
        proxy_server_arg("0.0.0.0", 9090),
        "--proxy-server=http://127.0.0.1:9090"
    );
}

#[test]
fn proxy_command_args_include_config_bind_port_and_optional_plugins_flag() {
    let config = Path::new("C:/temp/config.toml");
    let expected_plugins = vec![
        OsString::from("--config"),
        OsString::from("C:/temp/config.toml"),
        OsString::from("proxy"),
        OsString::from("--bind"),
        OsString::from("127.0.0.1"),
        OsString::from("--port"),
        OsString::from("8080"),
    ];
    assert_eq!(
        proxy_command_args(config, "127.0.0.1", 8080, false),
        expected_plugins
    );

    let mut expected_no_plugins = expected_plugins;
    expected_no_plugins.push(OsString::from("--no-plugins"));
    assert_eq!(
        proxy_command_args(config, "127.0.0.1", 8080, true),
        expected_no_plugins
    );
}

#[test]
fn resolves_explicit_executable_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exe = dir.path().join("Discord.exe");
    write_fake_exe(&exe);

    let resolved =
        resolve_phoenix_executable(Some(&exe), None, None).expect("resolve explicit file");
    assert_eq!(resolved, exe);
}

#[test]
fn resolves_explicit_installation_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exe = dir.path().join("phoenix-2.0.101652").join("Discord.exe");
    write_fake_exe(&exe);

    let resolved =
        resolve_phoenix_executable(Some(dir.path()), None, None).expect("resolve directory");
    assert_eq!(resolved, exe);
}

#[test]
fn explicit_cli_path_takes_precedence_over_configured_path() {
    let cli_dir = tempfile::tempdir().expect("cli tempdir");
    let cli_exe = cli_dir.path().join("Discord.exe");
    write_fake_exe(&cli_exe);

    let configured_dir = tempfile::tempdir().expect("configured tempdir");
    let configured_exe = configured_dir.path().join("Discord.exe");
    write_fake_exe(&configured_exe);

    let resolved =
        resolve_phoenix_executable(Some(&cli_exe), Some(&configured_exe), None).expect("resolve");
    assert_eq!(resolved, cli_exe);
}

#[test]
fn uses_configured_path_when_cli_path_is_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exe = dir.path().join("Discord.exe");
    write_fake_exe(&exe);

    let resolved = resolve_phoenix_executable(None, Some(&exe), None).expect("resolve configured");
    assert_eq!(resolved, exe);
}

#[test]
fn prefers_newest_phoenix_install_from_local_app_data() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("Discord");
    let older = root.join("phoenix-2.0.101321").join("Discord.exe");
    let newer = root.join("phoenix-2.0.101652").join("Discord.exe");
    let direct = root.join("Discord.exe");
    write_fake_exe(&older);
    write_fake_exe(&newer);
    write_fake_exe(&direct);

    let resolved =
        resolve_phoenix_executable(None, None, Some(dir.path())).expect("resolve auto-detect");
    assert_eq!(resolved, newer);
}

#[test]
fn falls_back_to_direct_discord_executable_when_no_phoenix_dir_exists() {
    let dir = tempfile::tempdir().expect("tempdir");
    let direct = dir.path().join("Discord").join("Discord.exe");
    write_fake_exe(&direct);

    let resolved =
        resolve_phoenix_executable(None, None, Some(dir.path())).expect("resolve direct fallback");
    assert_eq!(resolved, direct);
}

#[test]
fn missing_explicit_path_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("does-not-exist");
    let err = resolve_phoenix_executable(Some(&missing), None, None).expect_err("should error");
    assert!(err.to_string().contains("does not exist"), "{err}");
}

#[test]
fn directory_without_discord_executable_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let err = resolve_phoenix_executable(Some(dir.path()), None, None).expect_err("should error");
    assert!(err.to_string().contains("Discord.exe"), "{err}");
}

#[test]
fn missing_local_app_data_without_explicit_path_is_an_error() {
    let err = resolve_phoenix_executable(None, None, None).expect_err("should error");
    assert!(err.to_string().contains("LOCALAPPDATA"), "{err}");
}

#[test]
fn missing_phoenix_install_under_local_app_data_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let err = resolve_phoenix_executable(None, None, Some(dir.path())).expect_err("should error");
    assert!(err.to_string().contains("Discord"), "{err}");
}
