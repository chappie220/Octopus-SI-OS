use std::fs;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::Url;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use uuid::Uuid;

use crate::store::Store;

pub const IMAGE: &str = "docker.io/library/debian:bookworm-slim";
const OUTPUT_LIMIT: usize = 16 * 1024;
const COMMAND_LIMIT: Duration = Duration::from_secs(630);
const CONTROL_LIMIT: Duration = Duration::from_secs(15);
const SITE_PORT: &str = "8080";
const WORKSPACE_LABEL: &str = "io.octopus.workspace";
const HOST_ALIAS: &str = "host.containers.internal";
const NO_PROXY: &str = "localhost,127.0.0.1,::1,host.containers.internal";
const PASTA_LOOPBACK: &str = "\
    [containers]\nhost_containers_internal_ip = \"169.254.1.2\"\n\
    [network]\npasta_options = [{append = true}, \"--map-host-loopback\", \"169.254.1.2\"]\n";
const SLIRP_LOOPBACK: &str = "\
    [containers]\nhost_containers_internal_ip = \"10.0.2.2\"\n\
    [engine]\nnetwork_cmd_options = [\"allow_host_loopback=true\"]\n";
const START_WORKSPACE: &str = "\
    if [ -f .octopus/start-sites.sh ]; then\n\
        /bin/sh .octopus/start-sites.sh >> .octopus/sites.log 2>&1 </dev/null &\n\
    fi\n\
    exec sleep infinity";

pub struct Sandbox {
    workspaces: PathBuf,
    name: String,
}

struct Output {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

impl Output {
    fn text(&self) -> String {
        match (self.stdout.is_empty(), self.stderr.is_empty()) {
            (false, false) => format!("{}\n{}", self.stdout, self.stderr),
            (false, true) => self.stdout.clone(),
            (true, _) => self.stderr.clone(),
        }
    }
}

impl Sandbox {
    pub fn open(data: &Path) -> Result<Self> {
        let workspaces = data.join("workspaces");
        std::fs::create_dir_all(&workspaces)?;
        ensure!(
            workspaces.canonicalize()? == workspaces,
            "Workspace root must be a real directory"
        );
        let digest = Sha256::digest(data.as_os_str().as_encoded_bytes());
        let name = format!("octopus-workspace-{digest:x}");
        Ok(Self { workspaces, name })
    }

    pub fn workspace(&self) -> &Path {
        &self.workspaces
    }

    pub async fn check() -> Result<()> {
        let mut command = podman()?;
        command.args([
            "info",
            "--format",
            "{{.Host.Security.Rootless}} {{.Host.OCIRuntime.Name}}",
        ]);
        let output = capture(command, CONTROL_LIMIT).await?;
        ensure!(
            output.status.success(),
            "Podman info failed: {}",
            output.text()
        );
        ensure!(
            output.stdout.trim() == "true crun",
            "The Linux host must have rootless Podman and crun"
        );
        Ok(())
    }

    pub async fn recover(&self, store: &Store) -> Result<()> {
        for name in store.pending_containers()? {
            self.remove(&name).await?;
            store.retire_container(&name)?;
        }
        Ok(())
    }

    pub async fn run(&self, shell: &str) -> Result<String> {
        let proxy = match std::env::var("OCTOPUS_SANDBOX_PROXY") {
            Ok(value) if !value.is_empty() => Some(proxy_url(&value)?),
            Ok(_) | Err(std::env::VarError::NotPresent) => None,
            Err(_) => bail!("OCTOPUS_SANDBOX_PROXY must be UTF-8"),
        };
        self.start().await?;
        let mut command = podman()?;
        command.args(["exec", "--env=SHELL=/bin/bash"]);
        if let Some(url) = proxy {
            for key in [
                "http_proxy",
                "https_proxy",
                "all_proxy",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
            ] {
                command.env(key, url.as_str()).args(["--env", key]);
            }
            for key in ["no_proxy", "NO_PROXY"] {
                command.env(key, NO_PROXY).args(["--env", key]);
            }
        }
        command.args([
            &self.name,
            "/usr/bin/timeout",
            "--kill-after=5s",
            "600s",
            "/bin/bash",
            "-c",
            shell,
        ]);
        let output = capture(command, COMMAND_LIMIT).await?;
        let status = output
            .status
            .code()
            .map_or_else(|| "signal".into(), |code| code.to_string());
        ensure!(
            output.status.success(),
            "Sandbox exit {status}\n{}",
            output.text().trim_end()
        );
        let text = output.text();
        Ok(if text.trim().is_empty() {
            "Command finished with exit code 0.".into()
        } else {
            text
        })
    }

