# Real Discord Phoenix Validation Procedure

This is a manual maintainer procedure for validating Milestone 1 against the real Discord Phoenix client with a **secondary account**. It cannot be automated in the committed test suite and must not be replaced by the local mock tests.

The procedure verifies:

1. Discord Phoenix connects through the Dexcord proxy.
2. The proxy CA can be trusted and TLS interception works for Discord hosts.
3. Gateway and REST traffic is intercepted and frame/request metadata is observable.
4. Whether certificate pinning or another client-side TLS check blocks interception.
5. The gateway test fixture plugin can modify and suppress harmless Gateway frames.
6. Safe mode works: the proxy runs as a separate process, `dexcli launch --no-native` starts Phoenix with `--proxy-server`, and stopping the proxy and launching Phoenix normally restores the unmodified client.

> **Warning:** Modding Discord violates Discord's Terms of Service. Use a secondary account. Never record tokens, passwords, cookies, message content, attachments, or raw request/response bodies in your evidence.

## Current limitations

Check these before running the procedure so the result is recorded accurately:

- **Plugin steps cannot pass at present**: the CLI does not load plugins (see [Current Status](plugin-api.md#current-status)). The `plugin info` output in Step 3, the plugin log lines in Step 4, and the modification/suppression evidence will not appear; run the proxy-only pass and record the plugin items as blocked. The 2026-12-16 result predates this regression.
- `dexcli launch --no-native` now starts the proxy as a separate child process, waits for it to listen, and launches Phoenix with `--proxy-server=http://<bind>:<port>`. It uses `[proxy]` `bind_addr` and `port` from `config.toml`; pass `--discord-path` or configure `proxy.discord_path` if auto-detection cannot find Phoenix. Proxy plugins are loaded by default; pass `--no-plugins` for the minimal safe mode.
- `launch` starts Phoenix immediately after the proxy is ready, so trust the CA and run the preflight before using it (the persistent CA files in the validation directory are reused).
- `proxy` uses its command-line `--bind` / `--port` values (default `127.0.0.1:8080`), which override `[proxy]` values in `config.toml`. Pass them explicitly in the proxy command.
- With default configuration, `ca_cert_path` and `ca_key_path` are unset. The proxy then generates an in-memory CA per run, so the certificate cannot be trusted across runs. Configure persistent CA paths under a temporary validation directory as shown below.
- Proxy startup, `Gateway connection`, and `Gateway WebSocket tunnel established` are logged at `info`. `HTTP CONNECT request`, `Gateway frame`, `REST connection`, and `REST request proxied` are logged at `debug`; set `RUST_LOG=debug` in the proxy terminal to capture them. Plugin `log` messages at level `2` (including the gateway test plugin's modification/suppression lines) are also logged at `info`.
- `dexcore` logging initialization currently uses default logging settings, so the JSON file log is also written to the data directory's `logs\dexcord.log` with the same filter. At `debug` this file can contain request paths (including IDs or webhook tokens in path segments) and error URLs; do not copy or upload the raw log file.
- The proxy only MITM-intercepts `discord.com`, `discord.gg`, `discordapp.com`, and `discord.media` host suffixes. Other HTTPS hosts are tunneled without decryption.
- `dexcli` does not manage the CA, so it must be trusted and removed manually for this test. Only trust it in the current user's Root store for the duration of the test, never in the machine-wide store.
- The gateway test fixture plugin must be built into a Component Model component before loading; the core Wasm module alone is not loadable. `wasm-tools` is required for this conversion (see Prerequisites).

## Prerequisites

- Windows 10/11 (x64) with PowerShell 5.1 or newer.
- A built workspace (`cargo build --workspace`) and a clean, known commit hash.
- `dexcli.exe` available at `.\target\debug\dexcli.exe` (or use the release binary path consistently).
- `wasm-tools` 1.264.0 (or compatible) on `PATH` to componentize `plugins/dexcord-gateway-test`.
- Discord Phoenix installed and its executable path known.
- A secondary Discord account.
- Port `8080` free on `127.0.0.1` (or choose another port and use it consistently below).
- Nobody else using the machine; close any other Discord client.

## Step 1: Record baseline

Run from the repository root in PowerShell:

```powershell
git rev-parse --short HEAD
.\target\debug\dexcli.exe status
Get-NetTCPConnection -LocalPort 8080 -State Listen -ErrorAction SilentlyContinue
```

Record the commit, `Dexcord Status` output, and Phoenix version (from the client's About/version screen if available). The last command should print nothing; if port `8080` is already listening, stop the listener or use another port everywhere in this procedure.

## Step 2: Create an isolated validation directory and config

This directory holds the temporary CA material, config, and notes outside the repository. The `.der` and `.pem` files are generated by the proxy.

```powershell
$runDir = Join-Path $env:TEMP 'dexcord-phoenix-validation'
if (Test-Path $runDir) { Remove-Item -Recurse -Force $runDir }
New-Item -ItemType Directory -Force $runDir | Out-Null
$certDer = Join-Path $runDir 'ca-cert.der'
$keyDer = Join-Path $runDir 'ca-key.der'
$configPath = Join-Path $runDir 'config.toml'
$configText = @"
[proxy]
bind_addr = '127.0.0.1'
port = 8080
ca_cert_path = '$($certDer.Replace('\', '/'))'
ca_key_path = '$($keyDer.Replace('\', '/'))'
"@
[System.IO.File]::WriteAllText($configPath, $configText, (New-Object System.Text.UTF8Encoding($false)))
Get-Content $configPath
```

Expected: `config.toml` contains `bind_addr`, `port`, and the two absolute paths with forward slashes. If you reuse an existing directory instead of starting fresh, remove all of `ca-cert.der`, `ca-cert.pem`, and `ca-key.der` before starting the proxy so the DER, PEM, and key cannot get out of sync.

## Step 3: Build and install the gateway test fixture plugin

The `plugins/dexcord-gateway-test` fixture plugin proves harmless Gateway frame modification and suppression. Phoenix receives its server-to-client Gateway stream as compressed binary frames, which the proxy passes through without altering their frame type, so the fixture operates on client-to-server text frames:

- Client-to-server Heartbeat frames (`op: 1`, and Phoenix's `op: 40` QoS Heartbeat) get a `dexcord_test: true` marker field added. The connection remains valid; the modification is visible in the byte-length log line.
- The client-to-server session time-spent update (`op: 41`, sent by Phoenix on connect) is suppressed, as are `TYPING_START` dispatch frames if a client sends them. The client still logs in normally; the suppression is visible in the plugin's metadata log line.

From the repository root, build the plugin core module, componentize it, and validate the component:

```powershell
cargo build --manifest-path plugins/dexcord-gateway-test/Cargo.toml --target wasm32-unknown-unknown --release --locked
$outDir = 'plugins\dexcord-gateway-test\target\wasm32-unknown-unknown\release'
wasm-tools component new "$outDir\dexcord_gateway_test.wasm" -o "$outDir\dexcord_gateway_test.component.wasm"
wasm-tools validate "$outDir\dexcord_gateway_test.component.wasm"
```

Expected: the build succeeds and `wasm-tools validate` prints nothing with exit code `0`.

Find the `<Data>` path from `dexcli status` and install the plugin directory:

```powershell
$dataDir = '<Data path printed by dexcli status>'
$pluginDir = Join-Path $dataDir 'plugins\dexcord-gateway-test'
New-Item -ItemType Directory -Force $pluginDir | Out-Null
Copy-Item 'plugins\dexcord-gateway-test\dexcord-plugin.toml' $pluginDir -Force
Copy-Item "$outDir\dexcord_gateway_test.component.wasm" (Join-Path $pluginDir 'plugin.wasm') -Force
.\target\debug\dexcli.exe plugin info dexcord-gateway-test
```

Expected: `Name: dexcord-gateway-test`, `Capabilities: [Gateway]`, `Enabled: true`, and `Entry: dexcord_gateway_test::init`.

For the minimal proxy-only check, skip this plugin installation (or remove the plugin directory and use `--no-plugins`). Never leave the fixture plugin installed outside a validation run.

## Step 4: Start the proxy in safe mode

Open **PowerShell Terminal 1** and run the proxy with plugin loading enabled (omit `--no-plugins` so the gateway test fixture loads):

```powershell
$runDir = Join-Path $env:TEMP 'dexcord-phoenix-validation'
$configPath = Join-Path $runDir 'config.toml'
$env:RUST_LOG = 'debug'
.\target\debug\dexcli.exe --config $configPath proxy --bind 127.0.0.1 --port 8080
```

Expected output (timestamp/color formatting may differ):

- `Starting proxy on 127.0.0.1:8080 (plugins: enabled)`
- `Proxy server listening on 127.0.0.1:8080`
- With `RUST_LOG=debug`: `Plugin instantiated for proxy interception` for `dexcord-gateway-test`
- `dexcord-gateway-test: plugin initialized`

For the minimal proxy-only pass (no plugin), add `--no-plugins`; expected lines include `Running proxy without plugins (safe mode)` and no plugin messages.

Also verify the generated files exist:

```powershell
Get-ChildItem (Join-Path $env:TEMP 'dexcord-phoenix-validation') | Select-Object Name, Length
```

Expected: `ca-cert.der`, `ca-cert.pem`, and `ca-key.der`, plus `config.toml`. Keep Terminal 1 open; the proxy logs evidence here. Do not copy the CA private key anywhere.

## Step 5: Trust the CA for the current user only

In **PowerShell Terminal 2**, import the generated certificate into the current user's Root store and record its thumbprint for cleanup:

```powershell
$runDir = Join-Path $env:TEMP 'dexcord-phoenix-validation'
$cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2((Join-Path $runDir 'ca-cert.der'))
$thumb = $cert.Thumbprint
$thumb
$store = New-Object System.Security.Cryptography.X509Certificates.X509Store('Root', 'CurrentUser')
$store.Open('ReadWrite')
$store.Add($cert)
$store.Close()
Get-ChildItem 'Cert:\CurrentUser\Root' | Where-Object Thumbprint -eq $thumb | Format-Table Subject, Thumbprint
```

Expected: `Subject` shows `CN=Dexcord Proxy CA, O=Dexcord` and the generated thumbprint is listed. Confirm the Windows security warning if prompted. Do **not** install into `Cert:\LocalMachine\Root`.

Import `ca-cert.der`, which is the certificate the proxy actually loads; `ca-cert.pem` is only a convenience copy and is not rewritten if it already exists. If the proxy was restarted without its CA files, a new CA was generated; repeat this step with the new DER certificate and remove the old thumbprint.

## Step 6: Preflight proxy REST interception and CA trust

Still in Terminal 2, run a preflight request through the proxy. This verifies the CA is trusted by Windows and that the REST MITM path works before involving Phoenix:

```powershell
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$response = Invoke-WebRequest -UseBasicParsing -Proxy 'http://127.0.0.1:8080' -Uri 'https://discord.com/api/v10/gateway'
$response.StatusCode
```

Expected:

- PowerShell prints `200`.
- Terminal 1 shows debug lines for the `HTTP CONNECT request` to `discord.com`, `REST connection` (peer and host), and `REST request proxied` with method `GET`, host `discord.com`, path `/api/v10/gateway`, status `200`.

If the preflight fails with a certificate error, the CA is not trusted correctly; fix that before testing Phoenix. If the preflight succeeds, a later Phoenix TLS failure is specific to Phoenix (for example certificate pinning or a different trust store), not a general CA trust failure.

## Step 7: Launch Phoenix through the proxy

Quit any running Phoenix process first, then use one of these launch methods:

**Option A — command-line proxy flag (verified for Phoenix 2.0.101652 on 2026-12-16):**

```powershell
$phoenix = '<full path to the Discord Phoenix executable>'
Start-Process -FilePath $phoenix -ArgumentList '--proxy-server=http://127.0.0.1:8080'
```

`--proxy-server` worked for Phoenix `2.0.101652` and is also what `dexcli launch --no-native` passes. If no `HTTP CONNECT` logs appear in Terminal 1 after Phoenix starts, try Option B.

**Option B — Windows system proxy (temporary):**

1. Open **Settings → Network & Internet → Proxy → Manual proxy setup → Edit**.
2. Enable **Use a proxy server**, set address to `127.0.0.1` and port to `8080`, and save.
3. Launch Phoenix normally.
4. **Remember to turn the system proxy off during cleanup.**

The system proxy affects other applications while enabled. Non-Discord hosts are passed through the proxy as CONNECT tunnels, but revert the setting immediately after the test.

Log in with the secondary account, wait for the client to finish loading, and open a channel or a settings page to generate both Gateway and REST activity. Do not paste message content, tokens, or full request data into notes, screenshots, or chat.

## Step 8: Verify interception and capture evidence

Watch **Terminal 1** and record only the metadata described below.

Expected Gateway evidence:

- `HTTP CONNECT request` for a Discord host (`discord.com` or related domain).
- `Gateway connection` (peer and host) and `Gateway WebSocket tunnel established` (host and path; the query is omitted from the log line only).
- `Gateway frame` debug lines with `direction` (`c2s`/`s2c`), `kind`, `op`, `event` (for JSON text frames), and `bytes`. These lines contain no payload content; never expand or supplement them with payload/header captures.
- `dexcord-gateway-test: modified c2s op=40 bytes <before> -> <after>` (or `op=1` for a standard heartbeat client) within roughly one heartbeat interval after connecting (about 41 seconds; the added marker field makes the byte count larger). This proves Gateway frame modification.
- `dexcord-gateway-test: suppressed c2s op=41 bytes <n>` shortly after connecting and signing in (Phoenix sends the session time-spent update on connect). This proves Gateway frame suppression. `suppressed c2s event=TYPING_START bytes <n>` may also appear if a client sends typing over the Gateway (Phoenix itself uses the REST typing endpoint).

Expected REST evidence:

- `REST connection` (peer and host) and `REST request proxied` (`method`, `host`, `path` with the query stripped, and `status`).
- A normal status such as `200` for client requests.
- Record only method, host, and status for REST evidence unless the path is redacted. Path segments can contain channel/guild/user IDs or webhook tokens; never record full webhook URLs.

Pass criteria (the two plugin criteria are blocked while [plugin loading is broken](plugin-api.md#current-status)):

- Proxy logs show Phoenix traffic for both Gateway and REST paths.
- At least one Gateway frame metadata line is observed (normally both directions after login; at minimum record which directions were seen).
- Gateway frame modification evidence is observed (`modified c2s op=40 ...` or `op=1`).
- Gateway frame suppression evidence is observed (`suppressed c2s op=41 ...` or `suppressed c2s event=TYPING_START ...`), or the run is recorded as partially blocked if the event cannot be triggered.
- Phoenix remains logged in and functional while traffic passes through the proxy.
- Preflight succeeded without disabling TLS verification anywhere.
- No token, password, message content, attachment, or raw header/body data was saved.

If an error line contains a full URL with query parameters or any unexpected sensitive text, do not copy it; record only the error type and redact it.

## Step 9: Verify automated safe-mode launch

This checks the `dexcli launch --no-native` flow: a separate proxy child process plus Phoenix started with `--proxy-server`.

1. Quit Phoenix (or close its window).
2. Stop the manual proxy in Terminal 1 with `Ctrl+C`.
3. Confirm port `8080` is free:

```powershell
Get-NetTCPConnection -LocalPort 8080 -State Listen -ErrorAction SilentlyContinue
```

4. From the repository root, start the automated flow. The persistent CA files from Step 2 are reused, so CA trust from Step 5 remains valid:

```powershell
$runDir = Join-Path $env:TEMP 'dexcord-phoenix-validation'
$configPath = Join-Path $runDir 'config.toml'
$env:RUST_LOG = 'debug'
$phoenix = '<full path to the Discord Phoenix executable>'
.\target\debug\dexcli.exe --config $configPath launch --no-native --discord-path $phoenix
```

Expected output:

- `Starting proxy process` followed by the proxy child's startup lines and `Proxy server listening on 127.0.0.1:8080`
- `Launching Discord Phoenix` with `argument=--proxy-server=http://127.0.0.1:8080`
- Phoenix starts and logs in through the proxy; the same CONNECT, Gateway, REST, and plugin log lines appear in this terminal.
- Closing Phoenix causes `Stopped proxy and Discord.` and the proxy process exits.
- `Get-NetTCPConnection -LocalPort 8080 -State Listen -ErrorAction SilentlyContinue` prints nothing after the command returns.

Repeat once with `--no-plugins` to confirm minimal safe mode starts the proxy without loading the fixture plugin.

## Failure triage

| Symptom | What to check |
|---|---|
| Proxy exit or `Address already in use` | Port `8080` is occupied. Stop the other listener or choose another port and update both the proxy command and Phoenix/system proxy setting. |
| `launch` cannot find Phoenix | Pass `--discord-path <path to phoenix-*\Discord.exe>` or set `proxy.discord_path` in `config.toml`; confirm `%LOCALAPPDATA%\Discord\phoenix-*\Discord.exe` exists. |
| `launch` timed out waiting for proxy | Check the child proxy lines printed before the timeout, port conflicts, and config validity. |
| No `HTTP CONNECT` or gateway/REST lines after launching Phoenix | Phoenix is not using the proxy. Confirm the proxy is still listening, check the launch flag/system proxy, and try Option B. Record which launch method was used. |
| Preflight certificate error | CA trust failed. Verify the thumbprint in `Cert:\CurrentUser\Root` matches the current `ca-cert.der`; restart from a fresh validation directory if the CA was regenerated. |
| Preflight succeeds, but Phoenix fails TLS right after CONNECT | Phoenix-specific trust or certificate pinning. Record the exact error type/code from Phoenix and the matching proxy connection error (redacted), and mark pinning as blocking/inconclusive. Do not disable verification or patch Phoenix. |
| `Gateway connection` appears but no `Gateway frame` lines | Confirm `RUST_LOG=debug` was set in Terminal 1 before starting the proxy; wait for login to complete; check for read errors or disconnects in the proxy log. |
| Plugin load error mentioning component/instantiation | The plugin needs a Component Model component. Re-run the `wasm-tools component new` and `wasm-tools validate` steps, confirm the installed `plugin.wasm` is the component (header starts `00 61 73 6d 0d 00 01 00`), and confirm the manifest is in `<Data>\plugins\dexcord-gateway-test\`. |
| No plugin modification/suppression lines | Confirm the proxy was started without `--no-plugins`, `dexcli plugin info dexcord-gateway-test` reports the plugin, and `RUST_LOG` is at least `info`. `c2s op=41` suppression appears on connect/login; wait for a heartbeat (about 41 seconds) for `c2s op=40` (or `op=1`) modification. Server-to-client frames are compressed binary and are passed through unchanged. |
| Gateway tunnel fails upstream | Check network/VPN/proxy environment, system time (certificate validity is 2025–2035 for the CA and 2025–2028 for leaves), and the exact upstream error line. |
| REST requests fail or hang | Record method, host, status/error type, and only a redacted path if needed; check whether the client still works without the proxy. |
| Phoenix does not accept `--proxy-server` | Use the temporary Windows system proxy option (or record that proxy routing could not be established). |
| Logger plugin load error mentioning component/instantiation | The installed file is the core module. Convert it with `wasm-tools component new` and install the resulting `.component.wasm` as `plugin.wasm` (see [Building](plugin-api.md#building)). |

## Cleanup

Perform these steps even if validation fails:

1. Quit Phoenix.
2. Stop the proxy in Terminal 1 with `Ctrl+C` (or let `dexcli launch` stop it when Phoenix exits).
3. Revert the Windows system proxy if you enabled Option B.
4. Remove the temporary CA from the current user's Root store using the thumbprint saved in Step 5:

```powershell
$thumb = '<thumbprint from Step 5>'
Get-ChildItem 'Cert:\CurrentUser\Root' | Where-Object Thumbprint -eq $thumb | Remove-Item -Force
Get-ChildItem 'Cert:\CurrentUser\Root' | Where-Object Thumbprint -eq $thumb
```

The last command should print nothing. Also remove the validation directory, which contains the temporary CA private key:

```powershell
Remove-Item -Recurse -Force (Join-Path $env:TEMP 'dexcord-phoenix-validation')
```

5. Remove the test fixture plugin from the Dexcord data directory so it cannot be loaded outside a validation run:

```powershell
$dataDir = '<Data path printed by dexcli status>'
Remove-Item -Recurse -Force (Join-Path $dataDir 'plugins\dexcord-gateway-test') -ErrorAction SilentlyContinue
```

6. Delete the JSON log lines created by this run in the data directory's `logs\dexcord.log` (the `Data:` path is shown by `dexcli status`). Because `RUST_LOG=debug` also applies to this file, do not leave it behind. If the file existed before the test, delete only this run's lines or move the file aside before testing and restore it afterward:

```powershell
$dataDir = '<Data path printed by dexcli status>'
Remove-Item -Force (Join-Path $dataDir 'logs\dexcord.log')
```

7. Launch Phoenix normally (without proxy flag and without system proxy) and confirm the unmodified client starts and logs in. This verifies the safe-mode recovery path.

## Recording the result

Save notes in the temporary validation directory before deleting it, or in another untracked location. Do not commit tokens, raw logs, screenshots with message content, or CA private keys. Use this template:

```markdown
# Phoenix Validation Notes

- Date (UTC):
- Maintainer:
- Dexcord commit:
- Windows version:
- Phoenix version:
- Launch method: command-line `--proxy-server` / Windows system proxy / other
- CA thumbprint:
- Proxy listener started (`127.0.0.1:8080`): yes/no
- CA files generated and CA trusted in CurrentUser Root: yes/no
- Preflight `GET https://discord.com/api/v10/gateway` status: 200 / error type
- Gateway CONNECT observed: yes/no
- Gateway connection / tunnel established observed: yes/no
- Gateway frame metadata observed (directions, op/event names, counts only): ...
- Gateway test fixture plugin loaded: yes/no
- Gateway frame modification observed (`c2s op=40`/`op=1` byte counts before -> after): yes/no
- Gateway frame suppression observed (`c2s op=41` byte count, and/or `TYPING_START`): yes/no
- REST connection / request proxied observed (methods, hosts, status codes only; any path redacted): ...
- Phoenix stayed functional and logged in: yes/no
- Certificate pinning check: preflight pass/fail; Phoenix connects/TLS failure; conclusion
- Automated `dexcli launch --no-native` check (proxy child start, `--proxy-server`, clean stop): yes/no
- Minimal `--no-plugins` safe mode check: yes/no
- Privacy check: no tokens, webhook URLs, message content, raw paths with IDs, headers, or bodies recorded; debug log deleted and fixture plugin removed: yes/no
- Safe mode after cleanup (normal Phoenix launch works): yes/no
- Result: PASS / PASS WITH GAPS / FAIL
- Milestone 1 acceptance: complete / blocked (reason) / fail
- Follow-up issues:
```

Only after a passing run should the README compatibility table and Milestone 1 checkboxes be updated. If any acceptance item fails or remains blocked, record Milestone 1 as **blocked** with the reason.
