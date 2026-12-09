use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use flate2::read::GzDecoder;
use octopus_protocol::{CodexPluginState, DeviceLogin};
use reqwest::{Client, Url};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::Mutex;
use tokio::time::timeout;

use crate::{
    codex::{Codex, hook_command},
    store::Store,
};

const ENABLED: &str = "plugin:codex:enabled";
const VERSION: &str = "0.172.0";
const LOGIN_LIMIT: Duration = Duration::from_secs(15 * 60);

pub struct Plugin {
    codex: Codex,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    installing: bool,
    account: Option<bool>,
    pending: Option<Login>,
    notice: Option<String>,
}

struct Login {
    id: String,
    view: DeviceLogin,
    started: Instant,
    rpc: Rpc,
}

impl Plugin {
    pub fn new(codex: Codex) -> Self {
        Self {
            codex,
            state: Mutex::new(State::default()),
        }
    }

    fn installed(&self) -> bool {
        self.codex.executable.is_file()
    }

    fn enabled(&self, store: &Store) -> Result<bool> {
        Ok(store
            .setting(ENABLED)?
            .as_deref()
            .map_or(self.codex.managed_runtime.is_none(), |value| {
                value == "true"
            }))
    }

    pub fn connector(&self, store: &Store) -> Result<Option<&Codex>> {
        Ok((self.installed() && self.enabled(store)?).then_some(&self.codex))
    }

    pub async fn inspect(&self, store: &Store, check_account: bool) -> Result<CodexPluginState> {
        let mut state = self.state.lock().await;
        state.advance().await;
        if self.installed()
            && !state.installing
            && state.pending.is_none()
            && (check_account || state.account.is_none())
        {
            match Rpc::account_status(&self.codex).await {
                Ok(signed_in) => {
                    state.account = Some(signed_in);
                    if state.notice.as_deref() == Some("Could not read the Codex account") {
                        state.notice = None;
                    }
                }
                Err(_) => {
                    state.account = Some(false);
                    state.notice = Some("Could not read the Codex account".into());
                }
            }
        }
        self.snapshot(store, &state)
    }

    pub async fn action(self: &Arc<Self>, store: &Store, action: &str) -> Result<CodexPluginState> {
        let mut state = self.state.lock().await;
        state.advance().await;
        state.notice = None;
        ensure!(
            !state.installing || action == "install",
            "Codex installation is in progress"
        );
        match action {
            "install" => {
                if state.installing {
                    return self.snapshot(store, &state);
                }
                if self.installed() {
                    self.codex.prepare_hooks()?;
                } else {
                    let runtime = self
                        .codex
                        .managed_runtime
                        .clone()
                        .context("Codex must be installed on the Linux server")?;
                    state.installing = true;
                    let plugin = self.clone();
                    tokio::spawn(async move {
                        let outcome = install_runtime(&runtime)
                            .await
                            .and_then(|()| plugin.codex.prepare_hooks());
                        let mut state = plugin.state.lock().await;
                        state.installing = false;
                        if let Err(error) = outcome {
                            eprintln!("Codex plugin install: {error:#}");
                            state.notice =
                                Some("Could not install Codex on the Linux server".into());
                        }
                    });
                }
            }
            "sign-in" => {
                ensure!(self.installed(), "Install Codex first");
                if state.pending.is_none() {
                    self.codex.prepare_hooks()?;
                    let mut rpc = Rpc::start(&self.codex).await?;
                    let value = rpc
                        .call("account/login/start", json!({"type":"chatgptDeviceCode"}))
                        .await?;
                    ensure!(
                        value["type"] == "chatgptDeviceCode",
                        "Codex returned an unexpected login flow"
                    );
                    let id = value["loginId"]
                        .as_str()
                        .filter(|id| !id.is_empty() && id.len() < 120)
                        .context("Codex did not return a login ID")?
                        .to_owned();
                    let url = Url::parse(
                        value["verificationUrl"]
                            .as_str()
                            .context("Codex did not return a login URL")?,
                    )?;
                    ensure!(official_url(&url), "Codex returned an unexpected login URL");
                    let code = value["userCode"]
                        .as_str()
                        .filter(|code| {
                            (4..=32).contains(&code.len())
                                && code
                                    .bytes()
                                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                        })
                        .context("Codex returned an invalid device code")?
                        .to_owned();
                    state.pending = Some(Login {
                        id,
                        view: DeviceLogin {
                            url: url.into(),
                            code,
                        },
                        started: Instant::now(),
                        rpc,
                    });
                }
            }
            "cancel" => {
                if let Some(mut login) = state.pending.take() {
                    let _ = login
                        .rpc
                        .call("account/login/cancel", json!({"loginId":login.id}))
                        .await;
                }
            }
            "sign-out" => {
                ensure!(self.installed(), "Install Codex first");
                drop(state.pending.take());
                let mut rpc = Rpc::start(&self.codex).await?;
                rpc.call("account/logout", Value::Null).await?;
                store.save_setting(ENABLED, "false")?;
                state.account = Some(false);
            }
            "enable" => {
                ensure!(self.installed(), "Install Codex first");
                ensure!(
                    Rpc::account_status(&self.codex).await?,
                    "Sign in with ChatGPT first"
                );
                self.codex.prepare_hooks()?;
                Rpc::trust_octopus_hooks(&self.codex).await?;
                store.save_setting(ENABLED, "true")?;
                state.account = Some(true);
            }
            "disable" => store.save_setting(ENABLED, "false")?,
            _ => bail!("Unknown Codex plugin action"),
        }
        self.snapshot(store, &state)
    }

