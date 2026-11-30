#![forbid(unsafe_code)]

mod codex;
mod model;
mod sandbox;
mod store;
mod telegram;

use std::fs::{DirBuilder, File, OpenOptions};
use std::net::Ipv4Addr;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path as RoutePath, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use octopus_protocol::{
    API, ApiError, Application, CreateAgent, CreateProject, CreateTask, MESSAGE_BYTES, SendMessage,
    valid_token,
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::sync::{Notify, watch};

use model::Providers;
use sandbox::{IMAGE, Sandbox};
use store::Store;

#[derive(Clone)]
struct StateData {
    store: Arc<Store>,
    queued: Arc<Notify>,
    providers: Arc<Providers>,
    codex: Option<Arc<codex::Codex>>,
    applications: Vec<Application>,
    token_hash: [u8; 32],
}

#[tokio::main]
async fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None | Some("serve") => serve().await,
        Some("mcp") => codex::mcp(),
        Some("codex-hook") => codex::receive_hook(),
        Some("codex-hooks") => codex::hook_config(),
        Some("doctor") => {
            Sandbox::check().await?;
            println!("Rootless Podman with crun is ready. Sandbox image: {IMAGE}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("Octopus {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!(
                "octopus [serve | doctor | codex-hooks | codex-hook | mcp]\n\nSet OCTOPUS_TOKEN to a 64-character hexadecimal token.\nOCTOPUS_DATA selects the data directory. OCTOPUS_PORT defaults to 4180."
            );
            Ok(())
        }
        Some(command) => bail!("Unknown command {command:?}. Use octopus --help."),
    }
}

async fn serve() -> Result<()> {
    ensure!(
        !rustix::process::geteuid().is_root(),
        "Run Octopus as a regular Linux user"
    );
    let token = std::env::var("OCTOPUS_TOKEN").context("Set OCTOPUS_TOKEN")?;
    ensure!(
        valid_token(&token),
        "OCTOPUS_TOKEN must be 64 hexadecimal characters"
    );
    let token_hash = Sha256::digest(token.as_bytes()).into();
    drop(token);

    let data = data_path()?;
    let _lease = lock_data(&data)?;
    let default_model = std::env::var("OCTOPUS_MODEL").unwrap_or_default();
    let providers = Arc::new(Providers::from_env()?);
    let port: u16 = std::env::var("OCTOPUS_PORT")
        .unwrap_or_else(|_| "4180".into())
        .parse()
        .context("OCTOPUS_PORT must be a valid TCP port")?;

    let store = Arc::new(Store::open(
        &data.join("octopus.sqlite3"),
        &default_model,
        providers.default,
    )?);
    let sandbox = Sandbox::open(&data)?;
    let codex = codex::Codex::from_env(&data)?.map(Arc::new);
    let telegram = telegram::Telegram::from_env()?;
    let applications = codex
        .iter()
        .map(|connector| connector.application())
        .chain(telegram.iter().map(telegram::Telegram::application))
        .collect();
    if let Err(error) = sandbox.recover(&store).await {
        eprintln!("Sandbox recovery: {error:#}");
    }
    store.interrupt_running()?;
    let state = StateData {
        store,
        queued: Arc::new(Notify::new()),
        providers,
        codex,
        applications,
        token_hash,
    };
    let api = Router::new()
        .route("/overview", get(overview))
        .route("/projects", post(create_project))
        .route("/agents", post(create_agent))
        .route("/tasks", post(create_task))
        .route("/tasks/{id}", get(conversation))
        .route("/tasks/{id}/messages", post(send))
        .layer(DefaultBodyLimit::max(MESSAGE_BYTES * 6 + 4096))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    println!("Octopus listening at http://{}", listener.local_addr()?);
    let (stop, stopped) = watch::channel(false);
    let telegram =
        telegram.map(|bot| tokio::spawn(bot.run(state.store.clone(), state.queued.clone())));
    let worker = tokio::spawn(run_queue(state, sandbox, stopped));
    let mut worker = worker;
    let server =
        axum::serve(listener, Router::new().nest(API, api)).with_graceful_shutdown(async {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("SIGTERM handler");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        });
    tokio::select! {
        result = server => {
            let _ = stop.send(true);
            if let Some(telegram) = telegram {
                telegram.abort();
            }
            result?;
            worker.await??;
        }
        result = &mut worker => result??,
    }
    Ok(())
}

async fn run_queue(
    state: StateData,
    sandbox: Sandbox,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    loop {
        if *stop.borrow() {
            return Ok(());
        }
        if let Some(job) = state.store.claim()? {
            let result = tokio::select! {
                result = model::execute(&job, &state.providers, &sandbox, &state.store, state.codex.as_deref()) => result,
                _ = stop.changed() => {
                    if let Err(error) = sandbox.recover(&state.store).await {
                        eprintln!("Sandbox shutdown: {error:#}");
                    }
                    Err(anyhow::anyhow!("Octopus stopped during this turn"))
                }
            };
            state.store.finish(&job.task.id, result)?;
        } else {
            tokio::select! {
                _ = state.queued.notified() => {}
                _ = stop.changed() => return Ok(()),
            }
        }
    }
}

fn data_path() -> Result<PathBuf> {
    let path = std::env::var_os("OCTOPUS_DATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|root| PathBuf::from(root).join(".local/share/octopus"))
        })
        .context("Set OCTOPUS_DATA or HOME")?;
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path)?;
    let path = path.canonicalize()?;
    ensure!(
        path.metadata()?.permissions().mode() & 0o077 == 0,
        "Octopus data directory must be private to the service user (mode 0700)",
    );
    Ok(path)
}

