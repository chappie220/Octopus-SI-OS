#![forbid(unsafe_code)]

mod client;
mod language;
mod markdown;
pub mod surface;
mod ui;

use client::Session;
use octopus_protocol::{
    Action, Agent, AgentMemory, CodexPluginState, Conversation, CreateAgent, CreateProject,
    CreateTask, MainOptions, MainSettings, Overview, Project, SaveMainSettings, SendMessage, Task,
};
use serde::Serialize;
use ui::frame;
use uuid::Uuid;

pub use language::Language;
pub use ui::{Choice, Control, Fields, Frame, Screen};

#[derive(Default)]
pub struct App {
    language: Language,
    screen: Screen,
    before_menu: Screen,
    session: Option<Session>,
    workspace: Option<Overview>,
    conversation: Option<Conversation>,
    settings: Option<MainSettings>,
    plugin: Option<CodexPluginState>,
    memory_revision: String,
    fields: Fields,
    pending: Option<Work>,
    busy: bool,
    refreshing: bool,
    error: String,
    retry: Option<(String, String)>,
}

enum Work {
    Connect(String, String),
    Refresh(Option<String>),
    NewProject(CreateProject),
    ReadMemory(String),
    SaveMemory(String, AgentMemory),
    SaveAgent(Option<String>, CreateAgent),
    NewTask(CreateTask),
    Send(String, SendMessage),
    Settings(bool),
    SaveSettings(SaveMainSettings),
    Plugin(bool),
    PluginAction(String),
}

struct Update {
    session: Option<Session>,
    screen: Option<Screen>,
    workspace: Overview,
    conversation: Option<Conversation>,
    settings: Option<MainSettings>,
    plugin: Option<CodexPluginState>,
    memory: Option<AgentMemory>,
    clear_fields: bool,
}

#[derive(Serialize)]
pub struct EventResult {
    pub frame: Option<Frame>,
    pub fetch: bool,
}

pub struct Request {
    work: Work,
    session: Option<Session>,
}

pub struct Completion {
    result: Result<Update, String>,
    refresh: bool,
}

impl Request {
    pub fn run(self) -> Completion {
        let refresh = matches!(self.work, Work::Refresh(_) | Work::Plugin(false));
        Completion {
            result: perform(self.work, self.session),
            refresh,
        }
    }
}

impl App {
    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn workspace(&self) -> Option<&Overview> {
        self.workspace.as_ref()
    }

    pub fn take_request(&mut self) -> Option<Request> {
        self.pending.take().map(|work| Request {
            work,
            session: self.session.clone(),
        })
    }

    pub fn finish(&mut self, completion: Completion) -> bool {
        self.apply(completion.result, completion.refresh)
    }

    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    pub fn frame(&self) -> Frame {
        frame(self)
    }

    fn go(&mut self, screen: Screen) {
        let changed_task = self.screen.task_id() != screen.task_id();
        self.screen = screen;
        self.error.clear();
        self.fields.clear();
        self.retry = None;
        if changed_task {
            self.conversation = None;
        }
        if let Some(task) = self.screen.task_id() {
            self.queue(Work::Refresh(Some(task.into())));
        }
    }

    fn queue(&mut self, work: Work) {
        self.pending = Some(work);
        self.busy = true;
        self.error.clear();
    }

