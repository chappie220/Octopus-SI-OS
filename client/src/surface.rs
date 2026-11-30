//! The two native hosts embed the same offline document and submit actions to App.
use crate::{App, Fields, Language};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn document() -> String {
    include_str!("../ui/index.html")
        .replace("/* SHELL */", include_str!("../ui/shell.css"))
        .replace("/* HOME */", include_str!("../ui/home.css"))
        .replace("/* WELCOME */", include_str!("../ui/welcome.css"))
        .replace("/* CLIENT */", include_str!("../ui/client.css"))
        .replace("<!-- ICONS -->", include_str!("../ui/icons.svg"))
        .replace("/* APPLICATION */", include_str!("../ui/client.js"))
        .replace("/* SCENE */", include_str!("../ui/scene.js"))
        .replace(
            "LOCK_IMAGE",
            &STANDARD.encode(include_bytes!("../assets/lock-field.png")),
        )
        .replace(
            "AMBIENT_IMAGE",
            &STANDARD.encode(include_bytes!("../assets/home-ambient.png")),
        )
}

#[derive(Deserialize)]
pub struct Command {
    pub action: String,
    #[serde(default)]
    pub fields: Fields,
}

/// Called on a host worker thread. Only one command is outstanding from the document.
pub fn respond(app: &mut App, command: Command, tag: &str) -> Value {
    app.set_language(Language::from_tag(tag));
    let action = command.action.as_str();
    let changed = match action {
        "ready" | "language" => true,
        _ => {
            let result = app.operation(action, command.fields);
            let fetched = app
                .take_request()
                .is_some_and(|request| app.finish(request.run()));
            fetched || result.frame.is_some() || action != "poll"
        }
    };
    json!({ "frame": changed.then(|| app.frame()), "locale": tag })
}