fn lock_data(path: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.join("runtime.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .context("Another Octopus runtime owns this data directory")?;
    Ok(lock)
}

async fn authenticate(State(state): State<StateData>, request: Request, next: Next) -> Response {
    let valid = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| {
            valid_token(token)
                && bool::from(state.token_hash.ct_eq(Sha256::digest(token).as_slice()))
        });
    let mut response = if valid {
        next.run(request).await
    } else {
        error(StatusCode::UNAUTHORIZED, "Invalid connection token")
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn overview(State(state): State<StateData>) -> Response {
    let default = state.providers.default;
    let provider = state.providers.has(default).then(|| default.label().into());
    respond(
        state
            .store
            .overview(provider, state.providers.available(), IMAGE.into())
            .map(|mut overview| {
                overview.applications = state.applications;
                overview
            }),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

async fn create_project(
    State(state): State<StateData>,
    Json(input): Json<CreateProject>,
) -> Response {
    respond(
        name(&input.name).and_then(|name| state.store.create_project(name)),
        StatusCode::BAD_REQUEST,
    )
}

async fn create_agent(
    State(state): State<StateData>,
    Json(mut input): Json<CreateAgent>,
) -> Response {
    let result = (|| {
        input.name = name(&input.name)?;
        input.model = input.model.trim().to_owned();
        ensure!(input.model.len() <= 256, "Model name is too long");
        ensure!(
            input.instructions.len() <= 8192,
            "Agent instructions exceed 8 KiB"
        );
        let provider = input.provider.unwrap_or(state.providers.default);
        ensure!(
            input.provider.is_none() || state.providers.has(provider),
            "{} is not configured on the Linux host",
            provider.label(),
        );
        state.store.create_agent(input, provider)
    })();
    respond(result, StatusCode::BAD_REQUEST)
}

async fn create_task(
    State(state): State<StateData>,
    Json(mut input): Json<CreateTask>,
) -> Response {
    let result = (|| {
        ensure!(uuid(&input.id), "Task ID must be a UUID");
        ensure!(
            input.project_id == "home" || uuid(&input.project_id),
            "Invalid Project ID"
        );
        ensure!(
            input.agent_id == "octopus" || uuid(&input.agent_id),
            "Invalid Agent ID"
        );
        input.title = name(&input.title)?;
        input.text = text(&input.text)?;
        state.store.create_task(input)
    })();
    if result.is_ok() {
        state.queued.notify_one();
    }
    respond(result, StatusCode::BAD_REQUEST)
}

async fn conversation(
    State(state): State<StateData>,
    RoutePath(id): RoutePath<String>,
) -> Response {
    if !task_id(&id) {
        return error(StatusCode::NOT_FOUND, "Unknown conversation");
    }
    match state.store.conversation(&id) {
        Ok(Some(conversation)) => Json(conversation).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "Unknown conversation"),
        Err(cause) => {
            eprintln!("Conversation: {cause:#}");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not read conversation",
            )
        }
    }
}

async fn send(
    State(state): State<StateData>,
    RoutePath(id): RoutePath<String>,
    Json(mut input): Json<SendMessage>,
) -> Response {
    if !task_id(&id) {
        return error(StatusCode::NOT_FOUND, "Unknown conversation");
    }
    let result = (|| {
        ensure!(uuid(&input.id), "Message ID must be a UUID");
        input.text = text(&input.text)?;
        state.store.send(&id, input)
    })();
    if result.is_ok() {
        state.queued.notify_one();
    }
    respond(result, StatusCode::CONFLICT)
}

fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

fn task_id(value: &str) -> bool {
    value == "home" || uuid(value)
}

fn name(value: &str) -> Result<String> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.chars().count() <= 120,
        "Enter a name of up to 120 characters"
    );
    Ok(value.into())
}

fn text(value: &str) -> Result<String> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.len() <= MESSAGE_BYTES,
        "Enter a message of up to 32 KiB"
    );
    Ok(value.into())
}

fn respond<T: serde::Serialize>(result: Result<T>, status: StatusCode) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(cause) => {
            if status.is_server_error() || cause.downcast_ref::<rusqlite::Error>().is_some() {
                eprintln!("Database: {cause:#}");
                error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Could not access Octopus data",
                )
            } else {
                error(status, &cause.to_string())
            }
        }
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(ApiError {
            error: message.into(),
        }),
    )
        .into_response()
}