    pub fn operation(&mut self, event: &str, fields: Fields) -> EventResult {
        if self.busy {
            return EventResult {
                frame: None,
                fetch: false,
            };
        }
        self.fields = fields;
        let field = |id: &str| self.fields.get(id).cloned().unwrap_or_default();
        match event {
            "poll" => {
                if self.session.is_none() {
                    return EventResult {
                        frame: None,
                        fetch: false,
                    };
                }
                self.pending = Some(if self.screen == Screen::Plugins {
                    Work::Plugin(false)
                } else {
                    Work::Refresh(self.screen.task_id().map(str::to_owned))
                });
                self.busy = true;
                self.refreshing = true;
                return EventResult {
                    frame: None,
                    fetch: true,
                };
            }
            "connect" => self.queue(Work::Connect(field("origin"), field("token"))),
            "nav" => {
                if self.screen == Screen::Menu {
                    self.go(self.before_menu.clone());
                } else {
                    self.before_menu = self.screen.clone();
                    self.screen = Screen::Menu;
                }
            }
            "back" => match &self.screen {
                Screen::Menu => self.go(self.before_menu.clone()),
                Screen::NewAgent | Screen::EditAgent(_) | Screen::Memory(_) => {
                    self.go(Screen::Agents)
                }
                Screen::NewProject => self.go(Screen::Projects),
                Screen::NewTask(project) => self.go(Screen::Tasks(project.clone())),
                Screen::Task(id) if id == "home" => self.go(Screen::Home),
                Screen::Task(_) => self.go(Screen::Tasks(None)),
                _ => self.go(Screen::Home),
            },
            "disconnect" => {
                *self = Self {
                    language: self.language,
                    ..Self::default()
                }
            }
            "open:Home" => self.go(Screen::Home),
            "open:Projects" => self.go(Screen::Projects),
            "open:Agents" => self.go(Screen::Agents),
            "open:Tasks" => self.go(Screen::Tasks(None)),
            "task_canvas" => self.go(Screen::NewTask(None)),
            "open:Applications" => self.go(Screen::Applications),
            "open:Settings" => {
                self.go(Screen::Settings);
                self.queue(Work::Settings(false));
            }
            "open:Plugins" => {
                self.go(Screen::Plugins);
                self.queue(Work::Plugin(true));
            }
            "refresh_settings" => self.queue(Work::Settings(true)),
            "refresh_plugin" => self.queue(Work::Plugin(true)),
            "save_settings" => {
                if let Some(settings) = &self.settings {
                    let level = field("reasoning");
                    let reasoning = if level == "auto" || level.is_empty() {
                        None
                    } else {
                        serde_json::from_str(&level).ok()
                    };
                    self.queue(Work::SaveSettings(SaveMainSettings {
                        provider: settings.provider,
                        model: settings.model.clone(),
                        options: MainOptions {
                            reasoning,
                            web_search: field("web_search") == "true",
                        },
                    }));
                }
            }
            event if event.starts_with("plugin:") => {
                self.queue(Work::PluginAction(event[7..].into()))
            }
            "open:Drivers" => self.go(Screen::Drivers),
            "new_project" => self.go(Screen::NewProject),
            event if event.starts_with("edit_agent:") => {
                let id = &event["edit_agent:".len()..];
                if let Some(agent) = self
                    .workspace
                    .as_ref()
                    .and_then(|w| w.agents.iter().find(|a| a.id == id))
                    .cloned()
                {
                    self.go(Screen::EditAgent(agent.id));
                    self.fields = Fields::from([
                        ("name".into(), agent.name),
                        ("model".into(), agent.model),
                        ("instructions".into(), agent.instructions),
                        ("provider".into(), agent.provider.as_str().into()),
                        ("commands".into(), agent.workspace_commands.to_string()),
                    ]);
                }
            }
            event if event.starts_with("memory:") => {
                self.queue(Work::ReadMemory(event["memory:".len()..].into()));
            }
            "save_memory" => {
                if let Screen::Memory(id) = &self.screen {
                    self.queue(Work::SaveMemory(
                        id.clone(),
                        AgentMemory {
                            text: field("memory"),
                            revision: self.memory_revision.clone(),
                        },
                    ));
                }
            }
            "new_agent" => self.go(Screen::NewAgent),
            "new_task" => {
                let project = match &self.screen {
                    Screen::Tasks(id) | Screen::NewTask(id) => id.clone(),
                    _ => None,
                };
                self.go(Screen::NewTask(project));
            }
            "save_project" => self.queue(Work::NewProject(CreateProject {
                name: field("name"),
            })),
            "save_agent" => self.queue(Work::SaveAgent(
                match &self.screen {
                    Screen::EditAgent(id) => Some(id.clone()),
                    _ => None,
                },
                CreateAgent {
                    name: field("name"),
                    model: field("model"),
                    provider: field("provider").parse().ok(),
                    instructions: field("instructions"),
                    workspace_commands: field("commands") == "true",
                },
            )),
            "save_task" => {
                let text = field("text");
                let title = match field("title") {
                    title if title.trim().is_empty() => text.trim().chars().take(60).collect(),
                    title => title,
                };
                let mut input = CreateTask {
                    id: String::new(),
                    title,
                    text,
                    project_id: field("project"),
                    agent_id: field("agent"),
                    action: if field("shell") == "true" {
                        Action::Command
                    } else {
                        Action::Chat
                    },
                };
                input.id =
                    self.request_id(serde_json::to_string(&input).expect("task input encodes"));
                self.queue(Work::NewTask(input));
            }
            "send" => {
                let text = field("message");
                if let Some(task_id) = self.screen.task_id().map(str::to_owned) {
                    let id = self.request_id(format!("{task_id}:{text}"));
                    self.queue(Work::Send(task_id, SendMessage { id, text }));
                }
            }
            event if event.starts_with("task:") => self.go(Screen::Task(event[5..].into())),
            event if event.starts_with("project:") => {
                self.go(Screen::Tasks(Some(event[8..].into())))
            }
            event if event.starts_with("task_project:") => {
                self.go(Screen::NewTask(Some(event[13..].into())))
            }
            _ => {}
        }
        EventResult {
            frame: Some(self.frame()),
            fetch: self.pending.is_some(),
        }
    }

    fn request_id(&mut self, intent: String) -> String {
        if let Some((previous, id)) = &self.retry
            && *previous == intent
        {
            return id.clone();
        }
        let id = Uuid::new_v4().to_string();
        self.retry = Some((intent, id.clone()));
        id
    }

