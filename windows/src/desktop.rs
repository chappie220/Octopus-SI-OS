use octopus_client::{App, surface};
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

pub fn open() -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoopBuilder::<String>::with_user_event().build();
    let image = image::load_from_memory(include_bytes!("../assets/octopus-icon.png"))?.into_rgba8();
    let (width, height) = image.dimensions();
    let icon = tao::window::Icon::from_rgba(image.into_raw(), width, height)?;
    let window = WindowBuilder::new()
        .with_window_icon(Some(icon))
        .with_title("Octopus")
        .with_inner_size(LogicalSize::new(1260., 785.))
        .build(&events)?;
    let proxy = events.create_proxy();
    let (send, receive) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut app = App::default();
        let path = std::env::var_os("LOCALAPPDATA")
            .map(|root| PathBuf::from(root).join("Octopus/language"));
        let mut preference = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        for raw in receive {
            let Ok(data) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let value = data["value"].as_str().unwrap_or("");
            match data["action"].as_str() {
                Some("external") => {
                    if value.starts_with("https://") || value.starts_with("http://") {
                        let _ = webbrowser::open(value);
                    }
                    continue;
                }
                Some("clipboard") => {
                    if let Ok(mut clipboard) = arboard::Clipboard::new() {
                        let _ = clipboard.set_text(value.to_owned());
                    }
                    continue;
                }
                Some("language") if matches!(value, "system" | "en" | "zh-CN") => {
                    preference = value.to_owned();
                    if let Some(path) = &path {
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let _ = std::fs::write(path, value);
                    }
                }
                _ => {}
            }
            let Ok(command) = serde_json::from_value(data) else {
                continue;
            };
            let locale = match preference.trim() {
                "en" | "zh-CN" => preference.trim().to_owned(),
                _ => sys_locale::get_locale().unwrap_or_else(|| "en".into()),
            };
            let reply = surface::respond(&mut app, command, &locale);
            if proxy.send_event(reply.to_string()).is_err() {
                break;
            }
        }
    });
    let view = WebViewBuilder::new()
        .with_html(surface::document())
        .with_navigation_handler(|url| url == "about:blank")
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            let _ = send.send(request.body().clone());
        })
        .build(&window)?;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(json) => {
                let _ = view.evaluate_script(&format!("window.octopusReceive({json})"));
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
        let _ = &window;
    });
}
