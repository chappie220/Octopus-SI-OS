mod client;
mod ui;

use std::collections::HashMap;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicI64, Ordering},
};

use client::Session;
use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::{jboolean, jlong, jstring},
};
use octopus_protocol::{
    Action, Agent, Conversation, CreateAgent, CreateProject, CreateTask, Overview, Project,
    SendMessage, Task,
};
use serde::Serialize;
use ui::{Fields, Frame, Screen, frame};
use uuid::Uuid;

static NEXT: AtomicI64 = AtomicI64::new(1);
static ACTIVITIES: LazyLock<Mutex<HashMap<i64, App>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Default)]
struct App {
    screen: Screen,
    before_menu: Screen,
    session: Option<Session>,
    workspace: Option<Overview>,
    conversation: Option<Conversation>,
    fields: Fields,
    pending: Option<Work>,
    busy: bool,
    error: String,
    retry: Option<(String, String)>,
}

enum Work {
    Connect(String, String),
    Refresh(Option<String>),
    NewProject(CreateProject),
    NewAgent(CreateAgent),
    NewTask(CreateTask),
    Send(String, SendMessage),
}

struct Update {
    session: Option<Session>,
    screen: Option<Screen>,
    workspace: Overview,
    conversation: Option<Conversation>,
    clear_fields: bool,
}

#[derive(Serialize)]
struct EventResult {
    frame: Option<Frame>,
    fetch: bool,
}

impl App {
    fn frame(&self) -> Frame {
        frame(
            &self.screen,
            self.workspace.as_ref(),
            self.conversation.as_ref(),
            &self.fields,
            self.busy,
            &self.error,
        )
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

    fn operation(&mut self, event: &str, fields: Fields) -> EventResult {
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
                self.pending = Some(Work::Refresh(self.screen.task_id().map(str::to_owned)));
                self.busy = true;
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
                Screen::NewAgent => self.go(Screen::Agents),
                Screen::NewProject => self.go(Screen::Projects),
                Screen::NewTask(project) => self.go(Screen::Tasks(project.clone())),
                Screen::Task(_) => self.go(Screen::Tasks(None)),
                _ => self.go(Screen::Home),
            },
            "disconnect" => *self = Self::default(),
            "open:Home" => self.go(Screen::Home),
            "open:Projects" => self.go(Screen::Projects),
            "open:Agents" => self.go(Screen::Agents),
            "open:Tasks" => self.go(Screen::Tasks(None)),
            "open:Applications" => self.go(Screen::Applications),
            "open:Drivers" => self.go(Screen::Drivers),
            "new_project" => self.go(Screen::NewProject),
            "new_agent" => self.go(Screen::NewAgent),
            "new_task" => {
                let project = match &self.screen {
                    Screen::Tasks(id) => id.clone(),
                    _ => None,
                };
                self.go(Screen::NewTask(project));
            }
            "save_project" => self.queue(Work::NewProject(CreateProject {
                name: field("name"),
            })),
            "save_agent" => self.queue(Work::NewAgent(CreateAgent {
                name: field("name"),
                model: field("model"),
                provider: field("provider").parse().ok(),
                instructions: field("instructions"),
                workspace_commands: field("commands") == "true",
            })),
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
            _ => {}
        }
        EventResult {
            frame: Some(self.frame()),
            fetch: self.pending.is_some(),
        }
    }

    fn request_id(&mut self, intent: String) -> String {
        if let Some((previous, id)) = &self.retry {
            if *previous == intent {
                return id.clone();
            }
        }
        let id = Uuid::new_v4().to_string();
        self.retry = Some((intent, id.clone()));
        id
    }

    fn apply(&mut self, result: Result<Update, String>, refresh: bool) -> bool {
        self.busy = false;
        match result {
            Ok(update) => {
                let changed = self.error.len() > 0
                    || self.workspace.as_ref() != Some(&update.workspace)
                    || self.conversation != update.conversation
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
                self.workspace = Some(update.workspace);
                self.conversation = update.conversation;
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
    let mut connected = None;
    let mut screen = None;
    let mut clear_fields = true;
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
        Work::NewAgent(input) => {
            session.post::<Agent>("/agents", &input)?;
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
    };
    let workspace = session.overview()?;
    let conversation = target
        .as_deref()
        .map(|task| session.task(task))
        .transpose()?;
    Ok(Update {
        session: connected,
        screen,
        workspace,
        conversation,
        clear_fields,
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_open(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ACTIVITIES
        .lock()
        .expect("activity lock")
        .insert(id, App::default());
    id
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_close(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) {
    ACTIVITIES.lock().expect("activity lock").remove(&id);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_frame(
    env: JNIEnv,
    _class: JClass,
    id: jlong,
) -> jstring {
    let activities = ACTIVITIES.lock().expect("activity lock");
    activities
        .get(&id)
        .map_or(std::ptr::null_mut(), |app| encode(&env, app.frame()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_event(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
    event: JString,
    fields: JString,
) -> jstring {
    let Ok(name) = env.get_string(&event).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(json) = env.get_string(&fields).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(fields) = serde_json::from_str(&json) else {
        return std::ptr::null_mut();
    };
    let mut activities = ACTIVITIES.lock().expect("activity lock");
    activities.get_mut(&id).map_or(std::ptr::null_mut(), |app| {
        encode(&env, app.operation(&name, fields))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_fetch(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) -> jboolean {
    let (work, session) = {
        let mut activities = ACTIVITIES.lock().expect("activity lock");
        let Some(app) = activities.get_mut(&id) else {
            return 0;
        };
        let Some(work) = app.pending.take() else {
            return 0;
        };
        (work, app.session.clone())
    };
    let refresh = matches!(work, Work::Refresh(_));
    let result = perform(work, session);
    let mut activities = ACTIVITIES.lock().expect("activity lock");
    activities
        .get_mut(&id)
        .map_or(0, |app| u8::from(app.apply(result, refresh)))
}

fn encode(env: &JNIEnv, value: impl Serialize) -> jstring {
    serde_json::to_string(&value)
        .ok()
        .and_then(|value| env.new_string(value).ok())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}
