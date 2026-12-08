# Octopus Agent Deployment Guide (Alpine Linux / OpenRC / OpenAI API / Proxy)

This guide covers building, configuring, and running **Octopus-SI-OS** as a headless Agent or WebUI Agent Server on Linux (especially **Alpine Linux aarch64/x86_64 with OpenRC**), using the native Rust **OpenAI API** provider and full **HTTP / HTTPS / WS / WSS / ALL (SOCKS5/SOCKS5H)** proxy support.

For repository architecture and core kernel rules, see [AGENTS.md](AGENTS.md), [docs/architecture.md](docs/architecture.md), [docs/linux.md](docs/linux.md), and [docs/agent-server.md](docs/agent-server.md).

---

## 1. Native Rust OpenAI API Provider (`world_provider_openai_chat`)

Octopus ships a pure-Rust OpenAI Chat Completions provider with **zero Codex CLI or Bun dependency**, suitable for Alpine Linux (musl), ARM64 (Raspberry Pi 5), and headless servers:

- **Interface**: `registry/interface/world_provider_openai_chat/`
- **Local package**: `app/distribution/local-packages/packages/world_provider_openai_chat.json`
- **Headless setup pack**: `app/distribution/local-packages/packs/openai-headless.json`
- **Binary**: `octopus-world-provider-openai-compatible-life`

### Environment Variables (`<OCTOPUS_HOME>/.env`, mode `0600`)

```dotenv
# Required: OpenAI API key (or compatible gateway key)
OCTOPUS_PROVIDER_OPENAI_API_KEY=sk-...

# Optional: Custom OpenAI-compatible Base URL (defaults to https://api.openai.com/v1)
# OCTOPUS_PROVIDER_OPENAI_API_BASE_URL=https://api.openai.com/v1

# Optional: Override default model ID (defaults to gpt-6-luna)
# OCTOPUS_PROVIDER_OPENAI_API_MODEL=gpt-6-luna
```

Initialize a new Home with the native OpenAI API headless pack:

```sh
./octopus setup --non-interactive --home /path/to/home \
  --pack openai-headless \
  --workspace-name Octopus --project-name Default \
  --model gpt-6-luna --effort medium
```

---

## 2. Network Proxy Configuration (HTTPS / WS / WSS / ALL)

All network-facing components read standard proxy environment variables from the process environment or `<OCTOPUS_HOME>/.env` (uppercase takes precedence over lowercase):

| Variable | Protocols Covered | Supported Proxy Schemes |
| --- | --- | --- |
| `HTTP_PROXY` / `http_proxy` | HTTP | `http://`, `https://`, `socks5://`, `socks5h://` |
| `HTTPS_PROXY` / `https_proxy` | HTTPS | `http://`, `https://`, `socks5://`, `socks5h://` |
| `WS_PROXY` / `ws_proxy` | Plain WebSocket (`ws://`) | `http://`, `https://`, `socks5://`, `socks5h://` |
| `WSS_PROXY` / `wss_proxy` | Secure WebSocket (`wss://`) | `http://`, `https://`, `socks5://`, `socks5h://` |
| `ALL_PROXY` / `all_proxy` | Fallback for HTTP, HTTPS, WS, WSS, SOCKS5 TCP | `http://`, `https://`, `socks5://`, `socks5h://` |
| `NO_PROXY` / `no_proxy` | Bypass list (`*`, host, `:port`, `.domain`, IPv4/IPv6 CIDR) | — |

Proxy coverage includes:
- Native Rust model providers (`world_provider_openai_chat`, `world_provider_openrouter_deepseek`, Azure Entra)
- Realtime WebSocket signaling (`world_provider_realtime`)
- OpenCodex bridge & Antigravity (`world_provider_codex`, `world_provider_openai`, `world_provider_openrouter`, etc.)
- Tools & connectors (`web.search`, `web.extract`, `world_image_generation`, `world_mcp_*`, `world_telegram`, `world_slack`)
- Sandbox upstream network proxy (`octopus-network-proxy` HTTP, CONNECT, WebSocket upgrade, and SOCKS5 TCP)
- Agent Server & clients (`turnstile.cjs`, `interfaceTransport.cjs`, `agentServerWindow.cjs`)

Example proxy block for `<OCTOPUS_HOME>/.env` (e.g. local Xray / Mihomo):

```dotenv
HTTP_PROXY=http://127.0.0.1:18090
HTTPS_PROXY=http://127.0.0.1:18090
WS_PROXY=http://127.0.0.1:18090
WSS_PROXY=http://127.0.0.1:18090
ALL_PROXY=socks5h://127.0.0.1:10809
NO_PROXY=localhost,127.0.0.1,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16
```