    fn apply(&mut self, result: Result<Update, String>, refresh: bool) -> bool {
        self.busy = false;
        self.refreshing = false;
        match result {
            Ok(update) => {
                let changed = !self.error.is_empty()
                    || self.workspace.as_ref() != Some(&update.workspace)
                    || self.conversation != update.conversation
                    || update
                        .settings
                        .as_ref()
                        .is_some_and(|settings| Some(settings) != self.settings.as_ref())
                    || update
                        .plugin
                        .as_ref()
                        .is_some_and(|plugin| Some(plugin) != self.plugin.as_ref())
                    || update.screen.is_some();
                self.error.clear();
                if let Some(session) = update.session {
                    self.session = Some(session);
                }
                if let Some(screen) = update.screen {
                    self.screen = screen;
                }
                if update.clear_fields {
                    self.fields.clear();
                    self.retry = None;
                }
                if let Some(memory) = update.memory {
                    self.memory_revision = memory.revision;
                    self.fields.insert("memory".into(), memory.text);
                }
                self.workspace = Some(update.workspace);
                self.conversation = update.conversation;
                if let Some(settings) = update.settings {
                    self.settings = Some(settings);
                }
                if let Some(plugin) = update.plugin {
                    self.plugin = Some(plugin);
                }
                changed || !refresh
            }
            Err(error) => {
                let changed = self.error != error;
                self.error = error;
                changed || !refresh
            }
        }
    }
}

fn perform(work: Work, session: Option<Session>) -> Result<Update, String> {
    let mut memory = None;
    let mut connected = None;
    let mut screen = None;
    let mut clear_fields = true;
    let mut settings = None;
    let mut plugin = None;
    let session = match &work {
        Work::Connect(origin, token) => {
            let session = Session::connect(origin, token)?;
            connected = Some(session.clone());
            session
        }
        _ => session.ok_or("Connect to Octopus first")?,
    };
    let target = match work {
        Work::Connect(_, _) => {
            screen = Some(Screen::Home);
            Some("home".into())
        }
        Work::Refresh(task) => {
            clear_fields = false;
            task
        }
        Work::NewProject(input) => {
            session.post::<Project>("/projects", &input)?;
            screen = Some(Screen::Projects);
            None
        }
        Work::ReadMemory(id) => {
            memory = Some(session.get(&format!("/agents/{id}/memory"), false)?);
            screen = Some(Screen::Memory(id));
            None
        }
        Work::SaveMemory(id, input) => {
            session.post::<AgentMemory>(&format!("/agents/{id}/memory"), &input)?;
            screen = Some(Screen::Agents);
            None
        }
        Work::SaveAgent(id, input) => {
            let route = id.map_or_else(|| "/agents".into(), |id| format!("/agents/{id}"));
            session.post::<Agent>(&route, &input)?;
            screen = Some(Screen::Agents);
            None
        }
        Work::NewTask(input) => {
            let task: Task = session.post("/tasks", &input)?;
            screen = Some(Screen::Task(task.id.clone()));
            Some(task.id)
        }
        Work::Send(task, input) => {
            session.post::<Task>(&format!("/tasks/{task}/messages"), &input)?;
            Some(task)
        }
        Work::Settings(refresh) => {
            settings = Some(session.get("/settings/main", refresh)?);
            None
        }
        Work::SaveSettings(input) => {
            settings = Some(session.post("/settings/main", &input)?);
            None
        }
        Work::Plugin(refresh) => {
            clear_fields = refresh;
            plugin = Some(session.get("/plugins/codex", refresh)?);
            None
        }
        Work::PluginAction(action) => {
            let route = format!("/plugins/codex/{action}");
            plugin = Some(session.post(&route, &())?);
            None
        }
    };
    let workspace = session.overview()?;
    let conversation = target
        .as_deref()
        .map(|task| session.task(task))
        .transpose()?;
    Ok(Update {
        memory,
        session: connected,
        screen,
        workspace,
        conversation,
        settings,
        plugin,
        clear_fields,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_language_relabels_connection_errors_and_preserves_input() {
        let mut app = App::default();
        let fields = Fields::from([("origin".into(), "draft address".into())]);
        assert!(app.operation("connect", fields).fetch);
        let result = app.take_request().unwrap().run();
        assert!(app.finish(result));
        let english = app.frame();
        app.set_language(Language::from_tag("zh-CN"));
        let chinese = app.frame();
        assert_eq!(english.error, "Enter the Octopus server address");
        assert_eq!(chinese.error, "请输入 Octopus 服务器地址");
        assert!(chinese.body.iter().any(|control| matches!(control,
            Control::Input { id, hint, text, .. }
                if id == "origin" && hint == "服务器地址" && text == "draft address"
        )));
        app.operation("disconnect", Fields::new());
        assert!(app.frame().body.iter().any(|control| matches!(control,
            Control::Button { label, event, .. } if label == "连接" && event == "connect"
        )));
    }

    #[test]
    fn language_switch_during_poll_keeps_controls_enabled() {
        let mut app = App {
            screen: Screen::Projects,
            session: Some(Session::connect("http://127.0.0.1:4180", &"0".repeat(64)).unwrap()),
            ..App::default()
        };
        assert!(app.operation("poll", Fields::new()).fetch);
        app.set_language(Language::SimplifiedChinese);
        let frame = app.frame();
        assert_eq!(frame.heading, "项目");
        assert!(matches!(
            frame.action,
            Some(Control::Button { enabled: true, .. })
        ));
    }
}
