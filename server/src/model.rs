use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use octopus_protocol::{Action, Role};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    sandbox::Sandbox,
    store::{Job, Store},
};

const MAX_TOOL_CALLS: usize = 4;
const MAX_REPLY_BYTES: usize = 256 * 1024;

#[derive(Clone)]
pub struct Ollama {
    endpoint: Url,
    client: Client,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ModelMessage {
    role: String,
    content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ToolCall {
    function: ToolFunction,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ToolFunction {
    name: String,
    arguments: Value,
}

#[derive(Deserialize)]
struct Reply {
    message: ModelMessage,
}

impl Ollama {
    pub fn new(origin: &str) -> Result<Self> {
        let mut endpoint = Url::parse(origin).context("Invalid OCTOPUS_OLLAMA_URL")?;
        let localhost = matches!(
            endpoint.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]")
        );
        ensure!(
            (endpoint.scheme() == "https" || (endpoint.scheme() == "http" && localhost))
                && endpoint.host().is_some()
                && endpoint.username().is_empty()
                && endpoint.password().is_none()
                && endpoint.path() == "/"
                && endpoint.query().is_none()
                && endpoint.fragment().is_none(),
            "OCTOPUS_OLLAMA_URL must be an HTTPS origin or a loopback HTTP origin",
        );
        endpoint.set_path("/api/chat");
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self { endpoint, client })
    }

    async fn reply(
        &self,
        model: &str,
        messages: &[ModelMessage],
        commands: bool,
    ) -> Result<ModelMessage> {
        let mut payload = json!({
            "model": model,
            "messages": messages,
            "stream": false,
            "options": {"num_predict": 2048},
        });
        if commands {
            payload["tools"] = json!([{
                "type": "function",
                "function": {
                    "name": "workspace_command",
                    "description": "Run a command in the current project's isolated Debian workspace.",
                    "parameters": {
                        "type": "object",
                        "properties": {"command": {"type": "string"}},
                        "required": ["command"],
                        "additionalProperties": false
                    }
                }
            }]);
        }
        let mut response = self
            .client
            .post(self.endpoint.clone())
            .json(&payload)
            .send()
            .await
            .context("Could not reach Ollama")?;
        ensure!(
            response.status().is_success(),
            "Ollama returned HTTP {}",
            response.status()
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .context("Could not read Ollama response")?
        {
            ensure!(
                bytes.len() + chunk.len() <= MAX_REPLY_BYTES,
                "Ollama response exceeds the size limit"
            );
            bytes.extend_from_slice(&chunk);
        }
        let reply: Reply =
            serde_json::from_slice(&bytes).context("Ollama returned an invalid chat response")?;
        Ok(reply.message)
    }
}

impl ModelMessage {
    fn text(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_name: None,
        }
    }
}

pub async fn execute(
    job: &Job,
    provider: Option<&Ollama>,
    sandbox: &Sandbox,
    store: &Store,
) -> Result<String> {
    if job.action == Action::Command {
        ensure!(
            job.workspace_commands,
            "Workspace commands are disabled for this Agent"
        );
        let message = job.history.last().context("Command input is unavailable")?;
        return sandbox
            .run(store, &job.task.id, &job.task.project_id, &message.text)
            .await;
    }

    let provider = provider.context("Configure Ollama on the Linux host to use chat")?;
    ensure!(
        !job.model.is_empty(),
        "Choose an Ollama model for this Agent"
    );
    let mut messages = vec![ModelMessage::text(
        "system",
        format!(
            "You are Octopus. Work within the current project. Ask the user for missing requirements.\n{}",
            job.instructions
        ),
    )];
    messages.extend(job.history.iter().filter_map(|message| {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool | Role::Error => return None,
        };
        Some(ModelMessage::text(role, message.text.clone()))
    }));

    let mut remaining = MAX_TOOL_CALLS;
    loop {
        let reply = provider
            .reply(&job.model, &messages, job.workspace_commands)
            .await?;
        if reply.tool_calls.is_empty() {
            ensure!(
                !reply.content.trim().is_empty(),
                "Ollama returned an empty reply"
            );
            return Ok(reply
                .content
                .chars()
                .take(octopus_protocol::MESSAGE_BYTES)
                .collect());
        }
        ensure!(
            job.workspace_commands && reply.tool_calls.len() <= remaining,
            "Agent reached its workspace command limit"
        );
        remaining -= reply.tool_calls.len();
        let mut results = Vec::new();
        for call in &reply.tool_calls {
            if call.function.name != "workspace_command" {
                bail!("Ollama selected an unknown tool");
            }
            let shell = call.function.arguments["command"]
                .as_str()
                .context("Ollama submitted an invalid workspace command")?;
            ensure!(
                !shell.trim().is_empty() && shell.len() <= octopus_protocol::MESSAGE_BYTES,
                "Workspace command exceeds its input limit"
            );
            let output = match sandbox
                .run(store, &job.task.id, &job.task.project_id, shell)
                .await
            {
                Ok(output) => output,
                Err(error) => error.to_string(),
            };
            store.add_tool_output(&job.task.id, &format!("$ {shell}\n{output}"))?;
            let mut result = ModelMessage::text("tool", output);
            result.tool_name = Some(call.function.name.clone());
            results.push(result);
        }
        messages.push(reply);
        messages.extend(results);
    }
}
