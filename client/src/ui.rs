use std::collections::BTreeMap;

use octopus_protocol::{Conversation, Overview, Role};
use serde::Serialize;

use crate::Language;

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
    Drivers,
    NewProject,
    NewAgent,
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

    fn title(&self) -> &str {
        match self {
            Self::Connect | Self::Menu => "Octopus",
            Self::Home => "Home",
            Self::Projects => "Projects",
            Self::Agents => "Agents",
            Self::Tasks(_) | Self::Task(_) => "Tasks",
            Self::Applications => "Applications",
            Self::Drivers => "Drivers",
            Self::NewProject => "New Project",
            Self::NewAgent => "New Agent",
            Self::NewTask(_) => "New Task",
        }
    }
}

#[derive(Serialize)]
pub struct Frame {
    pub heading: String,
    pub navigation: bool,
    pub destination: &'static str,
    pub welcome_mark: bool,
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
    },
}

#[derive(Serialize)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

pub fn frame(
    language: Language,
    current: &Screen,
    workspace: Option<&Overview>,
    conversation: Option<&Conversation>,
    fields: &Fields,
    busy: bool,
    error: &str,
) -> Frame {
    let mut frame = Frame {
        heading: language.text(current.title()).into(),
        navigation: *current != Screen::Connect,
        destination: match current {
            Screen::Home => "Home",
            Screen::Applications => "Applications",
            Screen::Drivers => "Drivers",
            Screen::Connect | Screen::Menu => "",
            _ => "Tasks",
        },
        welcome_mark: false,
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
            frame.tail = true;
            if let Some(value) = conversation {
                if value.task.id != "home" {
                    frame.heading = value.task.title.clone();
                }
                if value.messages.is_empty() {
                    frame.welcome_mark = true;
                    frame
                        .body
                        .push(note(language.text("How can I help?"), false));
                }
                for message in &value.messages {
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
                        language.text("Message Octopus"),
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
                if workspace.providers.is_empty() {
                    frame.body.push(note(
                        workspace
                            .provider
                            .as_deref()
                            .unwrap_or(language.text("No model provider connected")),
                        false,
                    ));
                }
                for provider in &workspace.providers {
                    frame.body.push(note(provider.label(), false));
                    if workspace.provider.as_deref() == Some(provider.label()) {
                        frame.body.push(note(language.text("Home provider"), true));
                    }
                }
                for app in &workspace.applications {
                    frame.body.push(note(&app.name, false));
                    frame.body.push(note(language.text(&app.detail), true));
                }
            }
        }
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
        Screen::NewAgent => {
            frame
                .body
                .push(input(fields, "name", language.text("Agent name"), "text"));
            if let Some(workspace) = workspace
                && let Some(default) = workspace
                    .providers
                    .iter()
                    .find(|provider| workspace.provider.as_deref() == Some(provider.label()))
                    .or_else(|| workspace.providers.first())
            {
                frame.body.push(choice(
                    fields,
                    "provider",
                    language.text("Provider"),
                    default.as_str(),
                    workspace
                        .providers
                        .iter()
                        .map(|provider| (provider.as_str(), provider.label())),
                ));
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
            frame
                .body
                .push(button(language.text("Create Agent"), "save_agent", !busy));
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
