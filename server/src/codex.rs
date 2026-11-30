use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{io::AsyncWriteExt, process::Command};

use crate::{sandbox::Sandbox, store::Job};

pub const TOOL: &str = "codex_delegate";
const CONTEXT_LIMIT: usize = 64 * 1024;
const RUN_ENV: &str = "OCTOPUS_CODEX_RUN";

pub struct Codex {
    pub(crate) executable: PathBuf,
    pub(crate) profile: PathBuf,
    pub(crate) managed_runtime: Option<PathBuf>,
    runs: PathBuf,
}

#[derive(Deserialize, Serialize)]
struct ProjectContext {
    task_id: String,
    task_title: String,
    project_id: String,
    workspace: PathBuf,
}

#[derive(Deserialize)]
struct HookInput {
    hook_event_name: String,
}

impl Codex {
    pub fn from_env(data: &Path) -> Result<Self> {
        let (executable, profile, managed_runtime) =
            if let Some(executable) = std::env::var_os("OCTOPUS_CODEX_BIN") {
                let executable = PathBuf::from(executable);
                ensure!(
                    executable.is_absolute(),
                    "OCTOPUS_CODEX_BIN must be an absolute executable path"
                );
                let executable = executable
                    .canonicalize()
                    .context("Could not find the Codex executable")?;
                ensure!(executable.is_file(), "OCTOPUS_CODEX_BIN must be a file");
                let profile = std::env::var_os("OCTOPUS_CODEX_HOME")
                    .map(PathBuf::from)
                    .context("Set OCTOPUS_CODEX_HOME to a dedicated Codex profile")?;
                ensure!(
                    profile.is_absolute(),
                    "OCTOPUS_CODEX_HOME must be an absolute directory path"
                );
                (
                    executable,
                    profile
                        .canonicalize()
                        .context("Could not find the dedicated Codex profile")?,
                    None,
                )
            } else {
                let root = data.join("codex-plugin");
                let profile = root.join("profile");
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(&profile)?;
                ensure!(
                    profile.canonicalize()? == profile,
                    "Codex plugin profile must be a real directory"
                );
                let runtime = root.join("runtime");
                (runtime.join("bin/codex"), profile, Some(runtime))
            };
        ensure!(
            profile.is_dir() && profile.metadata()?.permissions().mode() & 0o077 == 0,
            "OCTOPUS_CODEX_HOME must be a private directory (mode 0700)"
        );
        let runs = data.join("codex-runs");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&runs)?;
        ensure!(
            runs.canonicalize()? == runs,
            "Codex runtime directory must be a real directory"
        );
        Ok(Self {
            executable,
            profile,
            runs,
            managed_runtime,
        })
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.executable);
        command
            .env_clear()
            .env(
                "PATH",
                std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into()),
            )
            .env("HOME", &self.profile)
            .env("CODEX_HOME", &self.profile)
            .env("LANG", "C.UTF-8")
            .current_dir(&self.profile)
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if self.managed_runtime.is_some() {
            command.args(["-c", "cli_auth_credentials_store=\"file\""]);
        }
        command
    }

    pub fn prepare_hooks(&self) -> Result<()> {
        if self.managed_runtime.is_none() {
            return Ok(());
        }
        let path = self.profile.join("hooks.json");
        let expected = hook_document()?;
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => file.write_all(&serde_json::to_vec_pretty(&expected)?)?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let actual: Value =
                    serde_json::from_str(&read_limited(File::open(path)?, CONTEXT_LIMIT)?)?;
                ensure!(
                    actual == expected,
                    "The managed Octopus hooks have changed on the server"
                );
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    pub async fn ask(&self, sandbox: &Sandbox, job: &Job, prompt: &str) -> Result<String> {
        let run = tempfile::tempdir_in(&self.runs)?;
        let context = ProjectContext {
            task_id: job.task.id.clone(),
            task_title: job.task.title.clone(),
            project_id: job.task.project_id.clone(),
            workspace: sandbox.workspace(&job.task.project_id)?,
        };
        fs::write(
            run.path().join("context.json"),
            serde_json::to_vec(&context)?,
        )?;
        let output = run.path().join("reply.txt");
        let binary = std::env::current_exe()?;
        let mcp_command = toml_value(binary.as_os_str())?;
        let mcp_run = toml_value(run.path().as_os_str())?;
        let mut command = self.command();
        command
            .env(RUN_ENV, run.path())
            .current_dir(run.path())
            .args([
                "-a",
                "never",
                "-c",
                "features.shell_tool=false",
                "-c",
                "features.view_image=false",
                "-c",
                "features.image_generation=false",
                "-c",
                "web_search=\"disabled\"",
            ])
            .args(["-c", &format!("mcp_servers.octopus.command={mcp_command}")])
            .args([
                "-c",
                "mcp_servers.octopus.args=[\"mcp\"]",
                "-c",
                "mcp_servers.octopus.required=true",
                "-c",
                "mcp_servers.octopus.default_tools_approval_mode=\"approve\"",
            ])
            .args([
                "-c",
                &format!("mcp_servers.octopus.env.{RUN_ENV}={mcp_run}"),
            ])
            .args([
                "exec",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "--output-last-message",
            ])
            .arg(&output)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().context("Could not start the Codex CLI")?;
        let mut stdin = child.stdin.take().context("Could not open Codex input")?;
        let result = tokio::time::timeout(Duration::from_secs(180), async {
            stdin.write_all(b"You are assisting the Octopus Main Agent. Use the octopus MCP project tools to inspect files and write requested UTF-8 text changes in the current project. Return your findings and the paths you changed to the Main Agent.\n\n").await?;
            stdin.write_all(prompt.as_bytes()).await?;
            drop(stdin);
            child.wait().await
        }).await.context("Codex did not finish within three minutes")?
            .context("Could not communicate with the Codex CLI")?;
        ensure!(
            result.success(),
            "Codex exited unsuccessfully. Check the dedicated profile login and CLI configuration."
        );
        let reply = read_limited(
            File::open(output).context("Codex produced no final message")?,
            CONTEXT_LIMIT,
        )?;
        ensure!(!reply.trim().is_empty(), "Codex returned an empty reply");
        let hooks = read_limited(File::open(run.path().join("hooks.log"))
            .context("Codex hooks did not run. Review and trust the profile's Octopus hooks with /hooks.")?, 4096)?;
        ensure!(
            hooks.lines().any(|event| event == "SessionStart")
                && hooks.lines().any(|event| event == "Stop"),
            "Codex did not report both SessionStart and Stop. Check the profile's Octopus hooks."
        );
        Ok(format!("Codex SessionStart → Stop\n\n{}", reply.trim()))
    }
}

