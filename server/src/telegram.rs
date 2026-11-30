use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use octopus_protocol::{Application, SendMessage};
use reqwest::{Client, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::store::Store;

pub struct Telegram {
    client: Client,
    endpoint: Url,
    bot: i64,
    chat: i64,
    home: bool,
}

#[derive(Deserialize)]
struct Answer<T> {
    ok: bool,
    result: Option<T>,
}

#[derive(Deserialize)]
struct Update {
    update_id: i64,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    message_id: i64,
    chat: Chat,
    from: Option<Sender>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Sender {
    id: i64,
    is_bot: bool,
}

impl Telegram {
    pub fn from_env() -> Result<Option<Self>> {
        let Some(token) = std::env::var_os("OCTOPUS_TELEGRAM_BOT_TOKEN") else {
            return Ok(None);
        };
        let token = token.to_str().context("Invalid Telegram bot token")?;
        let (bot, secret) = token
            .split_once(':')
            .context("Invalid Telegram bot token")?;
        let bot = bot
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .context("Invalid Telegram bot ID")?;
        ensure!(
            !secret.is_empty()
                && secret
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "Invalid Telegram bot token"
        );
        let chat = std::env::var("OCTOPUS_TELEGRAM_CHAT_ID")
            .context("Set OCTOPUS_TELEGRAM_CHAT_ID")?
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .context("OCTOPUS_TELEGRAM_CHAT_ID must be a positive private chat ID")?;
        let mode = std::env::var("OCTOPUS_TELEGRAM_MODE").unwrap_or_else(|_| "separate".into());
        ensure!(
            matches!(mode.as_str(), "home" | "separate"),
            "OCTOPUS_TELEGRAM_MODE must be home or separate"
        );
        Ok(Some(Self {
            client: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(35))
                .build()?,
            endpoint: Url::parse(&format!("https://api.telegram.org/bot{token}/"))
                .map_err(|_| anyhow::anyhow!("Invalid Telegram endpoint"))?,
            bot,
            chat,
            home: mode == "home",
        }))
    }

    pub fn application(&self) -> Application {
        let detail = if self.home {
            "Shared Home conversation"
        } else {
            "Separate Telegram conversation"
        };
        Application {
            name: "Telegram".into(),
            detail: detail.into(),
        }
    }

    fn conversation(&self) -> String {
        if self.home {
            return "home".into();
        }
        let hash = Sha256::digest(format!("octopus:telegram:{}:{}", self.bot, self.chat));
        Uuid::from_bytes(hash[..16].try_into().expect("SHA-256 prefix")).to_string()
    }

    pub async fn run(self, store: Arc<Store>, queued: Arc<Notify>) {
        let conversation = self.conversation();
        loop {
            if let Err(error) = self.poll(&store, &queued, &conversation).await {
                eprintln!("Telegram: {error:#}");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }

    async fn poll(&self, store: &Store, queued: &Notify, conversation: &str) -> Result<()> {
        let (offset, part) = store.telegram_cursor(self.bot)?;
        let updates: Vec<Update> = self
            .api(
                "getUpdates",
                json!({
                    "offset": offset, "timeout": 25, "limit": 20, "allowed_updates": ["message"]
                }),
            )
            .await?;
        if updates.is_empty() && offset != 0 {
            // The positive offset has acknowledged the last batch. Future update IDs can reset.
            store.advance_telegram(self.bot, 0, 0)?;
        }
        for update in updates {
            let next_part = if offset == update.update_id { part } else { 0 };
            if let Some(message) = update.message.filter(|message| self.allowed(message)) {
                if let Some(text) = message.text.as_deref() {
                    if let Ok(text) = crate::text(text) {
                        let response = if text == "/start" || text == "/help" {
                            if self.home { "Send a message to continue your Octopus Home conversation." }
                            else { "Send a message to start or continue your Octopus Telegram conversation." }.into()
                        } else {
                            self.forward(store, queued, conversation, message.message_id, text)
                                .await?
                        };
                        for (index, chunk) in split_text(&response)
                            .into_iter()
                            .enumerate()
                            .skip(next_part as usize)
                        {
                            let _: Value = self.api("sendMessage", json!({
                                "chat_id": self.chat,
                                "text": chunk,
                                "reply_parameters": {"message_id":message.message_id, "allow_sending_without_reply":true}
                            })).await?;
                            store.advance_telegram(
                                self.bot,
                                update.update_id,
                                (index + 1) as u32,
                            )?;
                        }
                    }
                }
            }
            store.advance_telegram(self.bot, update.update_id + 1, 0)?;
        }
        Ok(())
    }

    fn allowed(&self, message: &Message) -> bool {
        message.chat.kind == "private"
            && message.chat.id == self.chat
            && message
                .from
                .as_ref()
                .is_some_and(|sender| !sender.is_bot && sender.id == self.chat)
    }

    async fn forward(
        &self,
        store: &Store,
        queued: &Notify,
        conversation: &str,
        update: i64,
        text: String,
    ) -> Result<String> {
        if !self.home {
            store.ensure_telegram_chat(conversation)?;
        }
        let request = SendMessage {
            id: format!(
                "telegram:{}:{}:{conversation}:{update}",
                self.bot, self.chat
            ),
            text,
        };
        while store.try_send(conversation, &request)?.is_none() {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        queued.notify_one();
        loop {
            if let Some(reply) = store.turn_reply(conversation, &request.id)? {
                return Ok(reply);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn api<T: DeserializeOwned>(&self, method: &str, payload: Value) -> Result<T> {
        let url = self
            .endpoint
            .join(method)
            .context("Invalid Telegram API method")?;
        let mut reply = self
            .client
            .post(url)
            .json(&payload)
            .send()
            .await
            .map_err(|error| error.without_url())
            .context("Could not reach Telegram Bot API")?;
        ensure!(
            reply.status().is_success(),
            "Telegram {method} returned HTTP {}",
            reply.status()
        );
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|error| error.without_url())? {
            ensure!(
                body.len() + chunk.len() <= 2 * 1024 * 1024,
                "Telegram response exceeds size limit"
            );
            body.extend_from_slice(&chunk);
        }
        let answer: Answer<T> =
            serde_json::from_slice(&body).context("Invalid Telegram API response")?;
        ensure!(answer.ok, "Telegram rejected {method}");
        answer.result.context("Telegram response has no result")
    }
}

fn split_text(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut units = 0;
    for (index, character) in text.char_indices() {
        units += character.len_utf16();
        if units > 4096 {
            parts.push(&text[start..index]);
            start = index;
            units = character.len_utf16();
        }
    }
    if start < text.len() {
        parts.push(&text[start..]);
    }
    parts
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::post};
    use octopus_protocol::{ProviderKind, Role};

    use super::*;

    #[tokio::test]
    async fn telegram_home_retries_delivery_without_repeating_the_turn() {
        let data = tempfile::tempdir().unwrap();
        let store = Arc::new(
            Store::open(&data.path().join("state.sqlite3"), "", ProviderKind::Ollama).unwrap(),
        );
        let queued = Arc::new(Notify::new());
        let sent = Arc::new(Mutex::new(Vec::<String>::new()));
        let attempts = Arc::new(Mutex::new(0));
        let bot = Router::new()
            .route("/bot1:fixture/getUpdates", post(|Json(input): Json<Value>| async move {
                let message = |id, kind, sender, label| json!({
                    "update_id": id, "message": {"message_id": id,
                        "chat": {"id": 42, "type": kind}, "from": {"id": sender, "is_bot": false}, "text": label}
                });
                let updates: Vec<Value> = [message(10, "group", 42, "group"), message(11, "private", 73, "other"),
                    message(12, "private", 42, "home request")].into_iter()
                    .filter(|update| update["update_id"].as_i64().unwrap() >= input["offset"].as_i64().unwrap()).collect();
                Json(json!({"ok":true,"result":updates}))
            }))
            .route("/bot1:fixture/sendMessage", post({
                let sent = sent.clone();
                move |Json(body): Json<Value>| {
                    let (sent, attempts) = (sent.clone(), attempts.clone());
                    async move {
                        assert_eq!(body["chat_id"], 42);
                        assert_eq!(body["reply_parameters"]["message_id"], 12);
                        let mut attempts = attempts.lock().unwrap();
                        *attempts += 1;
                        if *attempts == 2 {
                            return StatusCode::BAD_GATEWAY.into_response();
                        }
                        let text = body["text"].as_str().unwrap();
                        assert!(text.encode_utf16().count() <= 4096);
                        sent.lock().unwrap().push(text.into());
                        Json(json!({"ok":true,"result":{}})).into_response()
                    }
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let connector = Telegram {
            client: Client::builder().no_proxy().build().unwrap(),
            endpoint: Url::parse(&format!(
                "http://{}/bot1:fixture/",
                listener.local_addr().unwrap()
            ))
            .unwrap(),
            bot: 1,
            chat: 42,
            home: true,
        };
        assert_eq!(connector.conversation(), "home");
        let server = tokio::spawn(async move { axum::serve(listener, bot).await.unwrap() });
        let reply = "🐙".repeat(3000);
        let worker = tokio::spawn({
            let (store, queued, reply) = (store.clone(), queued.clone(), reply.clone());
            async move {
                queued.notified().await;
                assert_eq!(store.claim().unwrap().unwrap().task.id, "home");
                store.finish("home", Ok(reply)).unwrap();
            }
        });
        assert!(connector.poll(&store, &queued, "home").await.is_err());
        assert_eq!(store.telegram_cursor(1).unwrap(), (12, 1));
        connector.poll(&store, &queued, "home").await.unwrap();
        assert_eq!(sent.lock().unwrap().concat(), reply);
        assert_eq!(store.telegram_cursor(1).unwrap(), (13, 0));
        assert_eq!(
            store
                .conversation("home")
                .unwrap()
                .unwrap()
                .messages
                .iter()
                .filter(|message| message.role == Role::User)
                .map(|message| message.text.as_str())
                .collect::<Vec<_>>(),
            ["home request"]
        );
        worker.await.unwrap();
        server.abort();
    }
}
