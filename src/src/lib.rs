pub mod agents;
pub mod approval;
mod awake;
pub mod engine;
mod home;
pub mod mask;
pub mod practice;
pub mod service;
pub mod settings;
pub mod store;

use approval::{Answer, Question};
use engine::plan::Plan;
use serde::Serialize;
use serde_json::Value;
use service::{Access, Activity, Event, Options, Saved, Service, StartReply, Tried};
use settings::Host;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, UserAttentionType};
use tauri_plugin_dialog::DialogExt;

type App<'a> = State<'a, Arc<Service>>;

#[tauri::command(async)]
fn list_plans(app: App) -> Result<Vec<Value>, String> {
    app.plans()
}

#[tauri::command(async)]
fn save_plan(app: App, plan: Plan) -> Result<Saved, String> {
    app.save_plan(plan)
}

#[tauri::command(async)]
fn delete_plan(app: App, id: String) -> Result<(), String> {
    app.delete_plan(&id)
}

#[tauri::command(async)]
fn list_runs(app: App) -> Result<Vec<Value>, String> {
    app.runs()
}

#[tauri::command(async)]
fn get_run(app: App, id: String) -> Result<Value, String> {
    app.run(&id)
}

#[tauri::command(async)]
fn delete_run(app: App, id: String) -> Result<(), String> {
    app.delete_run(&id)
}

#[tauri::command]
async fn try_plan(app: App<'_>, id: String, version: u64, confirmed: Vec<String>) -> Result<Tried, String> {
    app.try_plan(&id, version, &confirmed).await
}

/// `confirmed` lists the sites the person has agreed to send load to.
#[tauri::command]
async fn start_run(app: App<'_>, id: String, version: u64, confirmed: Vec<String>) -> Result<StartReply, String> {
    app.start(&id, version, &confirmed).await
}

#[tauri::command]
fn stop_run(app: App) {
    app.stop();
}

/// Everything the Agents page shows. The access key is not in it.
#[derive(Serialize)]
struct AgentState {
    access: Access,
    hosts: Vec<Host>,
    activity: Vec<Activity>,
    question: Option<Question>,
}

#[tauri::command(async)]
fn agent_state(app: App) -> AgentState {
    AgentState { access: app.access(), hosts: app.hosts(), activity: app.activity(), question: app.question() }
}

#[tauri::command]
async fn set_agent_access(app: App<'_>, on: bool) -> Result<(), String> {
    app.set_access(on).await
}

#[tauri::command]
async fn new_agent_key(app: App<'_>) -> Result<(), String> {
    app.new_key().await
}

#[tauri::command(async)]
fn forget_agent_host(app: App, origin: String) -> Result<(), String> {
    app.forget_host(&origin)
}

/// False when the question is no longer open.
#[tauri::command(async)]
fn answer_agent(app: App, id: String, answer: Answer) -> bool {
    app.answer(&id, answer)
}

/// Linux drops copied text when its owner goes away, so the clipboard stays open.
struct Clipboard(Mutex<Option<arboard::Clipboard>>);

/// Copies the setup with the access key. The key never reaches the window.
#[tauri::command(async)]
fn copy_agent_setup(app: App, clipboard: State<Clipboard>, client: String) -> Result<(), String> {
    let (key, port) = (app.key(), app.access().port.ok_or("Agent access is off")?);
    let text = setup(&client, &key, port)?;
    let mut clipboard = clipboard.0.lock().unwrap_or_else(|p| p.into_inner());
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new().map_err(|e| format!("Could not open the clipboard: {e}"))?);
    }
    clipboard.as_mut().ok_or("Could not open the clipboard")?.set_text(text).map_err(|e| format!("Could not copy: {e}"))
}

/// What to paste to connect an agent.
fn setup(client: &str, key: &str, port: u16) -> Result<String, String> {
    Ok(match client {
        "claude" => format!("claude mcp add --scope user --transport http octopancake http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {key}\""),
        "codex" => format!("[mcp_servers.octopancake]\nurl = \"http://127.0.0.1:{port}/mcp\"\nhttp_headers = {{ Authorization = \"Bearer {key}\" }}\n"),
        _ => return Err("Unknown agent".into()),
    })
}

/// Tells the window what happened, and asks for attention when a question is waiting behind other windows.
fn show(handle: &AppHandle, event: Event) {
    #[derive(Clone, Serialize)]
    struct Changed {
        plan: Box<Plan>,
        by: String,
    }
    let sent = match event {
        Event::Run(event) => handle.emit("run", event),
        Event::Plan { plan, by } => handle.emit("plan", Changed { plan, by }),
        Event::Agents => handle.emit("agents", ()),
        Event::Question(question) => {
            if let Some(window) = handle.get_webview_window("main").filter(|w| !w.is_focused().unwrap_or(false)) {
                let _ = window.request_user_attention(question.is_some().then_some(UserAttentionType::Critical));
            }
            handle.emit("question", question)
        }
    };
    if let Err(error) = sent {
        eprintln!("Could not update the window: {error}");
    }
}

/// Asks where to save, then writes the file. Returns its path, or None when cancelled.
#[tauri::command]
async fn export_file(handle: AppHandle, name: String, extension: String, content: String) -> Result<Option<String>, String> {
    let (send, receive) = tokio::sync::oneshot::channel();
    handle.dialog().file().set_file_name(format!("{name}.{extension}")).add_filter(extension.to_uppercase(), &[&extension]).save_file(
        move |path| {
            let _ = send.send(path);
        },
    );
    let Some(path) = receive.await.map_err(|_| "The save window closed unexpectedly")? else { return Ok(None) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| format!("Could not save the file: {e}"))?;
    Ok(Some(path.display().to_string()))
}

pub fn run() {
    // Apps opened from the macOS Finder may only open 256 connections by default.
    #[cfg(unix)]
    if let Err(error) = rlimit::increase_nofile_limit(8192) {
        eprintln!("Could not raise the connection limit: {error}");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data = match std::env::var_os("OCTOPANCAKE_HOME") {
                Some(folder) => folder.into(),
                None => {
                    let folder = app.path().data_dir()?;
                    // Version 0.3.0 used ".octopancake", and 0.2.0 the folder named after the app's identifier.
                    home::prepare(&folder.join("OctoPancake"), &[&folder.join(".octopancake"), &app.path().app_data_dir()?])
                }
            };
            let handle = app.handle().clone();
            let options = Options { port: service::PORT, answer_within: service::ANSWER_WITHIN, pause: service::PAUSE };
            let service = Service::open(&data, options, move |event| show(&handle, event));
            app.manage(service.clone());
            app.manage(Clipboard(Mutex::new(None)));
            tauri::async_runtime::spawn(async move { service.resume_access().await });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_plans, save_plan, delete_plan, list_runs, get_run, delete_run, try_plan, start_run, stop_run, export_file,
            agent_state, set_agent_access, new_agent_key, forget_agent_host, answer_agent, copy_agent_setup
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

#[cfg(test)]
mod tests {
    use super::setup;

    /// The page shows the same text with the key hidden, over several lines.
    #[test]
    fn the_copied_setup_matches_the_page() {
        let page = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/app.js")).unwrap();
        let tidy = |text: &str| text.replace("\\\\\\n  ", "").replace("\\n", "\n");
        for client in ["claude", "codex"] {
            let text = setup(client, "••••••••", 4718).unwrap().replace("4718", "PORT");
            assert!(tidy(&page).contains(text.trim_end()), "{client}: {text}");
        }
        assert!(setup("other", "k", 1).is_err());
    }
}
