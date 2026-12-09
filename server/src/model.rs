use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use octopus_protocol::{
    Action, MainOptions, ModelCapabilities, ProviderKind, ReasoningValue, Role,
};
use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::{
    codex::{self, Codex},
    proxy::{self, ProxiedClient},
    sandbox::Sandbox,
    store::{Job, Store},
};

const MAX_TOOL_CALLS: usize = 4;
const MAX_REPLY_BYTES: usize = 256 * 1024;
const OPENROUTER_ENDPOINT: &str = "https://openrouter.ai/api/v1/chat/completions";
const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

pub struct Providers {
    backends: Vec<Backend>,
    pub default: ProviderKind,
}

struct Backend {
    kind: ProviderKind,
    endpoint: Url,
    client: ProxiedClient,
    authorization: Option<HeaderValue>,
    capabilities: Mutex<Option<(String, Instant, ModelCapabilities)>>,
}

#[derive(Deserialize)]
struct WireCall {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    function: WireFunction,
}

#[derive(Deserialize)]
struct WireFunction {
    name: String,
    arguments: Value,
}

#[derive(Deserialize)]
struct WorkspaceCommand {
    command: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CodexPrompt {
    prompt: String,
}

enum ToolAction {
    Command(String),
    Codex(String),
}

impl ToolAction {
    fn name(&self) -> &'static str {
        match self {
            Self::Command(_) => "workspace_command",
            Self::Codex(_) => codex::TOOL,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Toolset {
    workspace: bool,
    codex: bool,
    web_search: bool,
}

struct ToolCall {
    id: Option<String>,
    action: ToolAction,
}

struct Reply {
    content: Option<String>,
    assistant: Value,
    calls: Vec<ToolCall>,
}

impl Providers {
    pub fn from_env() -> Result<Self> {
        let mut backends = Vec::new();
        if let Some(origin) = env_var("OCTOPUS_OLLAMA_URL")? {
            backends.push(Backend::new(
                ProviderKind::Ollama,
                ollama_endpoint(&origin)?,
                None,
                "OCTOPUS_OLLAMA_URL",
            )?);
        }
        if let Some(key) = env_var_with_alias(
            "OCTOPUS_OPENROUTER_API_KEY",
            "OCTOPUS_PROVIDER_OPENROUTER_API_KEY",
        )? {
            backends.push(Backend::new(
                ProviderKind::OpenRouter,
                Url::parse(OPENROUTER_ENDPOINT)?,
                Some(&key),
                "OCTOPUS_OPENROUTER_API_KEY",
            )?);
        }
        if let Some(key) =
            env_var_with_alias("OCTOPUS_OPENAI_API_KEY", "OCTOPUS_PROVIDER_OPENAI_API_KEY")?
        {
            let base = env_var_with_alias(
                "OCTOPUS_OPENAI_BASE_URL",
                "OCTOPUS_PROVIDER_OPENAI_API_BASE_URL",
            )?
            .unwrap_or_else(|| DEFAULT_OPENAI_BASE_URL.into());
            backends.push(Backend::new(
                ProviderKind::OpenAI,
                openai_endpoint(&base)?,
                Some(&key),
                "OCTOPUS_OPENAI_API_KEY",
            )?);
        }
        let default = match std::env::var("OCTOPUS_PROVIDER") {
            Ok(value) => {
                let kind: ProviderKind = value.parse().map_err(|_| {
                    anyhow::anyhow!("OCTOPUS_PROVIDER must be ollama, openrouter, or openai")
                })?;
                ensure!(
                    backends.iter().any(|backend| backend.kind == kind),
                    "Configure {} before selecting it as OCTOPUS_PROVIDER",
                    kind.label(),
                );
                kind
            }
            Err(std::env::VarError::NotPresent) => backends
                .first()
                .map_or(ProviderKind::Ollama, |backend| backend.kind),
            Err(error) => return Err(error).context("Invalid OCTOPUS_PROVIDER"),
        };
        Ok(Self { backends, default })
    }

    pub fn default_model(&self) -> Result<String> {
        if let Some(model) = env_var("OCTOPUS_MODEL")? {
            return Ok(model);
        }
        if self.default == ProviderKind::OpenAI
            && let Some(model) = env_var("OCTOPUS_PROVIDER_OPENAI_API_MODEL")?
        {
            return Ok(model);
        }
        Ok(String::new())
    }

    pub fn available(&self) -> Vec<ProviderKind> {
        self.backends.iter().map(|backend| backend.kind).collect()
    }

    pub fn has(&self, kind: ProviderKind) -> bool {
        self.backend(kind).is_some()
    }

    pub async fn capabilities(&self, model: &str, refresh: bool) -> Result<ModelCapabilities> {
        if model.is_empty() {
            return Ok(ModelCapabilities::default());
        }
        self.backend(self.default)
            .context("Model provider is not configured")?
            .capabilities(model, refresh)
            .await
    }

    fn backend(&self, kind: ProviderKind) -> Option<&Backend> {
        self.backends.iter().find(|backend| backend.kind == kind)
    }
}

fn env_var(key: &str) -> Result<Option<String>> {
    match std::env::var(key) {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Invalid {key}")),
    }
}

fn env_var_with_alias(primary: &str, alias: &str) -> Result<Option<String>> {
    match (env_var(primary)?, env_var(alias)?) {
        (Some(a), Some(b)) => {
            ensure!(
                a == b,
                "{primary} and {alias} are both set with different values"
            );
            Ok(Some(a))
        }
        (Some(value), None) | (None, Some(value)) => Ok(Some(value)),
        (None, None) => Ok(None),
    }
}

fn ollama_endpoint(origin: &str) -> Result<Url> {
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
    Ok(endpoint)
}

fn openai_endpoint(base: &str) -> Result<Url> {
    let mut endpoint = Url::parse(base).context("Invalid OCTOPUS_OPENAI_BASE_URL")?;
    ensure!(
        matches!(endpoint.scheme(), "https" | "http")
            && endpoint.host().is_some()
            && endpoint.username().is_empty()
            && endpoint.password().is_none()
            && endpoint.query().is_none()
            && endpoint.fragment().is_none(),
        "OCTOPUS_OPENAI_BASE_URL must be an HTTP or HTTPS URL without credentials, query, or fragment",
    );
    let trimmed = endpoint.path().trim_end_matches('/');
    let path = if trimmed.ends_with("/chat/completions") {
        trimmed.to_owned()
    } else if trimmed.is_empty() {
        "/v1/chat/completions".into()
    } else {
        format!("{trimmed}/chat/completions")
    };
    endpoint.set_path(&path);
    Ok(endpoint)
}

impl Backend {
    fn new(kind: ProviderKind, endpoint: Url, key: Option<&str>, key_env: &str) -> Result<Self> {
        let client = proxy::build_client(
            Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(120)),
        )?;
        Self::with_client(kind, endpoint, key, key_env, client)
    }

    #[cfg(test)]
    fn new_direct(kind: ProviderKind, endpoint: Url, key: Option<&str>) -> Result<Self> {
        let client = proxy::build_client_direct(
            Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(120)),
        )?;
        Self::with_client(kind, endpoint, key, "API_KEY", client)
    }