    pub async fn manage(&self, action: &str) -> Result<()> {
        Self::check().await?;
        match action {
            "start" => self.start().await?,
            "stop" => {
                if self.state().await? == Some(true) {
                    control(&["stop", "--time=5", &self.name]).await?;
                }
            }
            "status" => {}
            _ => bail!("Use octopus sandbox start, stop, or status"),
        }
        println!("Container: {}", self.name);
        println!("Workspace: {}", self.workspaces.display());
        match self.state().await? {
            Some(true) => {
                let address = control(&["port", &self.name, "8080/tcp"]).await?;
                println!("State: running\nSite: http://{}", address.trim());
            }
            Some(false) => println!("State: stopped"),
            None => println!("State: not created"),
        }
        Ok(())
    }

    async fn state(&self) -> Result<Option<bool>> {
        let mut command = podman()?;
        command.args(["container", "exists", &self.name]);
        let exists = capture(command, CONTROL_LIMIT).await?;
        match exists.status.code() {
            Some(0) => {}
            Some(1) => return Ok(None),
            _ => bail!(
                "Could not check the Octopus workspace container: {}",
                exists.text()
            ),
        }
        let format =
            format!("{{{{ index .Config.Labels \"{WORKSPACE_LABEL}\" }}}} {{{{.State.Running}}}}");
        let status = control(&["container", "inspect", "--format", &format, &self.name]).await?;
        match status.trim().split_once(' ') {
            Some((name, "true")) if name == self.name => Ok(Some(true)),
            Some((name, "false")) if name == self.name => Ok(Some(false)),
            _ => bail!("Unexpected Octopus workspace container metadata"),
        }
    }

    async fn start(&self) -> Result<()> {
        let state = self.state().await?;
        if state == Some(true) {
            return Ok(());
        }
        let version = control(&["version", "--format", "{{.Client.Version}}"]).await?;
        let mut parts = version.trim().split('.');
        let major: u32 = parts.next().context("Missing Podman version")?.parse()?;
        let minor: u32 = parts
            .next()
            .context("Missing Podman minor version")?
            .parse()?;
        let mut pasta = (major, minor) >= (5, 3);
        if state.is_some() {
            let mode = control(&[
                "container",
                "inspect",
                "--format",
                "{{.HostConfig.NetworkMode}}",
                &self.name,
            ])
            .await?;
            match mode.trim().split(':').next() {
                Some("pasta") => pasta = true,
                Some("slirp4netns") => pasta = false,
                _ => {}
            }
        }
        if state.is_none()
            && let Err(error) = self.create(pasta).await
        {
            // The CLI and task worker can both try to create the workspace.
            if self.state().await?.is_none() {
                return Err(error);
            }
        }
        let config = self.workspaces.with_file_name("podman-network.conf");
        let content = if pasta {
            PASTA_LOOPBACK
        } else {
            SLIRP_LOOPBACK
        };
        if fs::read_to_string(&config).ok().as_deref() != Some(content) {
            let mut temp = tempfile::NamedTempFile::new_in(
                config.parent().context("Missing Octopus data directory")?,
            )?;
            temp.write_all(content.as_bytes())?;
            temp.persist(&config)?;
        }
        let mut command = podman()?;
        command
            .env("CONTAINERS_CONF_OVERRIDE", config)
            .args(["start", &self.name]);
        let output = capture(command, CONTROL_LIMIT).await?;
        ensure!(
            output.status.success(),
            "Podman start failed: {}",
            output.text().trim_end()
        );
        Ok(())
    }

