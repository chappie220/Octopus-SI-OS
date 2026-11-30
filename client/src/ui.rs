use std::collections::BTreeMap;

use octopus_protocol::{CodexPluginState, MainSettings, Overview, ReasoningValue, Role};
use serde::Serialize;

use crate::{App, Language};

pub type Fields = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Screen {
    #[default]
    Connect,
    Menu,
    Home,
    Projects,
    Agents,
    Tasks(Option<String>),
    Task(String),
    Applications,
    Settings,
    Plugins,
    Drivers,
    NewProject,
    NewAgent,
    EditAgent(String),
    Memory(String),
    NewTask(Option<String>),
}

impl Screen {
    pub fn task_id(&self) -> Option<&str> {
        match self {
            Self::Home => Some("home"),
            Self::Task(id) => Some(id),
            _ => None,
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Self::Connect | Self::Menu => "Octopus",
            Self::Home => "Home",
            Self::Projects => "Projects",
            Self::Agents => "Agents",
            Self::Tasks(_) | Self::Task(_) => "Tasks",
            Self::Applications => "Applications",
            Self::Settings => "Settings",
            Self::Plugins => "Plugins",
            Self::Drivers => "Drivers",
            Self::NewProject => "New Project",
            Self::NewAgent => "New Agent",
            Self::Memory(_) => "Long-term memory",
            Self::EditAgent(_) => "Edit Agent",
            Self::NewTask(_) => "New Task",
        }
    }
}

