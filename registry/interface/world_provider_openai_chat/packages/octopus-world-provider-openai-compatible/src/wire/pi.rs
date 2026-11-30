use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use octopus_interfaces::InterfaceArtifactFile;
use octopus_provider_run_authoring::{ProviderEmission, ProviderEmissionRoute};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Take};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::*;

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Event {
    Delta {
        text: String,
    },
    Notice {
        text: String,
    },
    Confirmation {
        id: String,
        title: String,
        message: String,
    },
    Complete {
        response: Value,
    },
    Error {
        message: String,
    },
}

pub(super) async fn execute(
    config: &ProviderConfig,
    body: &Value,
    request_bytes: &[u8],
    instructions: Option<&str>,
    dispatch: &DispatchAdmission<'_>,
) -> Result<WireOutcome, ProviderDriverError> {
    let endpoint = endpoint_evidence(&config.endpoint);
    let auth = config.auth.as_ref().ok_or_else(|| {
        ProviderDriverError::failed_closed("pi_auth_missing", "Pi requires an OpenRouter API key")
    })?;
    let authorization = auth_header_value(auth, dispatch.credential, &endpoint).await?;
    let api_key = authorization
        .to_str()
        .ok()
        .and_then(|header| header.strip_prefix(&auth.value_prefix))
        .filter(|key| !key.is_empty())
        .ok_or_else(|| {
            ProviderDriverError::failed_closed("pi_auth_invalid", "Pi API key is invalid")
        })?;
    let mut base_url = config.endpoint.clone();
    let path = base_url
        .path()
        .strip_suffix("/chat/completions")
        .ok_or_else(|| {
            ProviderDriverError::failed_closed(
                "pi_endpoint_invalid",
                "Pi requires the chat completions route",
            )
        })?
        .to_owned();
    base_url.set_path(&path);
    let headers = config
        .headers
        .iter()
        .map(|(key, value)| {
            value
                .to_str()
                .map(|value| (key.as_str(), value))
                .map_err(|_| {
                    ProviderDriverError::failed_closed(
                        "pi_header_invalid",
                        "Pi requires UTF-8 request headers",
                    )
                })
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let runner = runner_path()?;
    let input = serde_json::to_vec(&json!({
        "request": body,
        "apiKey": api_key,
        "baseUrl": base_url.as_str(),
        "headers": headers,
        "instructions": instructions,
    }))
    .map_err(|error| ProviderDriverError::protocol("pi_request_invalid", error.to_string()))?;

    dispatch
        .admit("POST", "http", &config.endpoint, request_bytes)
        .await
        .map_err(|error| {
            ProviderDriverError::failed_closed("transport_dispatch_not_admitted", error)
        })?;
    start_physical_credential_attempt(config, dispatch.credential)?;
    let mut event_count = 0;
    let mut delta_count = 0;
    let mut buffer = Vec::new();
    let exchange = async {
        let PiRunner {
            _child,
            mut stdin,
            mut reader,
        } = PiRunner::start(&runner, config.max_response_bytes as u64).await?;
        stdin.write_all(&input).await.map_err(io_error)?;
        stdin.write_all(b"\n").await.map_err(io_error)?;
        loop {
            buffer.clear();
            if reader
                .read_until(b'\n', &mut buffer)
                .await
                .map_err(io_error)?
                == 0
            {
                return Err(ProviderDriverError::failed_closed(
                    "pi_stream_disconnected",
                    "Pi exited before producing a complete reply",
                ));
            }
            event_count += 1;
            match serde_json::from_slice::<Event>(&buffer).map_err(|_| {
                ProviderDriverError::protocol(
                    "pi_event_invalid",
                    "Pi sent a malformed or oversized event",
                )
            })? {
                Event::Delta { text } => {
                    let payload =
                        serde_json::to_vec(&json!({ "text": text, "phase": "final_answer" }))
                            .map_err(|error| {
                                ProviderDriverError::protocol("pi_delta_invalid", error.to_string())
                            })?;
                    let artifact = InterfaceArtifactFile::write(
                        dispatch.output_root,
                        "agent.message.delta",
                        &payload,
                    )
                    .map_err(|error| {
                        ProviderDriverError::protocol("pi_delta_invalid", error.to_string())
                    })?;
                    dispatch
                        .handoff
                        .hand_observation(
                            ProviderEmission {
                                artifact,
                                route: ProviderEmissionRoute::ClientProjection,
                            },
                            false,
                        )
                        .await
                        .map_err(|error| {
                            ProviderDriverError::failed_closed("pi_delta_not_admitted", error)
                        })?;
                    delta_count += 1;
                }
                Event::Notice { text } => {
                    let payload =
                        serde_json::to_vec(&json!({ "phase": "commentary", "text": text }))
                            .map_err(|error| {
                                ProviderDriverError::protocol(
                                    "pi_notice_invalid",
                                    error.to_string(),
                                )
                            })?;
                    let artifact = InterfaceArtifactFile::write(
                        dispatch.output_root,
                        "turn.agent_message",
                        &payload,
                    )
                    .map_err(|error| {
                        ProviderDriverError::protocol("pi_notice_invalid", error.to_string())
                    })?;
                    dispatch
                        .handoff
                        .hand_observation(
                            ProviderEmission {
                                artifact,
                                route: ProviderEmissionRoute::ClientProjection,
                            },
                            false,
                        )
                        .await
                        .map_err(|error| {
                            ProviderDriverError::failed_closed("pi_notice_not_admitted", error)
                        })?;
                }
                Event::Confirmation { id, title, message } => {
                    let approved = confirm(dispatch, &id, &title, &message).await?;
                    let response = serde_json::to_vec(&json!({ "id": id, "approved": approved }))
                        .map_err(|error| {
                        ProviderDriverError::protocol("pi_confirmation_invalid", error.to_string())
                    })?;
                    stdin.write_all(&response).await.map_err(io_error)?;
                    stdin.write_all(b"\n").await.map_err(io_error)?;
                }
                Event::Complete { response } => return Ok(response),
                Event::Error { message } => {
                    return Err(ProviderDriverError::failed_closed(
                        "pi_upstream_error",
                        message.replace(api_key, "[redacted]"),
                    ));
                }
            }
        }
    };
    let response = tokio::time::timeout(config.request_timeout, exchange)
        .await
        .map_err(|_| {
            ProviderDriverError::failed_closed(
                "pi_stream_timeout",
                "Pi did not finish before the request deadline",
            )
        })??;
    Ok(WireOutcome {
        response,
        evidence: ProviderResponseEvidence {
            endpoint,
            http: http_evidence(200, &HeaderMap::new()),
            body: body_evidence(&buffer),
            stream: StreamEvidence {
                requested: true,
                data_events: event_count,
                transport_chunks: delta_count,
                done: true,
            },
        },
    })
}

struct PiRunner {
    _child: Child,
    stdin: ChildStdin,
    reader: BufReader<Take<ChildStdout>>,
}

impl PiRunner {
    async fn start(runner: &Path, max_response_bytes: u64) -> Result<Self, ProviderDriverError> {
        let mut command = Command::new("node");
        command
            .arg(runner)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .env_clear();
        for name in [
            "PATH",
            "SystemRoot",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "NO_PROXY",
            "NODE_EXTRA_CA_CERTS",
            "LD_LIBRARY_PATH",
            "NODE_ICU_DATA",
            "OCTOPUS_PI_RESOURCE_ROOT",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.env("NODE_USE_ENV_PROXY", "1");
        let mut child = command.spawn().map_err(|error| {
            ProviderDriverError::failed_closed(
                "pi_start_failed",
                format!("Could not start the Pi Node.js process: {error}"),
            )
        })?;
        let stdin = child.stdin.take().expect("Pi stdin was piped");
        let stdout = child.stdout.take().expect("Pi stdout was piped");
        let mut reader = BufReader::new(stdout.take(max_response_bytes));
        let mut stderr = child.stderr.take().expect("Pi stderr was piped");
        let capture = tokio::spawn(async move {
            let mut prefix = Vec::new();
            let _ = (&mut stderr).take(4096).read_to_end(&mut prefix).await;
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
            prefix
        });

        // The runner acknowledges that its modules loaded before it receives the invocation.
        let mut ready = Vec::new();
        let length = (&mut reader)
            .take(1024)
            .read_until(b'\n', &mut ready)
            .await
            .map_err(io_error)?;
        if length == 0 {
            let (status, stderr) = tokio::time::timeout(Duration::from_secs(2), async {
                let (status, stderr) = tokio::join!(child.wait(), capture);
                (status.ok(), stderr.unwrap_or_default())
            })
            .await
            .unwrap_or_default();
            return Err(ProviderDriverError::failed_closed(
                "pi_start_failed",
                startup_failure(status, &stderr),
            ));
        }
        let ready = serde_json::from_slice::<Value>(&ready).ok();
        if !ready.is_some_and(|frame| frame["kind"] == "ready" && frame["engine"] == "pi") {
            return Err(ProviderDriverError::protocol(
                "pi_start_invalid",
                "Pi runner did not send its startup acknowledgment. Use the runner from the same release.",
            ));
        }
        Ok(Self {
            _child: child,
            stdin,
            reader,
        })
    }
}

fn runner_path() -> Result<PathBuf, ProviderDriverError> {
    let installation = std::env::var_os("OCTOPUS_INSTALLATION_ROOT")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| {
            ProviderDriverError::failed_closed(
                "pi_installation_missing",
                "Start the Agent Server from a packaged Pi runtime",
            )
        })?;
    let runner = installation.join("pi").join("turn.mjs");
    if !runner.is_file() {
        return Err(ProviderDriverError::failed_closed(
            "pi_installation_missing",
            "The packaged Pi runner is missing",
        ));
    }
    Ok(runner)
}

fn startup_failure(status: Option<ExitStatus>, stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr);
    if let Some(name) = stderr.lines().find_map(|line| {
        let name = line
            .strip_prefix("Error loading shared library ")?
            .split(':')
            .next()?;
        (name.len() <= 128
            && !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)))
        .then_some(name)
    }) {
        return format!(
            "Pi Node.js could not load {name}. Check LD_LIBRARY_PATH and the runtime libraries."
        );
    }
    if stderr.contains("RGI_Emoji") && stderr.contains("Invalid property name") {
        return "Pi Node.js could not load ICU data for Unicode emoji support. Check NODE_ICU_DATA.".into();
    }
    match status {
        Some(status) => format!("Pi Node.js exited before startup acknowledgment ({status})."),
        None => "Pi Node.js closed its output before startup acknowledgment.".into(),
    }
}

