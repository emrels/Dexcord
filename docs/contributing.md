# Contributing to Dexcord

## Getting Started

1. **Read the docs**: `README.md`, `docs/architecture.md`, `docs/plugin-api.md`, `docs/threat-model.md`
2. **Install prerequisites**:
   - Windows 10/11 (x64)
   - Discord Phoenix installed (Canary/PTB/Stable) for real-client validation
   - Rust (via `rustup`, toolchain pinned in `rust-toolchain.toml`)
   - Visual Studio Build Tools 2022 or newer with the MSVC C++ toolchain (for `wasmtime` and native code; verified locally with Visual Studio 2026)
   - PowerShell 5.1 or newer (for `dev/check.ps1`)
   - For plugin/WASM work: the `wasm32-unknown-unknown` Rust target (`rustup target add wasm32-unknown-unknown`) and `wasm-tools` (`1.264.0` is used in CI) for componentizing core modules
   - For the plugin API types: Node.js, to run TypeScript through `npx`
   - For the script engine (`crates/dexjs`): the `wasm32-wasip1` target and `wasm-tools`. `dev/build-js.ps1` downloads the WASI SDK (about 650 MB) to `%LOCALAPPDATA%\dexcord-build` once and checks its digest; set `WASI_SDK` to use one of your own. Then `DEXCORD_JS_ENGINE=<repo>\target\dexjs.wasm cargo test --manifest-path dev/Cargo.toml script_ -- --include-ignored` runs the script plugin tests
3. **Clone and build**:
   ```bash
   git clone https://github.com/emrels/Dexcord
   cd Dexcord
   cargo build --workspace
   ```

## Windows Development Notes