Malformed proxy URLs or unsupported schemes fail closed rather than silently bypassing the proxy.

---

## 3. Building on Alpine Linux (musl)

### Prerequisites

```sh
apk add --no-cache \
  alsa-lib alsa-lib-dev bash binutils build-base ca-certificates curl fish git \
  libgcc libstdc++ nodejs npm openssl openssl-dev pkgconf python3 sqlite-dev sqlite-libs
```

Install Rust (matching workspace `rust-version = "1.91"` or newer stable) via `rustup` or Alpine's `rust`/`cargo` package (note: check `rustc --version >= 1.91`):

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
export PATH="$HOME/.cargo/bin:$PATH"
```

### Compile Runtime, CLI, and WebUI

On Alpine (musl), link system libraries dynamically with `RUSTFLAGS="-C target-feature=-crt-static"`. On 2 GB RAM devices (e.g. Raspberry Pi), limit Cargo parallelism (`CARGO_BUILD_JOBS=2`):

```sh
export RUSTFLAGS="-C target-feature=-crt-static"
export CARGO_BUILD_JOBS=2

npm ci --prefix app --ignore-scripts
npm --prefix app run build:cli -- --target="$(uname -m)-unknown-linux-musl"
npm --prefix app run build
```

Verify core tests:

```sh
cargo check --locked --workspace --all-targets
cargo test --locked -p octopus-world-provider-openai-compatible --lib
cargo test --locked -p octopus-realtime-signaling --lib
cargo test --locked -p octopus-network-proxy --lib
node --test app/scripts/test-network-proxy.cjs app/scripts/test-openai-headless.cjs app/scripts/test-cli-target.cjs
```

---

## 4. OpenRC Deployment & Service Management

### 4.1 Process Authority (AppArmor + cgroup v2)

Ensure `/etc/rc.conf` sets `rc_cgroup_mode="unified"` and AppArmor is active, then install the process authority service:

```sh
sudo sh registry/worker_environment_kind/process_session/packages/octopus-linux-process-authority/install-linux.sh \
  "$PWD/app/build/cli/runtime/bin/octopus-linux-process-authority" octopus
```

If the kernel uses coarse Unix socket mediation, set `OCTOPUS_APPARMOR_UNIX_COMPAT="1"` in `/etc/conf.d/octopus-process-authority` and restart `rc-service octopus-process-authority restart`.

### 4.2 Octopus Runtime / Agent Server OpenRC Service

Install the OpenRC unit from [deploy/openrc/](deploy/openrc/):

```sh
sudo sh deploy/openrc/install-openrc.sh /path/to/release /path/to/home octopus octopus
```

Configure `/etc/conf.d/octopus`:
- `OCTOPUS_MODE="serve"` for WebUI + Agent Server (requires `OCTOPUS_CLIENT_ADMIN_USERNAME`, `OCTOPUS_CLIENT_ADMIN_SECRET`, `OCTOPUS_TURNSTILE_SITE_KEY`, `OCTOPUS_TURNSTILE_SECRET_KEY` in `${OCTOPUS_HOME}/.env`).
- `OCTOPUS_MODE="up"` for headless runtime only (`./octopus up --foreground`, no Turnstile required; ideal for Telegram/CLI/API-only agents).

Service commands:

```sh
rc-service octopus start
rc-service octopus status
rc-service octopus restart
rc-service octopus stop
tail -f /var/log/octopus/octopus.log
```

---

## 5. Safe Upgrade / Replacing a Running Agent

1. **Back up** the current binary/release directory and Home state before stopping anything.
2. **Stage the new build** into a versioned release directory (e.g. `/opt/octopus-release`), never overwrite a running binary in place.
3. **Preserve existing `.env` and credentials** (`chmod 0600`); keep separate data directories when migrating between incompatible formats (e.g. SQLite-based rewrite vs. Octopus-SI-OS ledger Home).
4. **Stop the old service**, update the installed packages (`./octopus application repair ...` if upgrading an existing Octopus-SI-OS Home), point OpenRC to the new release, and start it:
   ```sh
   rc-service octopus stop
   # swap symlink or update OCTOPUS_RELEASE_DIR in /etc/conf.d/octopus
   rc-service octopus start
   rc-service octopus status
   ```
5. **Rollback**: restore the previous release path / OpenRC script and run `rc-service octopus restart`.
