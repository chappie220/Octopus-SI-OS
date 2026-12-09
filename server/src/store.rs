use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result, bail, ensure};
use octopus_protocol::{
    Action, Agent, Conversation, CreateAgent, CreateTask, MainOptions, Message, Overview, Project,
    ProviderKind, Role, SendMessage, Status, Task,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

pub struct Store(Mutex<Connection>);

pub struct Job {
    pub task: Task,
    pub action: Action,
    pub model: String,
    pub provider: ProviderKind,
    pub instructions: String,
    pub workspace_commands: bool,
    pub history: Vec<Message>,
}

impl Store {
    pub fn open(path: &Path, model: &str, provider: ProviderKind) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS projects(
                id TEXT PRIMARY KEY, name TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS agents(
                id TEXT PRIMARY KEY, name TEXT NOT NULL, model TEXT NOT NULL,
                instructions TEXT NOT NULL, commands INTEGER NOT NULL CHECK(commands IN (0, 1)),
                provider TEXT NOT NULL DEFAULT 'ollama' CHECK(provider IN ('ollama', 'openrouter', 'openai'))
             );
             CREATE TABLE IF NOT EXISTS tasks(
                id TEXT PRIMARY KEY, title TEXT NOT NULL, project TEXT NOT NULL REFERENCES projects(id),
                agent TEXT NOT NULL REFERENCES agents(id),
                status TEXT NOT NULL CHECK(status IN ('idle','queued','running','completed','failed')),
                action TEXT NOT NULL CHECK(action IN ('chat','command'))
             );
             CREATE TABLE IF NOT EXISTS messages(
                seq INTEGER PRIMARY KEY, task TEXT NOT NULL REFERENCES tasks(id),
                role TEXT NOT NULL CHECK(role IN ('user','assistant','tool','error')),
                text TEXT NOT NULL, request TEXT UNIQUE
             );
             CREATE INDEX IF NOT EXISTS messages_task_seq ON messages(task, seq);
             CREATE TABLE IF NOT EXISTS sandboxes(
                name TEXT PRIMARY KEY, task TEXT NOT NULL REFERENCES tasks(id)
             );
             CREATE TABLE IF NOT EXISTS telegram_cursor(
                bot INTEGER PRIMARY KEY, next_update INTEGER NOT NULL, next_part INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS settings(
                name TEXT PRIMARY KEY, value TEXT NOT NULL
             );
             INSERT OR IGNORE INTO projects(id, name) VALUES ('home', 'Home');",
        )?;
        let agents_sql: String = db.query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='agents'",
            [],
            |row| row.get(0),
        )?;
        let has_provider: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='provider')",
            [],
            |row| row.get(0),
        )?;
        if !has_provider {
            db.execute_batch(
                "ALTER TABLE agents ADD COLUMN provider TEXT NOT NULL DEFAULT 'ollama'
                 CHECK(provider IN ('ollama', 'openrouter', 'openai'));",
            )?;
        } else if !agents_sql.contains("'openai'") {
            db.execute_batch(
                "PRAGMA foreign_keys = OFF;
                 BEGIN;
                 CREATE TABLE agents_next(
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, model TEXT NOT NULL,
                    instructions TEXT NOT NULL, commands INTEGER NOT NULL CHECK(commands IN (0, 1)),
                    provider TEXT NOT NULL DEFAULT 'ollama' CHECK(provider IN ('ollama', 'openrouter', 'openai'))
                 );
                 INSERT INTO agents_next (id, name, model, instructions, commands, provider)
                 SELECT id, name, model, instructions, commands, provider FROM agents;
                 DROP TABLE agents;
                 ALTER TABLE agents_next RENAME TO agents;
                 COMMIT;
                 PRAGMA foreign_keys = ON;",
            )?;
        }
        db.execute(
            "INSERT INTO agents (id, name, model, instructions, commands, provider)
             VALUES ('octopus', 'Octopus', ?1, '', 0, ?2)
             ON CONFLICT(id) DO UPDATE SET model=excluded.model, provider=excluded.provider",
            params![model, provider.as_str()],
        )?;
        db.execute(
            "INSERT OR IGNORE INTO tasks VALUES ('home', 'Home', 'home', 'octopus', 'idle', 'chat')",
            [],
        )?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0
            .lock()
            .map_err(|_| anyhow::anyhow!("state database lock was lost"))
    }

    pub fn setting(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .db()?
            .query_row("SELECT value FROM settings WHERE name=?1", [name], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn save_setting(&self, name: &str, value: &str) -> Result<()> {
        self.db()?.execute(
            "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET value=excluded.value",
            params![name, value],
        )?;
        Ok(())
    }

    pub fn main_options(&self, provider: ProviderKind, model: &str) -> Result<MainOptions> {
        self.setting(&format!("main:{}:{model}", provider.as_str()))?
            .map_or_else(
                || Ok(MainOptions::default()),
                |value| Ok(serde_json::from_str(&value)?),
            )
    }

    pub fn save_main_options(
        &self,
        provider: ProviderKind,
        model: &str,
        options: &MainOptions,
    ) -> Result<()> {
        self.save_setting(
            &format!("main:{}:{model}", provider.as_str()),
            &serde_json::to_string(options)?,
        )
    }

    pub fn overview(
        &self,
        provider: Option<String>,
        providers: Vec<ProviderKind>,
        image: String,
    ) -> Result<Overview> {
        let db = self.db()?;
        let projects = db
            .prepare("SELECT id, name FROM projects WHERE id != 'home' ORDER BY rowid")?
            .query_map([], |row| {
                Ok(Project {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let agents = db
            .prepare("SELECT id, name, model, commands, provider FROM agents ORDER BY rowid")?
            .query_map([], |row| {
                Ok(Agent {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    model: row.get(2)?,
                    workspace_commands: row.get(3)?,
                    provider: provider_at(row, 4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let tasks = db
            .prepare(
                "SELECT id, title, project, agent, status FROM tasks ORDER BY rowid DESC LIMIT 500",
            )?
            .query_map([], task_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Overview {
            projects,
            agents,
            tasks,
            provider,
            providers,
            applications: Vec::new(),
            image,
        })
    }

    pub fn create_project(&self, name: String) -> Result<Project> {
        let id = Uuid::new_v4().to_string();
        self.db()?
            .execute("INSERT INTO projects VALUES (?1, ?2)", params![id, name])?;
        Ok(Project { id, name })
    }

    pub fn create_agent(&self, input: CreateAgent, provider: ProviderKind) -> Result<Agent> {
        let id = Uuid::new_v4().to_string();
        self.db()?.execute(
            "INSERT INTO agents (id, name, model, instructions, commands, provider)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                input.name,
                input.model,
                input.instructions,
                input.workspace_commands,
                provider.as_str()
            ],
        )?;
        Ok(Agent {
            id,
            name: input.name,
            model: input.model,
            provider,
            workspace_commands: input.workspace_commands,
        })
    }

    pub fn create_task(&self, input: CreateTask) -> Result<Task> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        if let Some(task) = find_task(&tx, &input.id)? {
            let original: (String, String) = tx.query_row(
                "SELECT messages.text, tasks.action FROM messages JOIN tasks ON tasks.id=messages.task
                 WHERE messages.task=?1 AND messages.request=?1", [&input.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            ensure!(
                task.title == input.title
                    && task.project_id == input.project_id
                    && task.agent_id == input.agent_id
                    && original.0 == input.text
                    && original.1 == action_text(input.action),
                "Request ID is already in use",
            );
            return Ok(task);
        }
        let project: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [&input.project_id],
            |row| row.get(0),
        )?;
        ensure!(project, "Project does not exist");
        let commands: Option<bool> = tx
            .query_row(
                "SELECT commands FROM agents WHERE id=?1",
                [&input.agent_id],
                |row| row.get(0),
            )
            .optional()?;
        let commands = commands.context("Agent does not exist")?;
        ensure!(
            input.action != Action::Command || commands,
            "Choose an Agent with workspace commands enabled"
        );
        tx.execute(
            "INSERT INTO tasks VALUES (?1, ?2, ?3, ?4, 'queued', ?5)",
            params![
                input.id,
                input.title,
                input.project_id,
                input.agent_id,
                action_text(input.action)
            ],
        )?;
        tx.execute(
            "INSERT INTO messages(task, role, text, request) VALUES (?1, 'user', ?2, ?1)",
            params![input.id, input.text],
        )?;
        let task = find_task(&tx, &input.id)?.context("Task disappeared after creation")?;
        tx.commit()?;
        Ok(task)
    }

    pub fn send(&self, id: &str, input: SendMessage) -> Result<Task> {
        self.try_send(id, &input)?
            .context("Wait for the current turn to finish")
    }

    pub fn try_send(&self, id: &str, input: &SendMessage) -> Result<Option<Task>> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let mut task = find_task(&tx, id)?.context("Conversation does not exist")?;
        let prior: Option<(String, String)> = tx
            .query_row(
                "SELECT task, text FROM messages WHERE request=?1",
                [&input.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((prior_task, prior_text)) = prior {
            ensure!(
                prior_task == id && prior_text == input.text,
                "Request ID is already in use"
            );
            return Ok(Some(task));
        }
        if task.status.is_busy() {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO messages(task, role, text, request) VALUES (?1, 'user', ?2, ?3)",
            params![id, input.text, input.id],
        )?;
        tx.execute("UPDATE tasks SET status='queued' WHERE id=?1", [id])?;
        tx.commit()?;
        task.status = Status::Queued;
        Ok(Some(task))
    }

    pub fn ensure_telegram_chat(&self, id: &str) -> Result<()> {
        self.db()?.execute(
            "INSERT OR IGNORE INTO tasks VALUES (?1, 'Telegram', 'home', 'octopus', 'idle', 'chat')",
            [id],
        )?;
        Ok(())
    }

    pub fn telegram_cursor(&self, bot: i64) -> Result<(i64, u32)> {
        Ok(self
            .db()?
            .query_row(
                "SELECT next_update, next_part FROM telegram_cursor WHERE bot=?1",
                [bot],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn advance_telegram(&self, bot: i64, update: i64, part: u32) -> Result<()> {
        self.db()?.execute(
            "INSERT INTO telegram_cursor VALUES (?1, ?2, ?3) ON CONFLICT(bot) DO UPDATE
             SET next_update=excluded.next_update, next_part=excluded.next_part",
            params![bot, update, part],
        )?;
        Ok(())
    }

    pub fn turn_reply(&self, task: &str, request: &str) -> Result<Option<String>> {
        let db = self.db()?;
        Ok(db.query_row(
            "SELECT reply.text FROM messages AS input JOIN messages AS reply ON reply.task=input.task
             WHERE input.task=?1 AND input.request=?2 AND reply.seq>input.seq
             AND reply.role IN ('assistant','error')
             AND NOT EXISTS (SELECT 1 FROM messages AS later WHERE later.task=input.task
                AND later.role='user' AND later.seq>input.seq AND later.seq<reply.seq)
             ORDER BY reply.seq LIMIT 1",
            params![task, request], |row| row.get(0),
        ).optional()?)
    }

    pub fn conversation(&self, id: &str) -> Result<Option<Conversation>> {
        let db = self.db()?;
        let Some(task) = find_task(&db, id)? else {
            return Ok(None);
        };
        Ok(Some(Conversation {
            task,
            messages: messages(&db, id, 80)?,
        }))
    }

    pub fn claim(&self) -> Result<Option<Job>> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let Some(job) = tx
            .query_row(
                "SELECT tasks.id, tasks.title, tasks.project, tasks.agent, tasks.status,
                    tasks.action, agents.model, agents.instructions, agents.commands, agents.provider
             FROM tasks JOIN agents ON tasks.agent=agents.id
             WHERE tasks.status='queued'
             ORDER BY (SELECT MAX(seq) FROM messages WHERE task=tasks.id) LIMIT 1",
                [],
                |row| {
                    Ok(Job {
                        task: task_row(row)?,
                        action: if row.get::<_, String>(5)? == "command" {
                            Action::Command
                        } else {
                            Action::Chat
                        },
                        model: row.get(6)?,
                        instructions: row.get(7)?,
                        workspace_commands: row.get(8)?,
                        provider: provider_at(row, 9)?,
                        history: Vec::new(),
                    })
                },
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut job = job;
        job.history = messages(&tx, &job.task.id, 24)?;
        tx.execute(
            "UPDATE tasks SET status='running' WHERE id=?1",
            [&job.task.id],
        )?;
        tx.commit()?;
        job.task.status = Status::Running;
        Ok(Some(job))
    }

    pub fn add_tool_output(&self, id: &str, text: &str) -> Result<()> {
        self.db()?.execute(
            "INSERT INTO messages(task, role, text) VALUES (?1, 'tool', ?2)",
            params![id, text],
        )?;
        Ok(())
    }

    pub fn finish(&self, id: &str, result: Result<String>) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let (status, role, text) = match result {
            Ok(text) => ("completed", "assistant", text),
            Err(error) => ("failed", "error", error.to_string()),
        };
        tx.execute(
            "INSERT INTO messages(task, role, text) VALUES (?1, ?2, ?3)",
            params![id, role, text],
        )?;
        tx.execute(
            "UPDATE tasks SET status=?2 WHERE id=?1 AND status='running'",
            params![id, status],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn interrupt_running(&self) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        tx.execute(
            "INSERT INTO messages(task, role, text)
             SELECT id, 'error', 'The runtime restarted during this turn. Check the workspace before trying again.'
             FROM tasks WHERE status='running'", [],
        )?;
        tx.execute(
            "UPDATE tasks SET status='failed' WHERE status='running'",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn retire_container(&self, name: &str) -> Result<()> {
        self.db()?
            .execute("DELETE FROM sandboxes WHERE name=?1", [name])?;
        Ok(())
    }

    pub fn pending_containers(&self) -> Result<Vec<String>> {
        Ok(self
            .db()?
            .prepare("SELECT name FROM sandboxes")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
}

fn find_task(db: &Connection, id: &str) -> Result<Option<Task>> {
    Ok(db
        .query_row(
            "SELECT id, title, project, agent, status FROM tasks WHERE id=?1",
            [id],
            task_row,
        )
        .optional()?)
}

fn provider_at(row: &Row<'_>, index: usize) -> rusqlite::Result<ProviderKind> {
    row.get::<_, String>(index)?
        .parse()
        .map_err(|_| rusqlite::Error::InvalidQuery)
}

fn task_row(row: &Row<'_>) -> rusqlite::Result<Task> {
    let status = match row.get::<_, String>(4)?.as_str() {
        "idle" => Status::Idle,
        "queued" => Status::Queued,
        "running" => Status::Running,
        "completed" => Status::Completed,
        "failed" => Status::Failed,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        project_id: row.get(2)?,
        agent_id: row.get(3)?,
        status,
    })
}

fn messages(db: &Connection, id: &str, limit: u32) -> Result<Vec<Message>> {
    let mut query = db
        .prepare("SELECT seq, role, text FROM messages WHERE task=?1 ORDER BY seq DESC LIMIT ?2")?;
    let mut rows = query.query(params![id, limit])?;
    let mut output = Vec::new();
    while let Some(row) = rows.next()? {
        let role = match row.get::<_, String>(1)?.as_str() {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            "error" => Role::Error,
            _ => bail!("Unknown stored message role"),
        };
        output.push(Message {
            seq: row.get(0)?,
            role,
            text: row.get(2)?,
        });
    }
    output.reverse();
    Ok(output)
}

fn action_text(action: Action) -> &'static str {
    match action {
        Action::Chat => "chat",
        Action::Command => "command",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_two_provider_agents_table_to_accept_openai() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("octopus.sqlite3");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE projects(id TEXT PRIMARY KEY, name TEXT NOT NULL);
                 CREATE TABLE agents(
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, model TEXT NOT NULL,
                    instructions TEXT NOT NULL, commands INTEGER NOT NULL CHECK(commands IN (0, 1)),
                    provider TEXT NOT NULL DEFAULT 'ollama' CHECK(provider IN ('ollama', 'openrouter'))
                 );
                 INSERT INTO projects VALUES ('home', 'Home');
                 INSERT INTO agents VALUES ('octopus', 'Octopus', 'old', '', 0, 'openrouter');",
            )
            .unwrap();
        }
        let store = Store::open(&path, "gpt-6-luna", ProviderKind::OpenAI).unwrap();
        let created = store
            .create_agent(
                CreateAgent {
                    name: "OpenAI Agent".into(),
                    model: "gpt-6-luna".into(),
                    provider: Some(ProviderKind::OpenAI),
                    instructions: String::new(),
                    workspace_commands: false,
                },
                ProviderKind::OpenAI,
            )
            .unwrap();
        assert_eq!(created.provider, ProviderKind::OpenAI);
    }
}