#[derive(Serialize)]
pub struct Frame {
    pub heading: String,
    pub view: &'static str,
    pub route: Option<String>,
    pub navigation: bool,
    pub destination: &'static str,
    pub welcome_mark: bool,
    pub home_environment: Option<String>,
    pub home_message_id: Option<i64>,
    pub compact_reply: bool,
    pub task_canvas: bool,
    pub task_sidebar: Option<Vec<Control>>,
    pub action: Option<Control>,
    pub body: Vec<Control>,
    pub composer: Option<Vec<Control>>,
    pub error: String,
    pub tail: bool,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Control {
    Group {
        label: String,
        items: Vec<Control>,
    },
    Section {
        label: String,
        add_label: String,
        action: Box<Control>,
    },
    Note {
        text: String,
        quiet: bool,
    },
    Button {
        label: String,
        event: String,
        enabled: bool,
    },
    Input {
        id: String,
        hint: String,
        text: String,
        mode: String,
    },
    Choice {
        id: String,
        caption: String,
        value: String,
        choices: Vec<Choice>,
    },
    Check {
        id: String,
        label: String,
        checked: bool,
    },
    Message {
        speaker: String,
        text: String,
        style: String,
        html: Option<String>,
    },
    BrowserLink {
        label: String,
        url: String,
    },
    Copy {
        label: String,
        value: String,
    },
}

#[derive(Serialize)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

pub(super) fn frame(app: &App) -> Frame {
    let language = app.language;
    let current = &app.screen;
    let workspace = app.workspace.as_ref();
    let conversation = app.conversation.as_ref();
    let settings = app.settings.as_ref();
    let plugin = app.plugin.as_ref();
    let fields = &app.fields;
    let busy = app.busy && !app.refreshing;
    let error = &app.error;
    let mut frame = Frame {
        heading: language.text(current.title()).into(),
        view: current.title(),
        route: match current {
            Screen::Connect | Screen::Menu => None,
            Screen::Task(id) => Some(format!("task:{id}")),
            Screen::Tasks(Some(id)) => Some(format!("project:{id}")),
            Screen::NewTask(Some(id)) => Some(format!("task_project:{id}")),
            Screen::NewTask(None) => Some("task_canvas".into()),
            Screen::NewProject => Some("new_project".into()),
            Screen::NewAgent => Some("new_agent".into()),
            Screen::Memory(id) => Some(format!("memory:{id}")),
            Screen::EditAgent(id) => Some(format!("edit_agent:{id}")),
            other => Some(format!("open:{}", other.title())),
        },
        navigation: *current != Screen::Connect,
        destination: match current {
            Screen::Home => "Home",
            Screen::Applications => "Applications",
            Screen::Settings => "Settings",
            Screen::Plugins => "Plugins",
            Screen::Drivers => "Drivers",
            Screen::Connect | Screen::Menu => "",
            _ => "Tasks",
        },
        welcome_mark: false,
        home_message_id: None,
        compact_reply: false,
        home_environment: app
            .session
            .as_ref()
            .filter(|_| *current == Screen::Home)
            .and_then(|session| session.host())
            .map(str::to_owned),
        task_canvas: matches!(current, Screen::NewTask(_)),
        task_sidebar: None,
        action: None,
        body: Vec::new(),
        composer: None,
        error: language.text(error).into(),
        tail: false,
    };
    if frame.destination == "Tasks" {
        let project = match current {
            Screen::Tasks(project) | Screen::NewTask(project) => project.as_deref(),
            _ => None,
        };
        frame.task_sidebar =
            workspace.map(|workspace| tasks_panel(language, workspace, project, busy));
    }
    match current {
        Screen::Connect => {
            frame.welcome_mark = true;
            frame
                .body
                .push(note(language.text("Connect to Octopus"), false));
            frame.body.push(input(
                fields,
                "origin",
                language.text("Server address"),
                "url",
            ));
            frame.body.push(input(
                fields,
                "token",
                language.text("Connection token"),
                "password",
            ));
            frame.body.push(button(
                language.text(if busy { "Connecting…" } else { "Connect" }),
                "connect",
                !busy,
            ));
        }
        Screen::Menu => {
            for title in [
                "Home",
                "Projects",
                "Agents",
                "Tasks",
                "Applications",
                "Settings",
                "Plugins",
                "Drivers",
            ] {
                frame.body.push(button(
                    language.text(title),
                    &format!("open:{title}"),
                    !busy,
                ));
            }
            frame
                .body
                .push(button(language.text("Disconnect"), "disconnect", !busy));
        }
        Screen::Home | Screen::Task(_) => {
            let home = *current == Screen::Home;
            frame.tail = !home;
            if home
                && let Some(agent) =
                    workspace.and_then(|w| w.agents.iter().find(|a| a.id == "octopus"))
                && agent.name != "Octopus"
            {
                frame.heading = agent.name.clone();
            }
            if let Some(value) = conversation {
                if matches!(current, Screen::Task(id) if id == "home") {
                    frame.heading = language.text("History").into();
                } else if value.task.id != "home" {
                    frame.heading = value.task.title.clone();
                }
                if value.messages.is_empty() {
                    frame.welcome_mark = true;
                    frame
                        .body
                        .push(note(language.text("How can I help?"), false));
                }
                let mut messages = value.messages.as_slice();
                if home && !messages.is_empty() {
                    frame.action = Some(button(language.text("History"), "task:home", !busy));
                    // Home presents the current turn. The history view retains the full transcript.
                    let start = messages
                        .iter()
                        .rposition(|message| message.role == Role::User)
                        .unwrap_or(0);
                    messages = &messages[start..];
                    if let Some(reply) = messages
                        .iter()
                        .rposition(|message| matches!(message.role, Role::Assistant | Role::Error))
                    {
                        messages = &messages[reply..];
                        let latest = &messages[0];
                        frame.home_message_id = Some(latest.seq);
                        frame.compact_reply = messages.len() == 1
                            && latest.role == Role::Assistant
                            && latest.text.chars().count() <= 440
                            && latest.text.lines().count() <= 5
                            && !latest.text.lines().any(|line| {
                                line.trim_start()
                                    .starts_with(['|', '#', '-', '>', '`', '~'])
                            });
                    }
                }
                for message in messages {
                    let (speaker, style) = match message.role {
                        Role::User => ("You", "user"),
                        Role::Assistant => ("Octopus", "assistant"),
                        Role::Tool => ("Workspace", "tool"),
                        Role::Error => ("Turn failed", "error"),
                    };
                    frame.body.push(Control::Message {
                        speaker: language.text(speaker).into(),
                        text: if message.role == Role::Error {
                            language.text(&message.text).into()
                        } else {
                            message.text.clone()
                        },
                        style: style.into(),
                        html: (message.role == Role::Assistant).then(|| {
                            crate::markdown::render(&crate::markdown::with_web_links(&message.text))
                        }),
                    });
                }
                let running = value.task.status.is_busy();
                if running {
                    frame
                        .body
                        .push(note(language.text(value.task.status.label()), true));
                }
                frame.composer = Some(vec![
                    input(
                        fields,
                        "message",
                        language.text(if home {
                            "Message Home"
                        } else {
                            "Message Octopus"
                        }),
                        "multiline",
                    ),
                    button(
                        if busy || running { "…" } else { "↑" },
                        "send",
                        !busy && !running,
                    ),
                ]);
            }
        }
        Screen::Projects => {
            frame.action = Some(button("+", "new_project", !busy));
            if let Some(workspace) = workspace {
                for project in &workspace.projects {
                    frame.body.push(button(
                        &project.name,
                        &format!("project:{}", project.id),
                        !busy,
                    ));
                }
                if workspace.projects.is_empty() {
                    frame
                        .body
                        .push(note(language.text("No Projects yet"), true));
                }
            }
        }
        Screen::Agents => {
            frame.action = Some(button("+", "new_agent", !busy));
            if let Some(workspace) = workspace {
                for agent in &workspace.agents {
                    frame.body.push(note(&agent.name, false));
                    let model = if agent.model.is_empty() {
                        language.text("Model unconfigured")
                    } else {
                        &agent.model
                    };
                    let provider = agent.provider.label();
                    let detail = if agent.workspace_commands {
                        format!(
                            "{provider} · {model} · {}",
                            language.text("Workspace commands")
                        )
                    } else {
                        format!("{provider} · {model}")
                    };
                    frame.body.push(note(&detail, true));
                    frame.body.push(button(
                        language.text("Edit Agent"),
                        &format!("edit_agent:{}", agent.id),
                        !busy,
                    ));
                    frame.body.push(button(
                        language.text("Long-term memory"),
                        &format!("memory:{}", agent.id),
                        !busy,
                    ));
                }
            }
        }
        Screen::Tasks(project) => {
            if let Some(workspace) = workspace {
                if let Some(project) = project
                    && let Some(found) = workspace
                        .projects
                        .iter()
                        .find(|candidate| candidate.id == *project)
                {
                    frame.heading = found.name.clone();
                }
                frame.body = tasks_panel(language, workspace, project.as_deref(), busy);
            }
        }
        Screen::Applications => {
            if let Some(workspace) = workspace {
                let mut providers = Vec::new();
                if workspace.providers.is_empty() {
                    providers.push(note(
                        workspace
                            .provider
                            .as_deref()
                            .unwrap_or(language.text("No model provider connected")),
                        false,
                    ));
                }
                for provider in &workspace.providers {
                    providers.push(note(provider.label(), false));
                    if workspace.provider.as_deref() == Some(provider.label()) {
                        providers.push(note(language.text("Home provider"), true));
                    }
                }
                frame.body.push(Control::Group {
                    label: language.text("API Providers").into(),
                    items: providers,
                });
                if !workspace.applications.is_empty() {
                    let mut apps = Vec::new();
                    for app in &workspace.applications {
                        apps.push(note(&app.name, false));
                        apps.push(note(language.text(&app.detail), true));
                    }
                    frame.body.push(Control::Group {
                        label: language.text("Installed").into(),
                        items: apps,
                    });
                }
            }
        }
        Screen::Settings => frame.body = settings_panel(language, settings, fields, busy),
        Screen::Plugins => frame.body = plugin_panel(language, plugin, busy),
        Screen::Drivers => {
            frame.body.push(note(language.text("Container"), false));
            frame.body.push(note("Rootless Podman · crun", true));
            if let Some(workspace) = workspace {
                frame.body.push(note(&workspace.image, true));
            }
        }
        Screen::NewProject => {
            frame
                .body
                .push(input(fields, "name", language.text("Project name"), "text"));
            frame.body.push(button(
                language.text("Create Project"),
                "save_project",
                !busy,
            ));
        }
        Screen::Memory(id) => {
            if let Some(agent) =
                workspace.and_then(|w| w.agents.iter().find(|agent| &agent.id == id))
            {
                frame.body.push(note(&agent.name, false));
            }
            frame.body.push(note(language.text("Shared across this agent’s chats. Send /remember followed by a note to append it."), true));
            frame
                .body
                .push(input(fields, "memory", "MEMORY.md", "multiline"));
            frame
                .body
                .push(button(language.text("Save changes"), "save_memory", !busy));
        }
        Screen::NewAgent | Screen::EditAgent(_) => {
            frame
                .body
                .push(input(fields, "name", language.text("Agent name"), "text"));
            if let Some(workspace) = workspace {
                let mut providers = workspace.providers.clone();
                if let Screen::EditAgent(id) = current
                    && let Some(agent) = workspace.agents.iter().find(|a| &a.id == id)
                    && !providers.contains(&agent.provider)
                {
                    providers.push(agent.provider);
                }
                if let Some(default) = providers
                    .iter()
                    .find(|p| workspace.provider.as_deref() == Some(p.label()))
                    .or(providers.first())
                {
                    frame.body.push(choice(
                        fields,
                        "provider",
                        language.text("Provider"),
                        default.as_str(),
                        providers.iter().map(|p| (p.as_str(), p.label())),
                    ));
                }
            }
            frame
                .body
                .push(input(fields, "model", language.text("Model ID"), "text"));
            frame.body.push(input(
                fields,
                "instructions",
                language.text("Instructions"),
                "multiline",
            ));
            frame.body.push(check(
                fields,
                "commands",
                language.text("Allow workspace commands"),
            ));
            frame.body.push(button(
                language.text(if matches!(current, Screen::EditAgent(_)) {
                    "Save changes"
                } else {
                    "Create Agent"
                }),
                "save_agent",
                !busy,
            ));
        }
        Screen::NewTask(project) => {
            if let Some(workspace) = workspace {
                frame.welcome_mark = true;
                frame
                    .body
                    .push(note(language.text("What should Octopus work on?"), false));
                frame
                    .body
                    .push(input(fields, "title", language.text("Task name"), "text"));
                frame.body.push(choice(
                    fields,
                    "project",
                    language.text("Project"),
                    project.as_deref().unwrap_or("home"),
                    [("home", language.text("Home"))].into_iter().chain(
                        workspace
                            .projects
                            .iter()
                            .map(|project| (project.id.as_str(), project.name.as_str())),
                    ),
                ));
                frame.body.push(choice(
                    fields,
                    "agent",
                    language.text("Agent"),
                    "octopus",
                    workspace
                        .agents
                        .iter()
                        .map(|agent| (agent.id.as_str(), agent.name.as_str())),
                ));
                frame.body.push(check(
                    fields,
                    "shell",
                    language.text("Run as a shell command"),
                ));
                frame.body.push(input(
                    fields,
                    "text",
                    language.text("Describe the task"),
                    "multiline",
                ));
                frame
                    .body
                    .push(button(language.text("Start Task"), "save_task", !busy));
            }
        }
    }
    frame
}

fn reasoning_label(language: Language, value: &ReasoningValue) -> &str {
    language.text(match value {
        ReasoningValue::Toggle(true) => "On",
        ReasoningValue::Toggle(false) => "Off",
        ReasoningValue::Level(level) => match level.as_str() {
            "none" => "Off",
            "minimal" => "Minimal",
            "low" => "Low",
            "medium" => "Medium",
            "high" => "High",
            "xhigh" => "Extra high",
            "max" => "Maximum",
            _ => level,
        },
    })
}

fn settings_panel(
    language: Language,
    settings: Option<&MainSettings>,
    fields: &Fields,
    busy: bool,
) -> Vec<Control> {
    let t = |text: &'static str| language.text(text);
    let mut rows = vec![note(t("Main model"), false)];
    if let Some(settings) = settings {
        rows.push(note(
            &format!(
                "{} · {}",
                settings.provider.label(),
                if settings.model.is_empty() {
                    t("Model unconfigured")
                } else {
                    &settings.model
                }
            ),
            true,
        ));
        if let Some(capabilities) = &settings.capabilities {
            if capabilities.reasoning_values.is_empty() {
                rows.push(note(
                    t("This model does not advertise thinking levels"),
                    true,
                ));
            } else {
                let default = capabilities
                    .reasoning_default
                    .as_ref()
                    .map(|value| {
                        format!(
                            "{} · {}",
                            t("Provider default"),
                            reasoning_label(language, value)
                        )
                    })
                    .unwrap_or_else(|| t("Provider default").into());
                let options: Vec<_> = capabilities
                    .reasoning_values
                    .iter()
                    .map(|value| {
                        (
                            serde_json::to_string(value).expect("reasoning value encodes"),
                            reasoning_label(language, value),
                        )
                    })
                    .collect();
                let selected = settings
                    .options
                    .reasoning
                    .as_ref()
                    .filter(|value| capabilities.reasoning_values.contains(value))
                    .map(|value| {
                        serde_json::to_string(value).expect("chosen reasoning value encodes")
                    });
                rows.push(choice(
                    fields,
                    "reasoning",
                    t("Thinking level"),
                    selected.as_deref().unwrap_or("auto"),
                    [("auto", default.as_str())]
                        .into_iter()
                        .chain(options.iter().map(|(key, label)| (key.as_str(), *label))),
                ));
            }
            if capabilities.web_search {
                rows.push(Control::Check {
                    id: "web_search".into(),
                    label: t("OpenRouter web search").into(),
                    checked: fields
                        .get("web_search")
                        .map_or(settings.options.web_search, |value| value == "true"),
                });
            }
            if capabilities.web_search
                || !capabilities.reasoning_values.is_empty()
                || settings.options.reasoning.is_some()
                || settings.options.web_search
            {
                rows.push(button(t("Save settings"), "save_settings", !busy));
            }
        } else {
            rows.push(note(t("Could not load model capabilities"), true));
        }
    } else if busy {
        rows.push(note(t("Loading model capabilities…"), true));
    }
    rows.push(button(
        t("Refresh model capabilities"),
        "refresh_settings",
        !busy,
    ));
    rows
}

fn plugin_panel(language: Language, plugin: Option<&CodexPluginState>, busy: bool) -> Vec<Control> {
    let t = |text: &'static str| language.text(text);
    let mut rows = vec![
        note("Codex", false),
        note(t("Main Agent tool · Hooks + MCP"), true),
    ];
    if let Some(plugin) = plugin {
        if plugin.enabled {
            rows.push(note(
                t("Project text files: read and write · Automatic approval"),
                true,
            ));
        }
        if let Some(notice) = &plugin.notice {
            rows.push(note(language.text(notice), true));
        }
        if !plugin.installed {
            rows.push(note(t("Codex runs on the Linux server"), true));
            rows.push(button(
                t(if plugin.installing {
                    "Installing Codex…"
                } else {
                    "Install Codex"
                }),
                "plugin:install",
                !busy && !plugin.installing,
            ));
        } else if let Some(login) = &plugin.login {
            rows.push(note(
                t("Enter the device code on the official ChatGPT page"),
                true,
            ));
            rows.push(note(&login.code, false));
            rows.push(Control::Copy {
                label: t("Copy device code").into(),
                value: login.code.clone(),
            });
            if let Ok(url) = reqwest::Url::parse(&login.url)
                && url.scheme() == "https"
                && url.host_str() == Some("auth.openai.com")
                && url.path() == "/codex/device"
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.port_or_known_default() == Some(443)
            {
                rows.push(Control::BrowserLink {
                    label: t("Open ChatGPT sign-in").into(),
                    url: url.into(),
                });
            }
            rows.push(button(t("Cancel sign-in"), "plugin:cancel", !busy));
        } else {
            rows.push(note(
                t(if plugin.signed_in {
                    "Signed in to ChatGPT"
                } else {
                    "ChatGPT sign-in required"
                }),
                true,
            ));
            if plugin.signed_in {
                rows.push(button(t("Sign out of ChatGPT"), "plugin:sign-out", !busy));
            } else {
                rows.push(button(t("Sign in with ChatGPT"), "plugin:sign-in", !busy));
            }
            rows.push(note(
                t(if plugin.enabled {
                    "Enabled for Main"
                } else {
                    "Disabled for Main"
                }),
                true,
            ));
            if plugin.enabled {
                rows.push(button(t("Disable for Main"), "plugin:disable", !busy));
            } else if plugin.signed_in {
                rows.push(button(t("Enable for Main"), "plugin:enable", !busy));
            }
        }
    }
    rows.push(button(t("Refresh plugin status"), "refresh_plugin", !busy));
    rows
}

fn tasks_panel(
    language: Language,
    workspace: &Overview,
    project: Option<&str>,
    busy: bool,
) -> Vec<Control> {
    let mut rows = vec![
        button(language.text("All tasks"), "task_canvas", !busy),
        section(language, "Projects", "Add Project", "new_project", !busy),
    ];
    for item in &workspace.projects {
        rows.push(button(
            &item.name,
            &format!("task_project:{}", item.id),
            !busy,
        ));
    }
    rows.push(section(language, "Agents", "Add Agent", "new_agent", !busy));
    for agent in &workspace.agents {
        rows.push(button(&agent.name, "open:Agents", !busy));
    }
    rows.push(section(language, "Tasks", "Add Task", "new_task", !busy));
    let mut tasks = workspace
        .tasks
        .iter()
        .filter(|task| task.id != "home" && project.is_none_or(|id| id == task.project_id))
        .peekable();
    if tasks.peek().is_none() {
        rows.push(note(language.text("No Tasks yet"), true));
    }
    for task in tasks {
        rows.push(button(&task.title, &format!("task:{}", task.id), !busy));
        rows.push(note(language.text(task.status.label()), true));
    }
    rows
}

fn section(
    language: Language,
    label: &str,
    add_label: &str,
    event: &str,
    enabled: bool,
) -> Control {
    Control::Section {
        label: language.text(label).into(),
        add_label: language.text(add_label).into(),
        action: Box::new(button("+", event, enabled)),
    }
}

fn button(label: &str, event: &str, enabled: bool) -> Control {
    Control::Button {
        label: label.into(),
        event: event.into(),
        enabled,
    }
}

fn note(text: &str, quiet: bool) -> Control {
    Control::Note {
        text: text.into(),
        quiet,
    }
}

fn input(fields: &Fields, id: &str, hint: &str, mode: &str) -> Control {
    Control::Input {
        id: id.into(),
        hint: hint.into(),
        text: fields.get(id).cloned().unwrap_or_default(),
        mode: mode.into(),
    }
}

fn check(fields: &Fields, id: &str, label: &str) -> Control {
    Control::Check {
        id: id.into(),
        label: label.into(),
        checked: fields.get(id).is_some_and(|value| value == "true"),
    }
}

fn choice<'a>(
    fields: &Fields,
    id: &str,
    caption: &str,
    default: &str,
    choices: impl Iterator<Item = (&'a str, &'a str)>,
) -> Control {
    Control::Choice {
        id: id.into(),
        caption: caption.into(),
        value: fields.get(id).map_or(default, String::as_str).into(),
        choices: choices
            .map(|(key, label)| Choice {
                key: key.into(),
                label: label.into(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use octopus_protocol::{Status, Task};

    use super::*;

    #[test]
    fn home_shows_this_turn_and_history_retains_older_messages() {
        use octopus_protocol::{Conversation, Message};
        let turns = [
            (Role::User, "old"),
            (Role::Assistant, "first reply"),
            (Role::User, "new"),
        ];
        let mut app = App {
            screen: Screen::Home,
            conversation: Some(Conversation {
                task: Task {
                    id: "home".into(),
                    title: "Home".into(),
                    project_id: "home".into(),
                    agent_id: "octopus".into(),
                    status: Status::Running,
                },
                messages: turns
                    .into_iter()
                    .enumerate()
                    .map(|(seq, (role, text))| Message {
                        seq: seq as i64,
                        role,
                        text: text.into(),
                    })
                    .collect(),
            }),
            ..App::default()
        };
        assert!(
            matches!(&app.frame().body[..], [Control::Message { text, .. }, Control::Note { .. }] if text == "new")
        );
        let conversation = app.conversation.as_mut().unwrap();
        conversation.messages.push(Message {
            seq: 3,
            role: Role::Assistant,
            text: "**完成**".into(),
        });
        conversation.task.status = Status::Completed;
        let home = app.frame();
        assert!(home.compact_reply && !home.tail);
        assert_eq!(home.home_message_id, Some(3));
        assert!(matches!(&home.body[..], [Control::Message { text, .. }] if text == "**完成**"));
        app.operation("task:home", Fields::new());
        let history = app.frame();
        assert_eq!(history.body.len(), 4);
        assert!(history.tail);
    }

    #[test]
    fn translated_sidebar_preserves_task_titles_and_action_ids() {
        let workspace = Overview {
            projects: Vec::new(),
            agents: Vec::new(),
            tasks: vec![Task {
                id: "example".into(),
                title: "Home".into(),
                project_id: "home".into(),
                agent_id: "octopus".into(),
                status: Status::Running,
            }],
            provider: None,
            providers: Vec::new(),
            applications: Vec::new(),
            image: String::new(),
        };
        let rows = tasks_panel(Language::SimplifiedChinese, &workspace, None, false);
        assert!(rows.iter().any(|control| matches!(control,
            Control::Section { label, add_label, .. } if label == "任务" && add_label == "新建任务"
        )));
        assert!(rows.iter().any(|control| matches!(control,
            Control::Button { label, event, .. } if label == "Home" && event == "task:example"
        )));
        assert!(rows.iter().any(|control| matches!(control,
            Control::Note { text, .. } if text == "运行中"
        )));
    }
}