    fn with_client(
        kind: ProviderKind,
        endpoint: Url,
        key: Option<&str>,
        key_env: &str,
        client: ProxiedClient,
    ) -> Result<Self> {
        let authorization = key
            .map(|key| {
                let key = key.trim();
                ensure!(!key.is_empty(), "{key_env} is empty");
                let mut value = HeaderValue::from_str(&format!("Bearer {key}"))
                    .with_context(|| format!("Invalid {key_env}"))?;
                value.set_sensitive(true);
                Ok::<_, anyhow::Error>(value)
            })
            .transpose()?;
        Ok(Self {
            kind,
            endpoint,
            client,
            authorization,
            capabilities: Mutex::new(None),
        })
    }

    async fn capabilities(&self, model: &str, refresh: bool) -> Result<ModelCapabilities> {
        let mut cache = self.capabilities.lock().await;
        if !refresh
            && let Some((cached_model, time, capabilities)) = cache.as_ref()
            && cached_model == model
            && time.elapsed() < Duration::from_secs(300)
        {
            return Ok(capabilities.clone());
        }
        let capabilities = match self.kind {
            ProviderKind::Ollama => {
                let mut url = self.endpoint.clone();
                url.set_path("/api/show");
                let value = self
                    .request_json(
                        self.client
                            .post(url)
                            .json(&json!({"model": model}))
                            .timeout(Duration::from_secs(8)),
                        12 * 1024 * 1024,
                    )
                    .await?;
                ollama_capabilities(&value)
            }
            ProviderKind::OpenRouter => {
                let mut url = self.endpoint.clone();
                url.set_path("/api/v1/models");
                let value = self
                    .request_json(
                        self.client.get(url).timeout(Duration::from_secs(8)),
                        12 * 1024 * 1024,
                    )
                    .await?;
                openrouter_capabilities(&value, model)
            }
            ProviderKind::OpenAI => openai_capabilities(),
        };
        *cache = Some((model.into(), Instant::now(), capabilities.clone()));
        Ok(capabilities)
    }