pub async fn probe_pi_runner() -> Result<(), String> {
    let runner = runner_path().map_err(|error| error.evidence().message.clone())?;
    tokio::time::timeout(Duration::from_secs(10), PiRunner::start(&runner, 4096))
        .await
        .map_err(|_| "Pi Node.js did not acknowledge startup within 10 seconds".to_string())?
        .map_err(|error| error.evidence().message.clone())?;
    Ok(())
}

async fn confirm(
    dispatch: &DispatchAdmission<'_>,
    id: &str,
    title: &str,
    message: &str,
) -> Result<bool, ProviderDriverError> {
    let Some((ctx, run)) = dispatch.control else {
        return Ok(false);
    };
    let payload = serde_json::to_vec(&json!({
        "kind": "pi_extension",
        "request_id": id,
        "title": title,
        "detail": { "reason": message },
    }))
    .map_err(|error| ProviderDriverError::protocol("pi_confirmation_invalid", error.to_string()))?;
    let artifact =
        InterfaceArtifactFile::write(dispatch.output_root, "operator.approval.request", &payload)
            .map_err(|error| {
            ProviderDriverError::protocol("pi_confirmation_invalid", error.to_string())
        })?;
    dispatch
        .handoff
        .hand_observation(
            ProviderEmission {
                artifact,
                route: ProviderEmissionRoute::ClientProjection,
            },
            false,
        )
        .await
        .map_err(|error| {
            ProviderDriverError::failed_closed("pi_confirmation_not_admitted", error)
        })?;
    let response = crate::life::wait_for_pi_input(
        ctx,
        run,
        dispatch.source_movement_seq,
        "operator.approval.response",
        |payload| {
            let decision = &payload["operator_approval_response"];
            (decision["request_id"].as_str() == Some(id)).then(|| decision["decision"] == "accept")
        },
    );
    match tokio::time::timeout(std::time::Duration::from_secs(60), response).await {
        Ok(Ok(approved)) => Ok(approved),
        Ok(Err(error)) => Err(ProviderDriverError::failed_closed(
            "pi_confirmation_failed",
            error,
        )),
        Err(_) => Ok(false),
    }
}

fn io_error(error: std::io::Error) -> ProviderDriverError {
    ProviderDriverError::failed_closed(
        "pi_stream_disconnected",
        format!("Pi transport stopped: {error}"),
    )
}