    fn snapshot(&self, store: &Store, state: &State) -> Result<CodexPluginState> {
        Ok(CodexPluginState {
            installed: self.installed() && !state.installing,
            installing: state.installing,
            enabled: self.installed() && self.enabled(store)?,
            signed_in: state.account == Some(true),
            login: state.pending.as_ref().map(|login| login.view.clone()),
            notice: state.notice.clone(),
        })
    }
}

impl State {
    async fn advance(&mut self) {
        let Some(login) = self.pending.as_mut() else {
            return;
        };
        if login.started.elapsed() >= LOGIN_LIMIT {
            self.pending.take();
            self.notice = Some("The ChatGPT device code expired".into());
            return;
        }
        let update = timeout(Duration::from_millis(60), async {
            loop {
                let message = login.rpc.read().await?;
                if message["method"] == "account/login/completed"
                    && message["params"]["loginId"] == login.id
                {
                    return Ok::<_, anyhow::Error>(message["params"]["success"] == true);
                }
            }
        })
        .await;
        if let Ok(result) = update {
            self.pending.take();
            match result {
                Ok(true) => {
                    self.account = Some(true);
                    self.notice = None;
                }
                _ => {
                    self.account = None;
                    self.notice = Some("ChatGPT sign-in did not complete".into());
                }
            }
        }
    }
}

fn official_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("auth.openai.com")
        && url.path() == "/codex/device"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.port_or_known_default() == Some(443)
}