    async fn create(&self, pasta: bool) -> Result<()> {
        Self::check().await?;
        let source = self
            .workspaces
            .to_str()
            .context("Workspace path must be UTF-8")?;
        ensure!(
            !source.contains([',', '\n', '\r']),
            "Workspace path contains a reserved character"
        );
        let mount = format!("type=bind,src={source},dst=/workspace,bind-propagation=rprivate");
        let label = format!("{WORKSPACE_LABEL}={}", self.name);
        let bind = std::env::var("OCTOPUS_SITE_BIND")
            .map(|value| value.parse::<SocketAddrV4>())
            .unwrap_or_else(|_| Ok(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)))
            .context("OCTOPUS_SITE_BIND must be an IPv4 address and port")?;
        let port = if bind.port() == 0 {
            String::new()
        } else {
            bind.port().to_string()
        };
        let publish = format!("{}:{port}:{SITE_PORT}/tcp", bind.ip());
        let mut args = vec![
            "create",
            "--name",
            &self.name,
            "--label",
            &label,
            "--pull=never",
            "--http-proxy=false",
            "--user=0:0",
            "--pid=private",
            "--ipc=private",
            "--security-opt=no-new-privileges",
            "--cgroups=disabled",
            "--init",
            "--restart=unless-stopped",
            "--publish",
            &publish,
            "--workdir=/workspace",
            "--mount",
            &mount,
            "--env=HOME=/root",
        ];
        if pasta {
            args.extend(["--network=pasta", "--userns=keep-id:uid=0,gid=0"]);
        } else {
            // Older Podman inserts a zero-sized GID map for keep-id:gid=0.
            args.extend([
                "--network=slirp4netns:cidr=10.0.2.0/24,allow_host_loopback=true",
                "--add-host=host.containers.internal:10.0.2.2",
                "--userns=",
            ]);
        }
        args.extend([IMAGE, "/bin/sh", "-c", START_WORKSPACE]);
        control(&args).await?;
        Ok(())
    }

    async fn remove(&self, name: &str) -> Result<()> {
        ensure!(
            name.strip_prefix("octopus-")
                .is_some_and(|id| Uuid::parse_str(id).is_ok()),
            "Invalid tracked container name",
        );
        let mut command = podman()?;
        command.args(["rm", "--force", "--ignore", "--time=0", name]);
        let output = capture(command, CONTROL_LIMIT).await?;
        ensure!(
            output.status.success(),
            "Sandbox cleanup failed: {}",
            output.text()
        );
        Ok(())
    }
}

fn proxy_url(value: &str) -> Result<Url> {
    let mut url = Url::parse(value).context("Invalid OCTOPUS_SANDBOX_PROXY URL")?;
    ensure!(
        matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h") && url.host().is_some(),
        "OCTOPUS_SANDBOX_PROXY must be an HTTP, HTTPS, or SOCKS5 proxy URL"
    );
    if matches!(url.host_str(), Some("127.0.0.1" | "localhost")) {
        url.set_host(Some(HOST_ALIAS))
            .context("Invalid container host alias")?;
    }
    Ok(url)
}

async fn control(args: &[&str]) -> Result<String> {
    let mut command = podman()?;
    command.args(args);
    let output = capture(command, CONTROL_LIMIT).await?;
    ensure!(
        output.status.success(),
        "Podman {} failed: {}",
        args[0],
        output.text().trim_end()
    );
    Ok(output.stdout)
}

fn podman() -> Result<Command> {
    ensure!(
        !rustix::process::geteuid().is_root(),
        "Start Octopus as an unprivileged Linux user"
    );
    let mut command = Command::new("podman");
    command.env_clear();
    for key in [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "XDG_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command.args(["--remote=false", "--runtime=crun"]);
    Ok(command)
}

async fn capture(mut command: Command, limit: Duration) -> Result<Output> {
    let mut child = command
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Could not start Podman")?;
    let stdout = child
        .stdout
        .take()
        .context("Podman stdout is unavailable")?;
    let stderr = child
        .stderr
        .take()
        .context("Podman stderr is unavailable")?;
    let (status, stdout, stderr) = tokio::time::timeout(limit, async {
        tokio::try_join!(child.wait(), read_output(stdout), read_output(stderr))
    })
    .await
    .context("Sandbox operation timed out")??;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

async fn read_output(mut stream: impl AsyncRead + Unpin) -> io::Result<String> {
    let mut buffer = [0; 4096];
    let mut captured = Vec::new();
    let mut truncated = false;
    loop {
        let size = stream.read(&mut buffer).await?;
        if size == 0 {
            break;
        }
        let kept = size.min(OUTPUT_LIMIT - captured.len());
        captured.extend_from_slice(&buffer[..kept]);
        truncated |= kept != size;
    }
    let mut text = String::from_utf8_lossy(&captured).into_owned();
    if truncated {
        text.push_str("\n[output truncated]");
    }
    Ok(text)
}