fn toml_value(path: &std::ffi::OsStr) -> Result<String> {
    Ok(serde_json::to_string(
        path.to_str()
            .context("Codex connector paths must be UTF-8")?,
    )?)
}

pub fn hook_command() -> Result<String> {
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("Octopus path must be UTF-8")?;
    Ok(format!("'{}' codex-hook", exe.replace('\'', "'\\''")))
}

fn hook_document() -> Result<Value> {
    let command = hook_command()?;
    let handler = json!([{ "hooks": [{ "type":"command", "command":command, "timeout": 5 }] }]);
    Ok(json!({"hooks":{"SessionStart":handler,"Stop":handler}}))
}

pub fn hook_config() -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&hook_document()?)?);
    Ok(())
}

pub fn receive_hook() -> Result<()> {
    let Some(run) = std::env::var_os(RUN_ENV).map(PathBuf::from) else {
        return Ok(());
    };
    let input: HookInput = serde_json::from_str(&read_limited(io::stdin().lock(), CONTEXT_LIMIT)?)?;
    if matches!(input.hook_event_name.as_str(), "SessionStart" | "Stop") {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(run.join("hooks.log"))?;
        writeln!(file, "{}", input.hook_event_name)?;
    }
    Ok(())
}

pub fn mcp() -> Result<()> {
    let context = std::env::var_os(RUN_ENV)
        .map(PathBuf::from)
        .map(|run| -> Result<ProjectContext> {
            Ok(serde_json::from_str(&read_limited(
                File::open(run.join("context.json"))?,
                CONTEXT_LIMIT,
            )?)?)
        })
        .transpose()?;
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut stdin)
            .take((CONTEXT_LIMIT * 7 + 1) as u64)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        ensure!(
            line.len() <= CONTEXT_LIMIT * 7,
            "MCP request exceeds size limit"
        );
        if let Some(response) = mcp_response(&line, context.as_ref()) {
            serde_json::to_writer(&mut stdout, &response)?;
            writeln!(stdout)?;
            stdout.flush()?;
        }
    }
}

