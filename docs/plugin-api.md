# Dexcord Plugin API

## Overview

Plugins are WebAssembly **Component Model** components (`.wasm`) using the **WASM Component Model** with WIT interfaces. They run in a sandboxed Wasmtime runtime with capability-based security, per-plugin fuel limits, and trap isolation.

The contract is defined in `crates/dexplugin/wit/dexcord-plugin.wit`:

- Package: `dexcord:plugin@0.1.0`
- Host imports: `log`, `settings` (always available), plus `storage`, `timers`, `http`, `websocket` (manifest capability `web-socket`), `ui`, and `native` (the last two only in native mode) when the matching capability is declared
- Host-called exports: `init`, `on-gateway-message`, `on-rest-request`, `on-rest-response`

## Current Status

- The runtime (`dexplugin::runtime`) uses Wasmtime's Component Model API with async support and fuel metering.
- The bundled `dexcord-logger` plugin implements the WIT `Guest` trait with `wit-bindgen`. Building it with `cargo build --target wasm32-unknown-unknown --release` produces a core WebAssembly module, which is then converted to a **validated Component Model component** using `wasm-tools component new` and `wasm-tools validate`. CI builds and validates both `dexcord-logger` and `dexcord-gateway-test` component artifacts.
- `plugins/dexcord-gateway-test/` is the loadable Component Model fixture plugin used for real Phoenix validation. It builds as a core module, is converted with `wasm-tools component new`, validated with `wasm-tools validate`, and can be loaded by `dexplugin`/`dexproxy` (see [Building](#building)). CI builds and validates its component artifact and runs `cargo-deny` on its workspace.
- `plugins/dexcord-no-analytics/` is a `rest` plugin that replaces the bodies of Discord's `/science` and `/metrics` uploads with empty ones; each of the two is a setting. It is tested through the proxy interceptor but not yet against real Discord.
- `plugins/dexcord-theme/` and `plugins/dexcord-ui-hider/` are early `extern "C" fn init` stubs without WIT bindings; they are not loadable Component Model plugins yet.
- The `ui` and `native` capabilities have WIT interfaces and are registered when the native layer is active, but every host function is a stub: it does nothing and returns `0`, `false`, or an error envelope. Plugins cannot draw UI or access memory yet.
- `dexcli proxy` and `launch` load every enabled plugin that has the `gateway` or `rest` capability; a plugin that fails to instantiate is logged and skipped.
- A running proxy looks at the plugin and settings directories every two seconds and, once they have stayed the same that long, applies what changed: enabled or disabled, installed, removed or reconfigured. Only changed plugins restart; what such a plugin held in memory is gone. If the new version cannot start, the running one stays.
- A plugin that traps is restarted on its next event, keeping its settings and storage, and is left stopped after three failures in a row. The event that trapped it passes through unchanged. Each event gets 500 units of fuel per byte (at most 2,000,000,000) on top of the fixed budget.

## Plugin Structure

```
plugins/dexcord-logger/
├── Cargo.toml                  # Standalone workspace, cdylib, wit-bindgen dependencies
├── build.rs                    # Generates Rust bindings from the plugin's WIT world
├── src/lib.rs                  # Plugin entry point and WIT Guest implementation
├── dexcord-plugin.toml         # Manifest
└── wit/
    ├── dexcord-logger.wit      # Plugin world
    └── dexcord-plugin/         # Copy of the host contract used during build
        └── dexcord-plugin.wit
```

The Component Model fixture `plugins/dexcord-gateway-test/` follows the same layout with a `gateway-test` world (`wit/dexcord-gateway-test.wit` and the copied `dexcord-plugin.wit` contract). It imports `log` only.

There is no separate `settings.schema.json`; the settings schema lives in the manifest as a JSON Schema subset expressed in TOML.

## Manifest

The manifest file is `dexcord-plugin.toml`. Field names, defaults, and validation come from `dexplugin::manifest::PluginManifest`:

| Field | Required | Default | Notes |
|-------|----------|---------|-------|
| `name` | Yes | — | Non-empty unique identifier; kebab-case recommended |
| `version` | Yes | — | Semantic version, validated |
| `description` | Yes | — | Required human-readable description (must be present in TOML; not length-validated) |
| `author` | No | — | Optional metadata |
| `repository` | No | — | Optional URL; a GitHub one enables the [update check](#update-check) |
| `capabilities` | No | `[]` | Serde kebab-case capability names: `gateway`, `rest`, `ui`, `native`, `http`, `storage`, `timers`, `web-socket` (the WIT interface name remains `websocket`) |
| `entry` | No | `"init"` | Runtime uses the final `::` segment as the WIT export name (`"my_plugin::init"` → `"init"`) |
| `wasm_file` | No | — | Optional explicit component file name; otherwise the loader tries `plugin.wasm`, `<name>.wasm`, and `<name_with_underscores>.wasm` |
| `min_api_version` | No | `"0.1.0"` | Inclusive lower bound (`api >= min`) |
| `max_api_version` | No | — | Optional exclusive upper bound (`api < max`) |
| `enabled_by_default` | No | `true` | Auto-enable on install |
| `settings_schema` | No | — | JSON Schema subset as a TOML table/inline table |
| `settings_version` | No | `1` | Raise when stored settings must be migrated; see below |
| `default_settings` | No | — | Optional defaults table |

Example:

```toml
name = "my-plugin"
version = "0.1.0"
description = "Does something useful"
author = "Your Name"
repository = "https://github.com/example/my-plugin"
capabilities = ["gateway", "rest"]
entry = "my_plugin::init"
min_api_version = "0.1.0"
# max_api_version = "0.2.0"
enabled_by_default = true
# wasm_file = "my_plugin.wasm"
# default_settings = {}

[settings_schema]
type = "object"
additionalProperties = false

[settings_schema.properties.some_setting]
type = "string"
default = "value"
```

### Settings

Every property of `settings_schema` is one setting. Its value is the stored one, else the one in `default_settings`, else the property's own `default`. A plugin reads it with `settings.get`: strings as they are, everything else as JSON (`"true"`, `"3"`). Values are stored in `plugin-settings/<name>.json` in the data directory and read by the proxy when it starts and whenever they change.

The in-client menu offers a settings page for a plugin with at least one property, labelled with the property's `title` (or its name):

| Property | Control |
|----------|---------|
| `type = "boolean"` | switch |
| `enum` | button that steps through the values |
| `type = "integer"` with `minimum` and `maximum` | `-` / `+` |
| anything else | shown, edited in the settings file |

When the stored settings are older than `settings_version`, loading keeps the stored values, adds new defaults, drops keys a schema with `additionalProperties = false` no longer declares, and keeps the previous file as `<name>.json.bak`. If the result does not satisfy the schema, the file is left unchanged and an error is logged.

The manifest is parsed as TOML. YAML syntax inside a TOML value is invalid. Supported settings-schema keywords are `type`, `properties`, `required`, `additionalProperties`, `items`, `enum`, `minimum`, `maximum`, `minLength`, and `maxLength`.

### Update Check

`dexcli plugin updates` compares each installed plugin's `version` with the tag of the latest release of its `repository` (`1.2.0` or `v1.2.0`) and prints the release page of a newer one. Only `https://github.com/<owner>/<name>` repositories are asked. Nothing is downloaded or installed. To have the proxy log newer versions when it starts, set in `config.toml`:

```toml
[plugins]
check_updates = true
```

A repository that holds several plugins has one latest release, so their versions must move together.

### API Versioning

- The runtime ships WIT version `0.1.0` (`dexplugin::runtime::WIT_VERSION`).
- `min_api_version` is inclusive: `api >= min_api_version`.
- `max_api_version` is exclusive: `api < max_api_version`.
- Missing or invalid semantic versions fail validation or compatibility checks.

## Capabilities

| Capability | Description | Layer | Risk | Runtime status |
|------------|-------------|-------|------|----------------|
| `gateway` | Read, modify, or suppress Gateway WebSocket frames | Proxy | Low | Host-backed; plugin proxies invoke `on-gateway-message` if present (see export gating note below) |
| `rest` | Read or modify REST requests/responses | Proxy | Low | Host-backed; plugin proxies invoke REST exports if present (see export gating note below) |
| `http` | External HTTP requests | Proxy | Low | WIT import registered; returns `{"error"}` because transport is not wired |
| `storage` | Key-value storage | Both | Low | WIT import registered; per-instance in-memory map |
| `timers` | Clock access (`now-millis`) | Both | Low | WIT import registered |
| `web-socket` | External WebSocket connections | Proxy | Medium | WIT import registered; returns `{"error"}` because transport is not wired |
| `ui` | Inject GPUI elements | Native | High | WIT interface `ui` registered in native mode; all functions are stubs |
| `native` | Direct FFI access | Native | Critical | WIT interface `native` registered in native mode; all functions are stubs |

`log` and `settings` are always available and do not require a capability. The runtime registers only the host-import interfaces matching declared capabilities, so a plugin that imports an undeclared interface fails instantiation.

Plugins that declare `ui` or `native` are rejected when `RuntimeOptions::native_enabled` is `false` (safe/proxy mode). `PluginProxyInterceptor` skips plugins that have neither `gateway` nor `rest`, and skips plugins that require native capabilities.

**Export gating limitation**: host *imports* are gated by declared capabilities at linker construction, but host-called exports are selected only by whether the plugin has the export and has at least one of `gateway`/`rest` in its manifest. There is currently no per-export capability check: a plugin declaring only `rest` that also exports `on-gateway-message` will still receive Gateway frames. Do not rely on per-export capability isolation yet.

## WIT Contract

Full contract: `crates/dexplugin/wit/dexcord-plugin.wit`.

```wit
package dexcord:plugin@0.1.0;

interface log {
  // level: 0=trace, 1=debug, 2=info, 3=warn, 4=error
  log: func(level: u32, message: string);
}

interface settings {
  get: func(key: string) -> string;
  set: func(key: string, value: string);
}

interface storage {
  get: func(key: string) -> string;
  set: func(key: string, value: string);
  delete: func(key: string);
}

interface timers {
  now-millis: func() -> u64;
}

interface http {
  request: func(request: string) -> string;
}

interface websocket {
  connect: func(url: string) -> string;
  send: func(id: string, payload: string) -> string;
  close: func(id: string);
}

interface ui {
  div-new: func() -> u64;
  div-set-text: func(div: u64, text: string);
  div-add-child: func(div: u64, child: u64);
  div-into-any-element: func(div: u64) -> u64;
  registry-insert: func(registry: string, element: u64);
  registry-remove: func(registry: string, element: u64);
}

interface native {
  call: func(name: string, args: string) -> string;
  get-function-address: func(name: string) -> u64;
  read-memory: func(address: u64, size: u32) -> string;
  write-memory: func(address: u64, data: string) -> bool;
}

world plugin {
  import log;
  import settings;
  import storage;
  import timers;
  import http;
  import websocket;
  import ui;
  import native;

  export init: func();
  export on-gateway-message: func(direction: string, payload: string) -> string;
  export on-rest-request: func(request-json: string) -> string;
  export on-rest-response: func(response-json: string) -> string;
}
```

### Host Interface Behaviour

- **`log`**: levels `0`=trace, `1`=debug, `2`=info, `3`=warn, `4`=error (other values map to error). Messages are truncated at 8 KiB. Never log tokens or message content.
- **`settings`**: plugin-scoped string key/value map; missing keys return an empty string. The proxy fills it from the stored settings when it starts a plugin (see [Settings](#settings)); what a plugin writes with `set` stays in memory and is not persisted.
- **`storage`**: same string key/value semantics plus `delete`, gated by the `storage` capability.
- **`timers`**: `now-millis` returns milliseconds since the Unix epoch.
- **`http`**: per the WIT comment, the request envelope is JSON `{"method","url","headers","body"}` and the response envelope is `{"status","headers","body"}` or `{"error"}`. In the current build the transport is not wired, so calls return an error envelope (`{"error": ...}`).
- **`websocket`**: `connect`/`send` return JSON envelopes; in the current build the transport is not wired and calls return `{"error": ...}`. `close` is a no-op.
- **`ui`**: Intended for native UI injection (requires `ui` capability and native layer): `div-new`, `div-set-text`, `div-add-child`, `div-into-any-element`, `registry-insert`, `registry-remove`. **Not wired yet**: `div-new` and `div-into-any-element` return `0` and the other calls do nothing.
- **`native`**: Intended for direct FFI access (requires `native` capability and native layer): `call`, `get-function-address`, `read-memory`, `write-memory`. **Not wired yet**: `call` and `read-memory` return an error envelope, `get-function-address` returns `0`, and `write-memory` returns `false`. Once wired it will be able to crash Discord.

## Entry Point and Exports

The runtime looks up the manifest `entry` export (default `init`) and calls it once after instantiation. The call is fuel-metered and traps are reported as `DexError::Plugin`.

### Gateway Interception

`on-gateway-message(direction, payload) -> string` is called for each frame when the plugin has the `on-gateway-message` export and was instantiated by the proxy interceptor (which requires at least one of `gateway` or `rest`; it is not re-checked against the specific export):

- `direction` is `"c2s"` (client to server) or `"s2c"` (server to client).
- `payload` is text for WebSocket text frames and base64 for binary/ping/pong frames; close/frame messages bypass plugin interception.
- Return the (possibly modified) payload, or an empty string to suppress a text frame. For binary/ping/pong frames an empty result leaves the frame unchanged (an empty payload is also encoded as an empty string).
- The proxy handler preserves the original frame type: text results are sent as text frames, and binary/ping/pong results are base64-decoded back to their original frame kind. Invalid base64 for a binary/ping/pong result is logged and the frame is left at the state produced by earlier plugins.
- A plugin trap or error is logged and the frame continues with the remaining plugins.

### REST Interception

`on-rest-request(request-json)` and `on-rest-response(response-json)` are called when the plugin exports them and was instantiated by the proxy interceptor (at least one of `gateway` or `rest` declared; per-export capability is not re-checked). Return the modified JSON envelope, or an empty string to leave it unchanged.

Request envelope (JSON):

```json
{
  "method": "GET",
  "uri": "/api/v10/users/@me",
  "host": "discord.com",
  "headers": { "authorization": "..." },
  "body": "<base64>"
}
```

Response envelope (JSON):

```json
{
  "status": 200,
  "reason": "OK",
  "headers": { "content-type": "application/json" },
  "body": "<base64>"
}
```

Headers are serialized as string maps (only valid UTF-8 header values are forwarded). Request/response bodies are base64-encoded. No real Discord message or token data should be logged.

## Rust Plugin Implementation (wit-bindgen Flow)

Plugins use `wit-bindgen` macros (`Guest` trait) and a `build.rs` that compiles the plugin WIT world. The bundled logger's `build.rs` parses `wit/` and generates `generated.rs` for the `logger` world.

Declare `wit-bindgen` with `default-features = false, features = ["macros", "realloc"]`: its default `std` feature clashes with the `#[panic_handler]` of a `no_std` plugin. Keep the `wit-bindgen*` and `wit-parser` crates on matching releases.

Skeleton (`src/lib.rs`):

```rust
#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::format;

#[global_allocator]
static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

use generated::{Guest, export};
use generated::dexcord::plugin::log;

struct MyPlugin;

impl Guest for MyPlugin {
    fn init() {
        log::log(2, "my-plugin: initialized");
    }

    fn on_gateway_message(direction: String, payload: String) -> String {
        // Log metadata only; never log payload content or tokens.
        log::log(2, &format!("my-plugin: gateway [{}] {} bytes", direction, payload.len()));
        payload
    }
}

export!(MyPlugin with_types_in generated);
```

The plugin's WIT world only needs the imports and exports it actually uses, for example:

```wit
package dexcord:logger@0.1.0;

use dexcord:plugin/log@0.1.0;
use dexcord:plugin/settings@0.1.0;

world logger {
    import log;
    import settings;

    export init: func();
    export on-gateway-message: func(direction: string, payload: string) -> string;
}
```

## Example: Logger Plugin

`plugins/dexcord-logger/` is the reference implementation:

- `capabilities = ["gateway"]`, `entry = "dexcord_logger::init"`, `min_api_version = "0.1.0"`.
- On init, logs `"dexcord-logger: plugin initialized"`.
- On each gateway frame, logs only direction and byte length (never payload content) and returns the payload unchanged.
- Build script uses `wit-bindgen-core`, `wit-bindgen-rust` and `wit-parser` to generate bindings for the `logger` world.

Do not copy logging patterns that include message content, tokens, or raw payloads.

## Building

Plugins build as `wasm32-unknown-unknown` core modules and must be converted into Component Model components before `PluginRuntime`/`PluginLoader` can load them.

Both `plugins/dexcord-gateway-test` and `plugins/dexcord-logger` demonstrate the full build-to-component flow (`wasm-tools` `1.264.0` is installed in CI):

```powershell
# Build gateway-test component
cargo build --manifest-path plugins/dexcord-gateway-test/Cargo.toml --target wasm32-unknown-unknown --release --locked
$out = 'plugins\dexcord-gateway-test\target\wasm32-unknown-unknown\release'
wasm-tools component new "$out\dexcord_gateway_test.wasm" -o "$out\dexcord_gateway_test.component.wasm"
wasm-tools validate "$out\dexcord_gateway_test.component.wasm"

# Build logger component
cargo build --manifest-path plugins/dexcord-logger/Cargo.toml --target wasm32-unknown-unknown --release --locked
$out = 'plugins\dexcord-logger\target\wasm32-unknown-unknown\release'
wasm-tools component new "$out\dexcord_logger.wasm" -o "$out\dexcord_logger.component.wasm"
wasm-tools validate "$out\dexcord_logger.component.wasm"
```

Output: core modules (`dexcord_gateway_test.wasm`, `dexcord_logger.wasm`) and validated Component Model components (`dexcord_gateway_test.component.wasm`, `dexcord_logger.component.wasm`, header `00 61 73 6d 0d 00 01 00`). Install a locally built component as `plugin.wasm` beside `dexcord-plugin.toml` under `<Data>\plugins\<name>\`; see [docs/phoenix-validation.md](phoenix-validation.md) for the real-client validation setup.

CI builds and validates both plugin components. The `dexcli plugin install` command copies the manifest and component `.wasm` to the data directory for local use.

## Distribution

The intended flow is:

1. Build a Component Model `.wasm` file
2. Publish a release containing `dexcord-plugin.toml` and the `.wasm`
3. Install through the CLI using `dexcli plugin install <path-to-plugin-dir>` (implemented); copies the manifest and component to the plugins data directory. The component must be in that directory as `plugin.wasm`, `<name>.wasm`, `<name_with_underscores>.wasm` or the manifest's `wasm_file`; copy the build output there first
4. Dexcord validates manifest, capabilities, and compatibility

Auto-update check for plugins (GitHub releases) is planned for Milestone 4.

## Testing

Run the committed test suite from the repository root:

```bash
cargo test --manifest-path dev/Cargo.toml
```

Runtime tests build in-memory WAT components and exercise the WIT contract, capability gating, fuel limits, settings/storage, and trap isolation. Proxy interceptor tests cover Gateway frame modification, suppression, and binary frame-kind preservation; real-client validation of the fixture plugin is documented in [docs/phoenix-validation.md](phoenix-validation.md). There is no stand-in fake Discord gateway; proxy tests use local mock upstream servers.

## Plugin UI (proposal, not implemented)

The `ui` and `native` interfaces cannot be built as written, and `dexcord-theme`, `dexcord-ui-hider` and a message editor wait on what replaces them. This section is a proposal awaiting a maintainer decision.

What the verified build allows:

- GPUI's element builders are inlined, so there is no `div` to create. Dexcord draws its menu from quads.
- A primitive cannot be added or dropped while Discord draws a frame (it corrupts GPUI's view cache and crashes), and a primitive does not say which element it belongs to.
- Plugins run in the proxy process, not inside Discord.

Proposal:

1. **Plugins declare data, Dexcord draws it.** A plugin never gets an element, an address or memory. Settings pages already work this way (see [Settings](#settings)).
2. **Remove `ui` and `native` from the WIT contract.** Every function is a stub today, and `native.read-memory`/`write-memory` would undo the sandbox. This changes the contract, so it needs a new WIT version.
3. **Themes stay data files** (`themes/*.json`), and the `dexcord-theme` stub is deleted.
4. **Delete `dexcord-ui-hider`.** There is no safe way to find or remove one element.
5. **A message editor needs no UI**: it is a `rest` plugin that rewrites the body of a message the user is sending, for example with the user's own text replacements. It holds content in memory only, never logs it, and never sends anything by itself.