- The MSVC linker (`link.exe`) must be available in the shell. If it is not found, run commands from an x64 Native Tools Command Prompt for Visual Studio, or call the `vcvars64.bat` script from your Visual Studio installation (usually under `VC\Auxiliary\Build\`) before building.
- Some systems block local PowerShell scripts through the execution policy. Run the quality gate with:
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\dev\check.ps1
  ```
  or allow scripts for the current session only:
  ```powershell
  Set-ExecutionPolicy -Scope Process Bypass
  ```
- Cargo never removes what older builds left, and the workspaces (the root, `dev/`, `crates/dexjs`, each plugin) each have a `target/` of their own. When they grow too large, delete them or run `cargo clean` in each; the next build makes them again. Only the root `target/dexjs.wasm` needs `dev/build-js.ps1` to come back.
- The committed test suite in `dev/tests/` must run without the local-only `dev/fixtures/` and `dev/tools/` directories; see [Repository Layout Rules](#repository-layout-rules).

## Development Workflow

### Branch Strategy (GitHub Flow)

- `main` is always buildable and deployable
- Create feature branches from `main`: `feat/...`, `fix/...`, `refactor/...`, `docs/...`, `chore/...`
- Branch names must describe the actual change, not internal phase or tracking numbers
- Never commit directly to `main`
- Trivial fixes (typos, few lines, no design choice): branch → do → check → commit → ask for merge
- Non-trivial work: create branch → write the plan in the pull request or issue → get approval → implement in logical commits

### Quality Gate

**Every change must pass `dev/check.ps1`:**

```powershell
.\dev\check.ps1
```

This runs:

1. `cargo fmt --check --all` - formatting
2. `cargo clippy --all-targets -- -D warnings` - linting
3. `cargo build --workspace` - build product
4. `cargo test --manifest-path dev/Cargo.toml` - tests

**Never weaken, skip, or silence a check to make it pass.**

So that the computer stays usable meanwhile, the script runs below normal priority with fewer compilers and tests at once than cargo would (it leaves two cores free and caps the number by free memory, but never runs fewer than two). `-FullSpeed` turns this off, as does running in CI; `CARGO_BUILD_JOBS` and `RUST_TEST_THREADS` set by you are kept.

### Continuous Integration

GitHub Actions workflows under `.github/workflows/`. The Windows build jobs of CI and coverage keep compiled dependencies between runs with `Swatinem/rust-cache`; releases build from scratch:

| Workflow | Trigger | Runs On | Description |
|----------|---------|---------|-------------|
| `ci.yml` | push/PR to main | windows-latest, ubuntu-latest | Quality gate (fmt, clippy, build, test) + Dependency audit (cargo-deny) + Plugin Wasm checks |
| `coverage.yml` | push/PR to main, manual | windows-latest | Code coverage via `cargo-llvm-cov` on `dev/` workspace; uploads to Codecov and as artifact |
| `release.yml` | manual (`workflow_dispatch`) | windows-latest | Semantic version release: bumps versions, tags, builds the download, creates GitHub Release with notes |

**CI (`ci.yml`)** runs the same formatting, Clippy, build, and test commands as `dev/check.ps1` on `windows-latest`, type-checks the plugin API types, their examples and the JavaScript plugins with TypeScript (`tsc -p crates/dexplugin/api`), and has two additional jobs:

- **Dependency audit**: `cargo-deny` (via `EmbarkStudios/cargo-deny-action@v2`) checks advisories, bans, sources, and licenses for `Cargo.toml`, `dev/Cargo.toml`, `plugins/dexcord-logger/Cargo.toml`, `plugins/dexcord-message-editor/Cargo.toml`, `plugins/dexcord-gateway-test/Cargo.toml`, `plugins/dexcord-no-analytics/Cargo.toml`, `plugins/dexcord-panel/Cargo.toml`, `crates/dexjs/Cargo.toml`, `plugins/dexcord-theme/Cargo.toml`, and `plugins/dexcord-ui-hider/Cargo.toml` with `.github/deny.toml`. The license allowlist is compatible with Dexcord's GPL-3.0-only license.
- **Plugin Wasm checks**: builds `plugins/dexcord-logger`, `plugins/dexcord-gateway-test`, `plugins/dexcord-no-analytics`, `plugins/dexcord-panel` and `plugins/dexcord-message-editor` for `wasm32-unknown-unknown --release --locked`, installs `wasm-tools` `1.264.0`, converts each core module with `wasm-tools component new`, runs `wasm-tools validate`, and asserts each output has the Component Model header (`00 61 73 6d 0d 00 01 00`). The built components are then loaded by dev tests to verify c2s modification/suppression, pass-through behavior, logger functionality, a button press through the UI pipe. It also builds and lints the script engine with `dev/build-js.ps1 -Lint` and runs the script plugin tests against it.

**Coverage (`coverage.yml`)** runs `cargo-llvm-cov` on the `dev/` test workspace, generates LCOV and HTML reports, uploads to Codecov (if `CODECOV_TOKEN` secret is configured), and posts a coverage summary comment on PRs.

**Release (`release.yml`)** is manually triggered with a version input (semver, e.g., `0.1.0`, `1.0.0-rc.1`). It:
1. Runs the full quality gate
2. Sets the version with `dev/set-version.ps1`: the workspace, what its crates require of each other, every plugin's crate and the lock files (a `dexcord-plugin.toml` keeps its own version)
3. Commits and tags `v<version>`
4. Builds the script engine, then the download with `dev/package.ps1`
5. Pushes the commit and the tag to `main`, both or neither
6. Creates a GitHub Release with the download and GitHub's notes of the merged pull requests; a version with a `-` is a prerelease

The download, `dexcord-v<version>-windows-x64.zip`, holds `dexcli.exe`, `dexhost.dll`, `dexjs.wasm`, the license, the example plugin and a `START-HERE.txt`. Its programs carry the C runtime, so they need nothing installed. To build and try one locally (it goes to `target/package/`):

```powershell
powershell -ExecutionPolicy Bypass -File dev/build-js.ps1
powershell -ExecutionPolicy Bypass -File dev/package.ps1 -Version 0.1.0
```

`dev/check.ps1` omits dependency audit, Wasm checks, the plugin API type check, and coverage because they require extra tools (`cargo-deny`, `wasm-tools`, `cargo-llvm-cov`, Node.js) not in the default toolchain. Run equivalent checks locally when changing dependencies or plugins: The type check is `npx -p typescript@5.9.3 tsc -p crates/dexplugin/api`.

```powershell
cargo deny --manifest-path Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path dev/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-logger/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-gateway-test/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-no-analytics/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-panel/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path crates/dexjs/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-message-editor/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-theme/Cargo.toml --config .github/deny.toml check
cargo deny --manifest-path plugins/dexcord-ui-hider/Cargo.toml --config .github/deny.toml check
cargo build --manifest-path plugins/dexcord-logger/Cargo.toml --target wasm32-unknown-unknown --release --locked
cargo build --manifest-path plugins/dexcord-gateway-test/Cargo.toml --target wasm32-unknown-unknown --release --locked
$out = 'plugins\dexcord-gateway-test\target\wasm32-unknown-unknown\release'
wasm-tools component new "$out\dexcord_gateway_test.wasm" -o "$out\dexcord_gateway_test.component.wasm"
wasm-tools validate "$out\dexcord_gateway_test.component.wasm"
$out = 'plugins\dexcord-logger\target\wasm32-unknown-unknown\release'
wasm-tools component new "$out\dexcord_logger.wasm" -o "$out\dexcord_logger.component.wasm"
wasm-tools validate "$out\dexcord_logger.component.wasm"
```

### Commit Standards

- Conventional Commits: `feat(dexproxy): add gateway frame parser`
- Describe the actual change; do not use internal phase or tracking numbers
- One logical change per commit
- Commit `Cargo.lock`
- WIP commits allowed on task branch only: `chore: wip ...`
- Before committing: review the diff and never commit secrets, tokens, logs, build output, or Discord files

### Git Hooks (Pre-Commit)

Dexcord provides a pre-commit hook that runs the full quality gate before each commit:

```powershell
# Install once after cloning
.\.github\install-hooks.ps1
```

The hook (`.git/hooks/pre-commit`) runs:
1. `cargo fmt --check --all`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo build --workspace`
4. `cargo test --manifest-path dev/Cargo.toml`

If any check fails, the commit is aborted. To bypass for a specific commit:
```bash
git commit --no-verify
```

The hook is a POSIX shell script (`.github/pre-commit-hook.sh`) that works on:
- Windows (Git Bash, PowerShell via `sh.exe`)
- WSL / Linux / macOS (native `bash`/`sh`)

A PowerShell version (`.github/pre-commit-hook.ps1`) is also available for direct invocation.

## Code Standards

### Repository Layout Rules

```
/
├── .github/                # CI workflows, hooks, deny.toml
│   ├── workflows/
│   │   ├── ci.yml          # Quality gate + dependency audit + Wasm checks
│   │   ├── coverage.yml    # Code coverage (cargo-llvm-cov)
│   │   └── release.yml     # Manual semantic version release
│   ├── deny.toml           # cargo-deny policy (licenses, bans, advisories)
│   ├── pre-commit-hook.sh  # POSIX shell pre-commit hook
│   ├── pre-commit-hook.ps1 # PowerShell pre-commit hook
│   └── install-hooks.ps1   # Hook installer
├── crates/
│   ├── dexcore/
│   ├── dexproxy/
│   ├── dexplugin/
│   ├── dexnative/
│   ├── dexhost/
│   ├── dexside/
│   ├── dexjs/            # The script engine; its own workspace, built for wasm32-wasip1
│   └── dexcli/
├── plugins/
│   ├── dexcord-logger/
│   ├── dexcord-message-editor/
│   ├── dexcord-gateway-test/
│   ├── dexcord-no-analytics/
│   ├── dexcord-panel/
│   ├── dexcord-theme/
│   └── dexcord-ui-hider/
├── docs/
│   ├── architecture.md
│   ├── contributing.md
│   ├── plugin-api.md
│   ├── writing-plugins.md
│   ├── threat-model.md
│   ├── phoenix-validation.md
│   └── images/             # Pictures the README shows
├── dev/
│   ├── Cargo.toml
│   ├── Cargo.lock
│   ├── check.ps1
│   └── tests/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── LICENSE
└── README.md
```

- Root holds only workspace settings, git files, CI configuration, `README.md`, and `LICENSE`
- `dev/fixtures/` and `dev/tools/` are local-only working directories and are ignored by git
- New top-level folders need maintainer approval
- Dependencies point one way, no cycles
- Plugins use only the `dexplugin` API, never internals of the host
- One file = one responsibility; split above ~400 lines (the larger test files in `dev/` still need splitting)
- Modules: `foo.rs` + `foo/` folder (not `mod.rs`)
- No catch-all names: `utils`, `helpers`, `common`, `misc`
- Keep `main.rs` and `lib.rs` thin; keep public APIs minimal
- Unsafe + Phoenix-specific code belongs in dedicated crates (`dexnative`, `dexhost`)
- No empty folders or placeholder files


### Module & Crate Boundaries

- Public API in `lib.rs` only; re-export deliberately
- Internal modules private (`mod foo;` not `pub mod foo;`)
- `dexplugin` is the **only** crate plugins may depend on

### Naming

- Files/modules: `snake_case` (`gateway_event.rs`, `gateway_event/`)
- Crates: `kebab-case` with `dex-` prefix in descriptions and `dex` prefix in Cargo names (`dexcore`, `dexproxy`, `dexplugin`)
- Types: `PascalCase` (`GatewayEvent`, `PluginCapability`)
- Functions/variables: `snake_case`
- Constants: `SCREAMING_SNAKE_CASE`
- Feature flags: `kebab-case` (`gateway-hooks`, `native-ui`)

### Error Handling

- **Product crates**: Use `thiserror` for typed `DexError` enums and return `Result<T, DexError>`
- **Binary crate** (`dexcli`): `anyhow` for application-level errors
- **Never** use `unwrap()`, `expect()`, or `panic!` in `dexhost` or `dexproxy` (host process)
- **Never** use `unwrap()` in `dexnative` FFI paths — propagate errors

```rust
// Good
fn parse_event(data: &[u8]) -> Result<GatewayEvent, DexError> { ... }

// Bad - in host process
let event = parse_event(data).unwrap();
```

### Logging

- `tracing` + `tracing-subscriber` (structured, filterable)
- Levels: `error`, `warn`, `info`, `debug`, `trace`
- **Never** log tokens, passwords, or message content
- Use structured fields: `tracing::info!(event = %name, guild_id = %id, "received")`

### Unsafe Code

- **Every** `unsafe` block has a `SAFETY:` comment explaining why it is sound
- Unsafe is confined to `dexnative` (hooks and FFI into Discord), `dexhost` (DLL entry, Wasmtime), `dexside` (side-load DLL) `dexcli/src/injector.rs` (DLL injection and the job object holding the proxy child), `dexcli/src/trust.rs` (the Windows certificate store), `dexcli/src/shortcut.rs` (the message box of a failed start) and `dexjs/src/wasi.rs` (the C library's calls, answered inside the sandbox)
- Document invariants: pointer validity, lifetimes, concurrency

```rust
unsafe fn content_mask_x(primitive: *const u8) -> f32 {
    // SAFETY: GPUI passes a whole primitive; its content mask starts at 0x20
    // in the verified build.
    primitive.add(0x20).cast::<f32>().read_unaligned()
}
```

### Tests

- **Only in `dev/`** — never in product crates (no `#[cfg(test)]` modules)
- `dev/` is a separate Cargo workspace depending on product crates by path
- New logic needs tests; bug fixes need regression tests
- Tests that need the real client must document exact steps and wait for maintainer verification
- Unit and integration tests must run in a clean checkout without `dev/fixtures/` or `dev/tools/`

### Plugin Structure

Plugins live in `plugins/<name>/`. Directory layout, manifest fields and defaults, settings schema, API versioning and capabilities are documented in [docs/plugin-api.md](plugin-api.md#plugin-structure). See [Building](plugin-api.md#building) for the WIT bindings flow and current build output status.

## Testing

### Unit and Integration Tests (in `dev/`)

```bash
cargo test --manifest-path dev/Cargo.toml
```

The suite covers `dexcore`, `dexproxy` (CONNECT, Gateway, and REST interception against local mock upstreams), `dexcli` (launch helpers), and `dexplugin` (manifest, loader, settings, capability gating, and in-memory WAT component runtime tests).

### Integration with Real Discord Phoenix

- Follow the manual procedure in [docs/phoenix-validation.md](phoenix-validation.md): prerequisites, copy-paste commands, expected output, failure triage, privacy rules, and result recording
- Requires a real Discord Phoenix install and a secondary account
- Real Phoenix validation passed on 2026-12-16 with Phoenix `2.0.101652` (proxy-only safe mode, Gateway frame modification/suppression via `plugins/dexcord-gateway-test`, and safe-mode recovery). Repeat the procedure after Phoenix updates or proxy/plugin behavior changes; update the README compatibility table with the result

### Manual Testing

```bash
# Run proxy
cargo run --bin dexcli -- proxy

# Run proxy with plugin loading disabled
cargo run --bin dexcli -- proxy --no-plugins

# Safe-mode launch: starts the proxy as a separate child process, waits for it
# to listen, launches Phoenix with --proxy-server, and stops the child on exit/Ctrl+C
cargo run --bin dexcli -- launch --no-native

# Minimal safe mode without proxy plugins (or pass --discord-path <exe>)
cargo run --bin dexcli -- launch --no-native --no-plugins

# Make and trust the certificate, add a Start menu shortcut; remove everything
cargo run --bin dexcli -- setup
cargo run --bin dexcli -- uninstall --all

# Check status and compatibility
cargo run --bin dexcli -- status
cargo run --bin dexcli -- check

# Start a plugin, then plugin listing/info
cargo run --bin dexcli -- plugin new <folder>
cargo run --bin dexcli -- plugin check <folder>
cargo run --bin dexcli -- plugin list [text]
cargo run --bin dexcli -- plugin info <name>
cargo run --bin dexcli -- plugin set <name> <key> <value>
cargo run --bin dexcli -- plugin order [name]...
cargo run --bin dexcli -- plugin keygen <new key file>
cargo run --bin dexcli -- plugin pack <folder> [--output <file.zip>] [--key <key file>]
cargo run --bin dexcli -- plugin install <folder, .zip or https address> [--sha256 <hash>]
cargo run --bin dexcli -- plugin update <folder, .zip or https address> [--sha256 <hash>]
cargo run --bin dexcli -- plugin rollback <name>

# Ask GitHub for newer plugin releases (contacts api.github.com)
cargo run --bin dexcli -- plugin updates
```

Plugin commands work on the plugins installed in the data directory; see [Current Status](plugin-api.md#current-status). `setup` changes the current user's certificate store after asking, and `uninstall --all` deletes Dexcord's data, your plugins included; `install` and `uninstall` change the Discord directory and `config.toml`; see [dexcli](architecture.md#dexcli) for exactly what they do.

## Plugin Development

Create the plugin under `plugins/<name>/` and follow [docs/plugin-api.md](plugin-api.md) for the directory structure, manifest, WIT contract, bindings flow, build steps and distribution flow. To install a built plugin, copy the `.component.wasm` output into the plugin directory as `plugin.wasm`, then run `dexcli plugin install <plugin-dir>`.

## Documentation

- Update docs in the **same branch** that makes them outdated
- If docs and code disagree, tell the maintainers and fix the docs (or code if the code is wrong)
- `README.md`: Project overview and status
- `docs/architecture.md`: Technical architecture
- `docs/writing-plugins.md`: A plugin from start to sharing, step by step
- `docs/plugin-api.md`: Plugin API reference
- `docs/threat-model.md`: Security model, CA handling, and known gaps
- `docs/phoenix-validation.md`: Manual real-client validation procedure
- `docs/contributing.md`: Contribution workflow and code standards

## Reporting Issues

- Use GitHub Issues
- Include: Discord version, Phoenix version, Dexcord version, steps to reproduce
- For crashes: include logs from `%APPDATA%\dexcord\Dexcord\data\logs\`

## Security

- **Never** commit secrets, tokens, or Discord binaries
- Report security issues privately to the maintainers instead of opening a public issue
- All code is reviewed before merge

## License

Dexcord is licensed under GPL-3.0-only. See [README](../README.md#license) and [`LICENSE`](../LICENSE) for details; contributions are accepted under the same terms.