    async fn reply(
        &self,
        model: &str,
        messages: &[Value],
        tools: Toolset,
        remaining: usize,
        reasoning: Option<&ReasoningValue>,
    ) -> Result<Reply> {
        let mut payload = json!({
            "model": model,
            "messages": messages,
            "stream": false,
        });
        match self.kind {
            ProviderKind::Ollama => payload["options"] = json!({"num_predict": 2048}),
            ProviderKind::OpenRouter | ProviderKind::OpenAI => {
                payload["max_completion_tokens"] = json!(2048);
            }
        }
        match (self.kind, reasoning) {
            (ProviderKind::Ollama, Some(value)) => payload["think"] = json!(value),
            (
                ProviderKind::OpenRouter | ProviderKind::OpenAI,
                Some(ReasoningValue::Level(effort)),
            ) => {
                payload["reasoning_effort"] = json!(effort);
                if effort != "none" {
                    payload["max_completion_tokens"] = json!(8192);
                }
            }
            _ => {}
        }
        if tools.workspace || tools.codex || tools.web_search {
            let mut declarations = Vec::new();
            if tools.workspace {
                declarations.push(tool_definition(
                    "workspace_command",
                    "Run a command in the shared Debian workspace.",
                    "command",
                ));
            }
            if tools.codex {
                declarations.push(tool_definition(
                    codex::TOOL,
                    "Delegate a coding task to Codex in the shared workspace and get its results.",
                    "prompt",
                ));
            }
            if tools.web_search && self.kind == ProviderKind::OpenRouter && remaining > 0 {
                declarations.push(json!({"type":"openrouter:web_search"}));
            }
            if !declarations.is_empty() {
                payload["tools"] = json!(declarations);
                if self.kind == ProviderKind::OpenRouter {
                    payload["provider"] = json!({"require_parameters": true});
                }
                if matches!(self.kind, ProviderKind::OpenRouter | ProviderKind::OpenAI)
                    && remaining == 0
                {
                    payload["tool_choice"] = json!("none");
                }
            }
        }
        let request = self.client.post(self.endpoint.clone()).json(&payload);
        self.decode(
            self.request_json(request, MAX_REPLY_BYTES).await?,
            tools,
            remaining,
        )
    }