struct Rpc {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl Rpc {
    async fn start(codex: &Codex) -> Result<Self> {
        let mut child = codex
            .command()
            .args(["app-server", "--listen", "stdio://"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("Could not start Codex App Server")?;
        let input = child
            .stdin
            .take()
            .context("Could not open Codex App Server input")?;
        let output = BufReader::new(
            child
                .stdout
                .take()
                .context("Could not open Codex App Server output")?,
        )
        .lines();
        let mut rpc = Self {
            _child: child,
            input,
            output,
            next_id: 1,
        };
        rpc.call("initialize", json!({"clientInfo":{"name":"octopus","title":"Octopus","version":env!("CARGO_PKG_VERSION")}})).await?;
        rpc.write(json!({"method":"initialized"})).await?;
        Ok(rpc)
    }

    async fn write(&mut self, value: Value) -> Result<()> {
        let mut line = serde_json::to_vec(&value)?;
        line.push(b'\n');
        timeout(Duration::from_secs(3), self.input.write_all(&line)).await??;
        Ok(())
    }

    async fn read(&mut self) -> Result<Value> {
        let line = self
            .output
            .next_line()
            .await?
            .context("Codex App Server closed its connection")?;
        ensure!(
            line.len() <= 2 * 1024 * 1024,
            "Codex App Server response is too large"
        );
        Ok(serde_json::from_str(&line)?)
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let request = if params.is_null() {
            json!({"id":id,"method":method})
        } else {
            json!({"id":id,"method":method,"params":params})
        };
        self.write(request).await?;
        timeout(Duration::from_secs(10), async {
            loop {
                let message = self.read().await?;
                if message["id"] == id {
                    if let Some(result) = message.get("result") { return Ok(result.clone()); }
                    // Only surface the device-code setting hint. App-server errors may carry credentials.
                    if method == "account/login/start" {
                        bail!("Could not start ChatGPT sign-in. Check whether device code sign-in is enabled in ChatGPT Security.");
                    }
                    bail!("Codex App Server rejected {method}");
                }
            }
        }).await.context("Codex App Server did not respond in time")?
    }

    async fn account_status(codex: &Codex) -> Result<bool> {
        let mut rpc = Self::start(codex).await?;
        let account = rpc
            .call("account/read", json!({"refreshToken":false}))
            .await?;
        Ok(account["account"]["type"] == "chatgpt")
    }

    async fn trust_octopus_hooks(codex: &Codex) -> Result<()> {
        let mut rpc = Self::start(codex).await?;
        let inventory = rpc
            .call("hooks/list", json!({"cwds":[codex.profile]}))
            .await?;
        let mut known = serde_json::Map::new();
        let path = codex.profile.join("hooks.json");
        let command = hook_command()?;
        for record in inventory["data"].as_array().into_iter().flatten() {
            for hook in record["hooks"].as_array().into_iter().flatten() {
                if hook["sourcePath"].as_str() != path.to_str()
                    || hook["command"] != command
                    || hook["enabled"] != true
                {
                    continue;
                }
                if !matches!(hook["eventName"].as_str(), Some("sessionStart" | "stop")) {
                    continue;
                }
                if let (Some(key), Some(hash)) =
                    (hook["key"].as_str(), hook["currentHash"].as_str())
                {
                    known.insert(key.into(), json!({"trusted_hash":hash}));
                }
            }
        }
        ensure!(
            known.len() == 2,
            "Codex did not find the two Octopus hooks on the server"
        );
        rpc.call("config/batchWrite", json!({"edits":[{"keyPath":"hooks.state","value":known,"mergeStrategy":"upsert"}],"reloadUserConfig":true})).await?;
        Ok(())
    }
}

async fn install_runtime(destination: &Path) -> Result<()> {
    let (variant, target, digest) = match std::env::consts::ARCH {
        "x86_64" => (
            "x64",
            "x86_64-unknown-linux-musl",
            "609aba5b3dcf1575792d9d0e41cdffa3e829337a4b990ffc9fcb8cdb317f9b43bff33103fae48f4fc2e7d4a191aea47c43a7a89fd61d5a586e780ba755367e7a",
        ),
        "aarch64" => (
            "arm64",
            "aarch64-unknown-linux-musl",
            "a8b1f955d79390f9649d680a914d7522518ccb2c4a5e9f6f723eb99626d3dd9a783f72adee011b2b86035e50c1a96b40d3df9f1a7214a56111b3a05a368f3a0c",
        ),
        _ => bail!("This Linux architecture does not have a managed Codex package"),
    };
    let root = destination
        .parent()
        .context("Invalid Codex runtime directory")?;
    let stage = tempfile::tempdir_in(root)?;
    let url =
        format!("https://registry.npmjs.org/@openai/codex/-/codex-{VERSION}-linux-{variant}.tgz");
    let client = crate::proxy::build_client(
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(240)),
    )?;
    let mut response = client.get(url).send().await?.error_for_status()?;
    let archive = stage.path().join("codex.tgz");
    let mut file = tokio::fs::File::create(&archive).await?;
    let mut hash = Sha512::new();
    let mut length = 0;
    while let Some(chunk) = response.chunk().await? {
        length += chunk.len();
        ensure!(
            length <= 256 * 1024 * 1024,
            "Codex download exceeds 256 MiB"
        );
        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    drop(file);
    ensure!(
        format!("{:x}", hash.finalize()) == digest,
        "Codex package checksum did not match"
    );
    let destination = destination.to_owned();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let output = stage.path().join("runtime");
        fs::create_dir(&output)?;
        let prefix = format!("package/vendor/{target}");
        let mut total = 0;
        for entry in tar::Archive::new(GzDecoder::new(File::open(archive)?)).entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            let Ok(relative) = path.strip_prefix(&prefix) else {
                continue;
            };
            ensure!(
                relative
                    .components()
                    .all(|component| matches!(component, Component::Normal(_))),
                "Unexpected Codex archive path"
            );
            let output = output.join(relative);
            if entry.header().entry_type().is_dir() {
                fs::create_dir_all(output)?;
                continue;
            }
            ensure!(
                entry.header().entry_type().is_file(),
                "Unexpected Codex archive entry"
            );
            total += entry.header().size()?;
            ensure!(
                total <= 1024 * 1024 * 1024,
                "Codex extraction exceeds 1 GiB"
            );
            fs::create_dir_all(output.parent().context("Invalid Codex file destination")?)?;
            io::copy(&mut entry, &mut File::create(&output)?)?;
            let permissions = if entry.header().mode()? & 0o111 != 0 {
                0o700
            } else {
                0o600
            };
            fs::set_permissions(output, fs::Permissions::from_mode(permissions))?;
        }
        ensure!(
            output.join("bin/codex").is_file(),
            "Codex package did not contain the CLI"
        );
        fs::rename(output, destination)?;
        Ok(())
    })
    .await?
}