fn mcp_response(line: &[u8], context: Option<&ProjectContext>) -> Option<Value> {
    let Ok(request) = serde_json::from_slice::<Value>(line) else {
        return Some(rpc_error(Value::Null, -32700, "Parse error"));
    };
    if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
        return Some(rpc_error(request["id"].clone(), -32600, "Invalid Request"));
    }
    let id = request.get("id")?.clone();
    let params = &request["params"];
    let result = match request["method"].as_str()? {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|version| {
                    matches!(
                        *version,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
                "serverInfo":{"name":"octopus","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":[
            {"name":"project_context","description":"Read the current Octopus project and task metadata, including top-level file names.",
             "inputSchema":{"type":"object","properties":{},"additionalProperties":false},"annotations":{"readOnlyHint":true}},
            {"name":"read_project_file","description":"Read a UTF-8 file in the current Octopus project's workspace.",
             "inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false},"annotations":{"readOnlyHint":true}},
            {"name":"write_project_file","description":"Create or replace a UTF-8 text file in an existing directory of the current project (up to 64 KiB).",
             "inputSchema":{"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"],"additionalProperties":false},"annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false}}
        ]}),
        "tools/call" => {
            let result = match params["name"].as_str() {
                Some("project_context") => context
                    .context("No active Octopus delegation")
                    .and_then(project_context),
                Some("read_project_file") => context
                    .context("No active Octopus delegation")
                    .and_then(|context| {
                        read_project_file(
                            context,
                            params["arguments"]["path"]
                                .as_str()
                                .context("Set a relative file path")?,
                        )
                    }),
                Some("write_project_file") => context
                    .context("No active Octopus delegation")
                    .and_then(|context| {
                        let args = &params["arguments"];
                        write_project_file(
                            context,
                            args["path"].as_str().context("Set a relative file path")?,
                            args["content"].as_str().context("Set UTF-8 text content")?,
                        )
                    }),
                _ => return Some(rpc_error(id, -32602, "Unknown tool")),
            };
            match result {
                Ok(text) => json!({"content":[{"type":"text","text":text}],"isError":false}),
                Err(error) => {
                    json!({"content":[{"type":"text","text":error.to_string()}],"isError":true})
                }
            }
        }
        _ => return Some(rpc_error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn project_context(context: &ProjectContext) -> Result<String> {
    let mut files: Vec<_> = fs::read_dir(&context.workspace)
        .context("Could not list the project workspace")?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .take(64)
        .collect();
    files.sort_unstable();
    Ok(json!({"task_id":context.task_id,"task_title":context.task_title,"project_id":context.project_id,"entries":files}).to_string())
}

fn project_path(value: &str) -> Result<&Path> {
    let path = Path::new(value);
    ensure!(
        !value.is_empty()
            && path.components().all(|part| matches!(part,
        Component::Normal(name) if !name.as_encoded_bytes().starts_with(b"."))),
        "Use a relative path to a visible project file"
    );
    Ok(path)
}

fn write_project_file(context: &ProjectContext, value: &str, content: &str) -> Result<String> {
    use std::os::fd::AsRawFd;
    let path = project_path(value)?;
    ensure!(
        content.len() <= CONTEXT_LIMIT && !content.contains('\0'),
        "Choose UTF-8 text of at most 64 KiB"
    );
    let root = File::open(&context.workspace)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let resolve = ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV;
    let directory = openat2(
        &root,
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        resolve,
    )?;
    let name = path.file_name().context("Set a file name")?;
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let permissions = match openat2(&directory, name, flags, Mode::empty(), resolve) {
        Ok(fd) => {
            let file = File::from(fd);
            let meta = file.metadata()?;
            ensure!(meta.is_file(), "Choose a regular project file");
            ensure!(
                !read_limited(file, CONTEXT_LIMIT)?.contains('\0'),
                "Choose a UTF-8 text file"
            );
            Some(meta.permissions().mode() & 0o777)
        }
        Err(rustix::io::Errno::NOENT) => None,
        Err(error) => return Err(error.into()),
    };
    // Keep the validated parent pinned, including during the atomic replacement.
    let anchored = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
    let mut temporary = tempfile::NamedTempFile::new_in(&anchored)?;
    temporary.write_all(content.as_bytes())?;
    if let Some(mode) = permissions {
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(mode))?;
    }
    temporary.as_file().sync_all()?;
    if permissions.is_some() {
        temporary.persist(anchored.join(name))?;
    } else {
        temporary.persist_noclobber(anchored.join(name))?;
    }
    Ok(json!({"path":value,"bytes":content.len()}).to_string())
}

fn read_project_file(context: &ProjectContext, value: &str) -> Result<String> {
    let path = project_path(value)?;
    let directory =
        File::open(&context.workspace).context("Could not open the project workspace")?;
    let descriptor = openat2(
        &directory,
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )
    .context("Could not open the project file")?;
    let file = File::from(descriptor);
    ensure!(file.metadata()?.is_file(), "Choose a regular project file");
    read_limited(file, CONTEXT_LIMIT)
}

fn read_limited(reader: impl Read, max: usize) -> Result<String> {
    let mut bytes = Vec::new();
    reader.take((max + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= max, "Input exceeds the size limit");
    String::from_utf8(bytes).context("Input must be UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_routes_tools_to_current_project_and_blocks_symlinks() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        fs::create_dir(&workspace).unwrap();
        fs::write(workspace.join("project.txt"), "project evidence").unwrap();
        fs::write(root.path().join("private.txt"), "outside the project").unwrap();
        std::os::unix::fs::symlink("../private.txt", workspace.join("external.txt")).unwrap();
        let context = ProjectContext {
            task_id: "home".into(),
            task_title: "Home".into(),
            project_id: "home".into(),
            workspace,
        };
        let call = |name: &str, arguments: Value| {
            let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}});
            mcp_response(&serde_json::to_vec(&request).unwrap(), Some(&context)).unwrap()
        };
        let metadata = call("project_context", json!({}));
        let metadata: Value =
            serde_json::from_str(metadata["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(metadata["task_id"], "home");
        assert_eq!(
            call("read_project_file", json!({"path":"project.txt"}))["result"]["content"][0]["text"],
            "project evidence"
        );
        for content in ["初稿", "第二版"] {
            assert_eq!(
                call(
                    "write_project_file",
                    json!({"path":"note.md","content":content})
                )["result"]["isError"],
                false
            );
            assert_eq!(
                fs::read_to_string(context.workspace.join("note.md")).unwrap(),
                content
            );
        }
        for path in [
            "../private.txt",
            "external.txt",
            "/etc/passwd",
            ".git/config",
        ] {
            assert_eq!(
                call(
                    "write_project_file",
                    json!({"path":path,"content":"rejected"})
                )["result"]["isError"],
                true
            );
            assert_eq!(
                call("read_project_file", json!({"path":path}))["result"]["isError"],
                true
            );
        }
    }
}