    async fn request_json(
        &self,
        mut request: reqwest::RequestBuilder,
        limit: usize,
    ) -> Result<Value> {
        let label = self.kind.label();
        if let Some(authorization) = &self.authorization {
            request = request.header(AUTHORIZATION, authorization.clone());
        }
        let mut response = request
            .send()
            .await
            .with_context(|| format!("Could not reach {label}"))?;
        ensure!(
            response.status().is_success(),
            "{label} returned HTTP {}",
            response.status(),
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .with_context(|| format!("Could not read {label} response"))?
        {
            ensure!(
                bytes.len() + chunk.len() <= limit,
                "{label} response exceeds the size limit"
            );
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes)
            .with_context(|| format!("{label} returned an invalid response"))
    }

    fn decode(&self, reply: Value, tools: Toolset, remaining: usize) -> Result<Reply> {
        let label = self.kind.label();
        let message = match self.kind {
            ProviderKind::Ollama => &reply["message"],
            ProviderKind::OpenRouter | ProviderKind::OpenAI => &reply["choices"][0]["message"],
        };
        ensure!(
            message.is_object(),
            "{label} did not return an assistant message"
        );
        let content = extract_message_content(&message["content"]);
        let calls: Option<Vec<WireCall>> = serde_json::from_value(message["tool_calls"].clone())
            .with_context(|| format!("{label} returned invalid tool calls"))?;
        let calls = calls.unwrap_or_default();
        ensure!(
            calls.len() <= remaining,
            "Agent reached its tool call limit"
        );
        let mut ids = HashSet::new();
        let mut verified = Vec::with_capacity(calls.len());
        for call in calls {
            let args = match self.kind {
                ProviderKind::OpenRouter | ProviderKind::OpenAI => {
                    let id = call
                        .id
                        .as_deref()
                        .filter(|id| !id.trim().is_empty())
                        .with_context(|| format!("{label} tool call has no ID"))?;
                    ensure!(
                        call.kind.as_deref() == Some("function") && ids.insert(id.to_owned()),
                        "{label} returned an unexpected or duplicate tool call"
                    );
                    let encoded = call
                        .function
                        .arguments
                        .as_str()
                        .with_context(|| format!("{label} tool arguments must be a JSON string"))?;
                    serde_json::from_str(encoded)
                        .with_context(|| format!("Invalid {label} tool arguments"))?
                }
                ProviderKind::Ollama => call.function.arguments,
            };
            let action = match call.function.name.as_str() {
                "workspace_command" if tools.workspace => {
                    let args: WorkspaceCommand =
                        serde_json::from_value(args).context("Invalid workspace command")?;
                    crate::text(&args.command)?;
                    ToolAction::Command(args.command)
                }
                codex::TOOL if tools.codex => {
                    let args: CodexPrompt =
                        serde_json::from_value(args).context("Invalid Codex prompt")?;
                    ToolAction::Codex(crate::text(&args.prompt)?)
                }
                _ => anyhow::bail!("{label} selected a tool that is unavailable to this Agent"),
            };
            verified.push(ToolCall {
                id: call.id,
                action,
            });
        }
        let mut assistant = json!({"role": "assistant", "content": content});
        if !verified.is_empty() {
            assistant["tool_calls"] = message["tool_calls"].clone();
            if self.kind == ProviderKind::OpenRouter
                && let Some(reasoning_details) = message.get("reasoning_details")
            {
                assistant["reasoning_details"] = reasoning_details.clone();
            }
        }
        Ok(Reply {
            content: content.map(|content| with_citations(content, &message["annotations"])),
            assistant,
            calls: verified,
        })
    }

    fn tool_result(&self, call: &ToolCall, content: String) -> Value {
        match self.kind {
            ProviderKind::Ollama => json!({
                "role": "tool", "tool_name": call.action.name(), "content": content,
            }),
            ProviderKind::OpenRouter | ProviderKind::OpenAI => json!({
                "role": "tool", "tool_call_id": call.id, "content": content,
            }),
        }
    }
}

fn extract_message_content(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    let parts = value.as_array()?;
    let joined: String = parts
        .iter()
        .filter_map(|part| {
            if part["type"] == "text" {
                part["text"].as_str()
            } else {
                None
            }
        })
        .collect();
    (!joined.is_empty()).then_some(joined)
}

fn openai_capabilities() -> ModelCapabilities {
    ModelCapabilities {
        reasoning_values: ["none", "minimal", "low", "medium", "high", "xhigh"]
            .into_iter()
            .map(|level| ReasoningValue::Level(level.into()))
            .collect(),
        reasoning_default: None,
        web_search: false,
        tools: Some(true),
    }
}

fn tool_definition(name: &str, description: &str, input: &str) -> Value {
    json!({"type":"function", "function":{"name":name, "description":description,
        "parameters":{"type":"object", "properties":{(input):{"type":"string"}},
            "required":[input], "additionalProperties":false}}})
}

fn reasoning_value(value: &Value) -> Option<ReasoningValue> {
    match value {
        Value::Bool(enabled) => Some(ReasoningValue::Toggle(*enabled)),
        Value::String(level)
            if !level.is_empty()
                && level.len() <= 32
                && level
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) =>
        {
            Some(ReasoningValue::Level(level.clone()))
        }
        _ => None,
    }
}

fn ollama_capabilities(model: &Value) -> ModelCapabilities {
    let mut values: Vec<_> = model["thinking"]["values"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(reasoning_value)
        .collect();
    if values == [ReasoningValue::Toggle(false)] {
        values.clear();
    }
    ModelCapabilities {
        reasoning_values: values,
        reasoning_default: reasoning_value(&model["thinking"]["default"]),
        tools: model["capabilities"]
            .as_array()
            .map(|items| items.iter().any(|value| value == "tools")),
        web_search: false,
    }
}

fn openrouter_capabilities(catalogue: &Value, id: &str) -> ModelCapabilities {
    let Some(model) = catalogue["data"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|model| model["id"] == id)
    else {
        return ModelCapabilities::default();
    };
    let reasoning = &model["reasoning"];
    let mut values = match reasoning.get("supported_efforts") {
        Some(Value::Array(efforts)) => efforts
            .iter()
            .filter(|effort| effort.is_string())
            .filter_map(reasoning_value)
            .collect(),
        Some(Value::Null) => ["max", "xhigh", "high", "medium", "low", "minimal", "none"]
            .into_iter()
            .map(|level| ReasoningValue::Level(level.into()))
            .collect(),
        _ => Vec::new(),
    };
    if reasoning["mandatory"] == true {
        values.retain(|value| !matches!(value, ReasoningValue::Level(level) if level == "none"));
    }
    let tools = model["supported_parameters"]
        .as_array()
        .map(|items| items.iter().any(|value| value == "tools"));
    ModelCapabilities {
        reasoning_values: values,
        reasoning_default: reasoning_value(&reasoning["default_effort"]),
        web_search: tools == Some(true),
        tools,
    }
}

fn with_citations(mut content: String, annotations: &Value) -> String {
    let mut seen = HashSet::new();
    for annotation in annotations.as_array().into_iter().flatten() {
        if annotation["type"] != "url_citation" {
            continue;
        }
        let citation = annotation.get("url_citation").unwrap_or(annotation);
        let Some(url) = citation["url"]
            .as_str()
            .filter(|url| url.len() <= 2048)
            .and_then(|url| Url::parse(url).ok())
        else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || !seen.insert(url.clone())
        {
            continue;
        }
        if seen.len() == 1 {
            content.push_str("\n\nSources:\n");
        }
        let title = citation["title"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        content.push_str(&format!(
            "- {} {}\n",
            title.chars().take(120).collect::<String>(),
            url
        ));
        if seen.len() == 8 {
            break;
        }
    }
    content
}

pub async fn execute(
    job: &Job,
    providers: &Providers,
    sandbox: &Sandbox,
    store: &Store,
    codex: Option<&Codex>,
) -> Result<String> {
    if job.action == Action::Command {
        ensure!(
            job.workspace_commands,
            "Workspace commands are disabled for this Agent"
        );
        let message = job.history.last().context("Command input is unavailable")?;
        return sandbox.run(&message.text).await;
    }

    let label = job.provider.label();
    let provider = providers
        .backend(job.provider)
        .with_context(|| format!("Configure {label} on the Linux host to use this Agent"))?;
    ensure!(
        !job.model.is_empty(),
        "Choose a {label} model for this Agent"
    );

    let mut messages = vec![json!({
        "role": "system",
        "content": format!(
            "You are Octopus. Work within the current project. Ask the user for missing requirements.\n{}",
            job.instructions,
        ),
    })];
    messages.extend(job.history.iter().filter_map(|message| {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool | Role::Error => return None,
        };
        Some(json!({"role": role, "content": message.text}))
    }));

    let main = job.task.agent_id == "octopus";
    let mut options = if main {
        store.main_options(job.provider, &job.model)?
    } else {
        MainOptions::default()
    };
    if (options.reasoning.is_some() || options.web_search)
        && let Ok(capabilities) = provider.capabilities(&job.model, false).await
    {
        options.reasoning = options
            .reasoning
            .filter(|value| capabilities.reasoning_values.contains(value));
        options.web_search &= capabilities.web_search;
    }
    let codex = codex.filter(|_| main);
    let tools = Toolset {
        workspace: job.workspace_commands,
        codex: codex.is_some(),
        web_search: job.provider == ProviderKind::OpenRouter && options.web_search,
    };
    let mut remaining = MAX_TOOL_CALLS;
    loop {
        let reply = provider
            .reply(
                &job.model,
                &messages,
                tools,
                remaining,
                options.reasoning.as_ref(),
            )
            .await?;
        if reply.calls.is_empty() {
            let content = reply
                .content
                .filter(|text| !text.trim().is_empty())
                .with_context(|| format!("{label} returned an empty reply"))?;
            return Ok(content
                .chars()
                .take(octopus_protocol::MESSAGE_BYTES)
                .collect());
        }
        remaining -= reply.calls.len();
        messages.push(reply.assistant);
        for call in reply.calls {
            let (label, result) = match &call.action {
                ToolAction::Command(shell) => (format!("$ {shell}"), sandbox.run(shell).await),
                ToolAction::Codex(prompt) => (
                    "Codex".into(),
                    codex
                        .context("Codex connector is unavailable")?
                        .ask(sandbox, job, prompt)
                        .await,
                ),
            };
            let output = match result {
                Ok(output) => output,
                Err(error) => error.to_string(),
            };
            store.add_tool_output(&job.task.id, &format!("{label}\n{output}"))?;
            messages.push(provider.tool_result(&call, output));
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::{
        Json, Router,
        http::HeaderMap,
        routing::{get, post},
    };

    use super::*;

    #[tokio::test]
    async fn openrouter_catalogue_controls_effort_and_native_search() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Url::parse(&format!(
            "http://{}/api/v1/chat/completions",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let router = Router::new()
            .route("/api/v1/models", get(|| async {
                Json(json!({"data":[{"id":"fixture/search","supported_parameters":["tools","reasoning"],
                    "reasoning":{"supported_efforts":["high","medium","none"],"default_effort":"medium","mandatory":true}}]}))
            }))
            .route("/api/v1/chat/completions", post(|Json(payload): Json<Value>| async move {
                assert_eq!(payload["reasoning_effort"], "high");
                assert!(payload.get("reasoning").is_none());
                assert_eq!(payload["tools"][0]["type"], "openrouter:web_search");
                assert_eq!(payload["provider"]["require_parameters"], true);
                Json(json!({"choices":[{"message":{"role":"assistant","content":"Found the update.",
                    "annotations":[{"type":"url_citation","url_citation":{"url":"https://example.com/update","title":"Update"}},
                      {"type":"url_citation","url_citation":{"url":"file:///tmp/private","title":"Ignore"}}]}}]}))
            }));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider =
            Backend::new_direct(ProviderKind::OpenRouter, endpoint, Some("fixture-key")).unwrap();
        let capabilities = provider
            .capabilities("fixture/search", false)
            .await
            .unwrap();
        assert!(capabilities.web_search);
        assert_eq!(
            capabilities.reasoning_values,
            [
                ReasoningValue::Level("high".into()),
                ReasoningValue::Level("medium".into())
            ]
        );
        let reply = provider
            .reply(
                "fixture/search",
                &[json!({"role":"user","content":"search"})],
                Toolset {
                    web_search: true,
                    ..Toolset::default()
                },
                1,
                capabilities.reasoning_values.first(),
            )
            .await
            .unwrap();
        let content = reply.content.unwrap();
        assert!(content.contains("https://example.com/update"));
        assert!(!content.contains("file:///"));
        assert!(reply.calls.is_empty());
        server.abort();
    }

    #[test]
    fn ollama_preserves_boolean_and_named_thinking_controls() {
        let toggles = ollama_capabilities(
            &json!({"capabilities":["tools"],"thinking":{"values":[false,true],"default":false}}),
        );
        assert_eq!(
            toggles.reasoning_values,
            [ReasoningValue::Toggle(false), ReasoningValue::Toggle(true)]
        );
        assert_eq!(
            toggles.reasoning_default,
            Some(ReasoningValue::Toggle(false))
        );
        assert!(
            ollama_capabilities(&json!({"thinking":{"values":[false]}}))
                .reasoning_values
                .is_empty()
        );
        let levels = ollama_capabilities(
            &json!({"thinking":{"values":["regular","deep"],"default":"regular"}}),
        );
        assert_eq!(
            levels.reasoning_values[1],
            ReasoningValue::Level("deep".into())
        );
    }

    #[tokio::test]
    async fn openrouter_chat_and_tool_round_trip() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Url::parse(&format!(
            "http://{}/api/v1/chat/completions",
            listener.local_addr().unwrap(),
        ))
        .unwrap();
        let router = Router::new().route(
            "/api/v1/chat/completions",
            post(|headers: HeaderMap, Json(payload): Json<Value>| async move {
                assert_eq!(headers[AUTHORIZATION], "Bearer fixture-key");
                assert_eq!(payload["model"], "fixture/model");
                assert_eq!(payload["max_completion_tokens"], 2048);
                assert_eq!(payload["stream"], false);
                assert!(payload.get("reasoning_effort").is_none());
                let messages = payload["messages"].as_array().unwrap();
                let last = messages.last().unwrap();
                let response = if last["content"] == "hello" {
                    assert!(payload.get("tools").is_none());
                    json!({"role": "assistant", "content": "hello from the fixture"})
                } else if last["role"] == "tool" {
                    assert_eq!(last["tool_call_id"], "call_1");
                    assert_eq!(last["content"], "sandbox result");
                    assert!(last.get("tool_name").is_none());
                    let assistant = &messages[messages.len() - 2];
                    assert!(assistant["content"].is_null());
                    assert_eq!(assistant["tool_calls"][0]["function"]["arguments"], r#"{"command":"pwd"}"#);
                    assert_eq!(assistant["reasoning_details"][0]["data"], "preserve-exactly");
                    assert_eq!(payload["tool_choice"], "none");
                    json!({"role": "assistant", "content": "tool result received", "tool_calls": null})
                } else {
                    assert_eq!(payload["tools"][0]["function"]["name"], "workspace_command");
                    assert_eq!(payload["provider"]["require_parameters"], true);
                    json!({
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [{
                            "id": "call_1",
                            "type": "function",
                            "function": {"name": "workspace_command", "arguments": r#"{"command":"pwd"}"#}
                        }],
                        "reasoning_details": [{"type": "reasoning.encrypted", "data": "preserve-exactly"}]
                    })
                };
                Json(json!({"choices": [{"message": response}]}))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider =
            Backend::new_direct(ProviderKind::OpenRouter, endpoint, Some("fixture-key")).unwrap();
        let reply = provider
            .reply(
                "fixture/model",
                &[json!({"role": "user", "content": "hello"})],
                Toolset::default(),
                0,
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply.content.as_deref(), Some("hello from the fixture"));
        assert!(reply.calls.is_empty());

        let mut messages = vec![json!({"role": "user", "content": "workspace"})];
        let reply = provider
            .reply(
                "fixture/model",
                &messages,
                Toolset {
                    workspace: true,
                    ..Toolset::default()
                },
                1,
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply.calls.len(), 1);
        assert!(matches!(&reply.calls[0].action, ToolAction::Command(command) if command == "pwd"));
        messages.push(reply.assistant);
        messages.push(provider.tool_result(&reply.calls[0], "sandbox result".into()));
        let reply = provider
            .reply(
                "fixture/model",
                &messages,
                Toolset {
                    workspace: true,
                    ..Toolset::default()
                },
                0,
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply.content.as_deref(), Some("tool result received"));
        server.abort();
    }

    #[test]
    fn openai_endpoint_normalizes_paths_and_rejects_invalid_urls() {
        assert_eq!(
            openai_endpoint("https://api.openai.com/v1").unwrap().as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            openai_endpoint("https://gateway.example/openai/v1/")
                .unwrap()
                .as_str(),
            "https://gateway.example/openai/v1/chat/completions"
        );
        assert_eq!(
            openai_endpoint("http://127.0.0.1:8000").unwrap().as_str(),
            "http://127.0.0.1:8000/v1/chat/completions"
        );
        assert_eq!(
            openai_endpoint("https://api.openai.com/v1/chat/completions")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert!(openai_endpoint("ftp://api.openai.com/v1").is_err());
        assert!(openai_endpoint("https://user:pass@api.openai.com/v1").is_err());
        assert!(openai_endpoint("https://api.openai.com/v1?foo=bar").is_err());
    }

    #[tokio::test]
    async fn openai_chat_reasoning_and_tool_round_trip() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Url::parse(&format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap(),
        ))
        .unwrap();
        let router = Router::new().route(
            "/v1/chat/completions",
            post(|headers: HeaderMap, Json(payload): Json<Value>| async move {
                assert_eq!(headers[AUTHORIZATION], "Bearer sk-fixture");
                assert_eq!(payload["model"], "gpt-6-luna");
                assert_eq!(payload["stream"], false);
                assert!(payload.get("provider").is_none());
                let messages = payload["messages"].as_array().unwrap();
                let last = messages.last().unwrap();
                let response = if last["content"] == "hello" {
                    assert_eq!(payload["reasoning_effort"], "medium");
                    assert_eq!(payload["max_completion_tokens"], 8192);
                    json!({"role": "assistant", "content": [{"type": "text", "text": "hello from openai"}]})
                } else if last["role"] == "tool" {
                    assert_eq!(last["tool_call_id"], "call_openai_1");
                    assert_eq!(last["content"], "ok");
                    assert_eq!(payload["tool_choice"], "none");
                    json!({"role": "assistant", "content": "done"})
                } else {
                    assert_eq!(payload["tools"][0]["function"]["name"], "workspace_command");
                    json!({
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [{
                            "id": "call_openai_1",
                            "type": "function",
                            "function": {"name": "workspace_command", "arguments": r#"{"command":"ls"}"#}
                        }]
                    })
                };
                Json(json!({"choices": [{"message": response}]}))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider =
            Backend::new_direct(ProviderKind::OpenAI, endpoint, Some("sk-fixture")).unwrap();
        let caps = provider.capabilities("gpt-6-luna", false).await.unwrap();
        assert_eq!(caps.tools, Some(true));
        assert!(!caps.web_search);
        assert!(caps.reasoning_values.contains(&ReasoningValue::Level("medium".into())));

        let reply = provider
            .reply(
                "gpt-6-luna",
                &[json!({"role": "user", "content": "hello"})],
                Toolset::default(),
                0,
                Some(&ReasoningValue::Level("medium".into())),
            )
            .await
            .unwrap();
        assert_eq!(reply.content.as_deref(), Some("hello from openai"));

        let mut messages = vec![json!({"role": "user", "content": "list files"})];
        let reply = provider
            .reply(
                "gpt-6-luna",
                &messages,
                Toolset {
                    workspace: true,
                    ..Toolset::default()
                },
                1,
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply.calls.len(), 1);
        messages.push(reply.assistant);
        messages.push(provider.tool_result(&reply.calls[0], "ok".into()));
        let reply = provider
            .reply(
                "gpt-6-luna",
                &messages,
                Toolset {
                    workspace: true,
                    ..Toolset::default()
                },
                0,
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply.content.as_deref(), Some("done"));
        server.abort();
    }
}
