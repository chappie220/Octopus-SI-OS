use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use uuid::Uuid;

use crate::store::Store;

pub const IMAGE: &str = "docker.io/library/debian:bookworm-slim";
const OUTPUT_LIMIT: usize = 16 * 1024;
const COMMAND_LIMIT: Duration = Duration::from_secs(60);
const CONTROL_LIMIT: Duration = Duration::from_secs(15);

pub struct Sandbox {
    workspaces: PathBuf,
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
        Ok(Self { workspaces })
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

    pub async fn run(
        &self,
        store: &Store,
        task: &str,
        project: &str,
        shell: &str,
    ) -> Result<String> {
        Self::check().await?;
        self.recover(store).await?;
        let workspace = self.workspace(project)?;
        let source = workspace
            .to_str()
            .context("Project workspace path must be UTF-8")?;
        ensure!(
            !source.contains([',', '\n', '\r']),
            "Project workspace path contains a reserved character"
        );
        let mount = format!("type=bind,src={source},dst=/workspace,bind-propagation=rprivate");
        let name = format!("octopus-{}", Uuid::new_v4());
        store.track_container(&name, task)?;
        let mut command = podman()?;
        command.args([
            "run",
            "--rm",
            "--name",
            &name,
            "--pull=never",
            "--network=none",
            "--http-proxy=false",
            "--userns=keep-id",
            "--pid=private",
            "--ipc=private",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--read-only",
            "--read-only-tmpfs=false",
            "--tmpfs=/tmp:rw,nodev,nosuid,size=64m",
            "--cgroups=disabled",
            "--ulimit=nproc=128:128",
            "--ulimit=data=536870912:536870912",
            "--ulimit=nofile=256:256",
            "--workdir=/workspace",
            "--mount",
            &mount,
            "--env=HOME=/tmp",
            IMAGE,
            "/bin/sh",
            "-lc",
            shell,
        ]);
        let result = capture(command, COMMAND_LIMIT).await;
        self.remove(&name).await?;
        store.retire_container(&name)?;
        let output = result?;
        let status = output
            .status
            .code()
            .map_or_else(|| "signal".to_owned(), |code| code.to_string());
        if !output.status.success() {
            bail!("Sandbox exit {status}\n{}", output.text().trim_end());
        }
        Ok(
            if output.stdout.trim().is_empty() && output.stderr.trim().is_empty() {
                "Command finished with exit code 0.".into()
            } else {
                output.text()
            },
        )
    }

    pub fn workspace(&self, project: &str) -> Result<PathBuf> {
        let path = self.workspaces.join(project);
        std::fs::create_dir_all(&path)?;
        ensure!(
            path.canonicalize()? == path,
            "Project workspace must be a real directory"
        );
        Ok(path)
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
