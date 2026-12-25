pub mod engine;
pub mod practice;
pub mod store;

use engine::plan::{is_local, prepare, Plan};
use engine::runner::{self, RunResult, TryStep};
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use store::JsonStore;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio_util::sync::CancellationToken;

struct App {
    plans: JsonStore,
    runs: JsonStore,
    /// Small copies of the runs, so the history opens fast.
    summaries: JsonStore,
    running: Mutex<Option<CancellationToken>>,
    practice: tokio::sync::Mutex<Option<practice::Practice>>,
}

impl App {
    fn running(&self) -> std::sync::MutexGuard<'_, Option<CancellationToken>> {
        self.running.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save_run(&self, result: &RunResult) -> Result<(), String> {
        self.runs.save(&result.id, result)?;
        let mut small = serde_json::to_value(result).map_err(|e| e.to_string())?;
        if let Some(fields) = small.as_object_mut() {
            for large in ["series", "steps", "statusCodes", "errors"] {
                fields.remove(large);
            }
        }
        self.summaries.save(&result.id, &small)
    }

    fn plan(&self, id: &str) -> Result<Plan, String> {
        serde_json::from_value(self.plans.get(id)?).map_err(|e| format!("The saved plan is damaged: {e}"))
    }

    /// Starts the built-in practice site the first time a test needs it.
    async fn open_practice(&self, origins: &std::collections::BTreeSet<String>) -> Result<(), String> {
        let mut site = self.practice.lock().await;
        if site.is_none() && origins.contains(&format!("http://localhost:{}", practice::PORT)) {
            *site = Some(practice::start(practice::PORT).await.map_err(|e| format!("The sample server could not start: {e}"))?);
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum StartReply {
    Started,
    Problems { items: Vec<String> },
    /// Load would leave this computer: the person has to say yes to these sites first.
    Confirm { origins: Vec<String> },
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Tried {
    Done { steps: Vec<TryStep> },
    Problems { items: Vec<String> },
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum RunEvent {
    Tick { result: Box<RunResult> },
    Done { result: Box<RunResult>, warning: Option<String> },
    Failed { message: String },
}

#[tauri::command(async)]
fn list_plans(app: State<App>) -> Result<Vec<Value>, String> {
    app.plans.list()
}

#[tauri::command(async)]
fn save_plan(app: State<App>, plan: Plan) -> Result<(), String> {
    app.plans.save(&plan.id, &plan)
}

#[tauri::command(async)]
fn delete_plan(app: State<App>, id: String) -> Result<(), String> {
    app.plans.delete(&id)
}

#[tauri::command(async)]
fn list_runs(app: State<App>) -> Result<Vec<Value>, String> {
    app.summaries.list()
}

#[tauri::command(async)]
fn get_run(app: State<App>, id: String) -> Result<Value, String> {
    app.runs.get(&id)
}

#[tauri::command(async)]
fn delete_run(app: State<App>, id: String) -> Result<(), String> {
    app.summaries.delete(&id)?;
    app.runs.delete(&id)
}

#[tauri::command]
async fn try_plan(app: State<'_, App>, id: String) -> Result<Tried, String> {
    match prepare(app.plan(&id)?) {
        Err(items) => Ok(Tried::Problems { items }),
        Ok(ready) => {
            app.open_practice(&ready.origins).await?;
            Ok(Tried::Done { steps: runner::try_once(ready).await? })
        }
    }
}

/// `confirmed` lists the sites the person has agreed to send load to.
#[tauri::command]
async fn start_run(handle: AppHandle, app: State<'_, App>, id: String, confirmed: Vec<String>) -> Result<StartReply, String> {
    let ready = match prepare(app.plan(&id)?) {
        Ok(ready) => ready,
        Err(items) => return Ok(StartReply::Problems { items }),
    };
    let remote: Vec<String> = ready.origins.iter().filter(|o| !is_local(o)).cloned().collect();
    if remote.iter().any(|origin| !confirmed.contains(origin)) {
        return Ok(StartReply::Confirm { origins: remote });
    }
    app.open_practice(&ready.origins).await?;
    let stop = CancellationToken::new();
    {
        let mut running = app.running();
        if running.is_some() {
            return Ok(StartReply::Problems { items: vec!["A run is already in progress".into()] });
        }
        *running = Some(stop.clone());
    }
    tauri::async_runtime::spawn(async move {
        let awake = awake::Awake::start();
        let live = |result| {
            let _ = handle.emit("run", RunEvent::Tick { result: Box::new(result) });
        };
        let outcome = runner::run(ready, stop, Duration::from_secs(1), live).await;
        drop(awake);
        let app = handle.state::<App>();
        let event = match outcome {
            Ok(result) => {
                let warning = app.save_run(&result).err();
                RunEvent::Done { result: Box::new(result), warning }
            }
            Err(message) => RunEvent::Failed { message },
        };
        *app.running() = None;
        let _ = handle.emit("run", event);
    });
    Ok(StartReply::Started)
}

#[tauri::command]
fn stop_run(app: State<App>) {
    if let Some(stop) = app.running().as_ref() {
        stop.cancel();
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

/// Keeps macOS from sleeping or slowing the app down while a test runs.
mod awake {
    #[cfg(target_os = "macos")]
    mod mac {
        use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

        pub struct Awake(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>>);

        // SAFETY: the token is only handed back to NSProcessInfo, whose activity calls work from any thread.
        unsafe impl Send for Awake {}

        impl Awake {
            pub fn start() -> Self {
                let reason = NSString::from_str("Running a load test");
                Awake(NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated, &reason))
            }
        }

        impl Drop for Awake {
            fn drop(&mut self) {
                // SAFETY: the token came from beginActivityWithOptions_reason and is ended once.
                unsafe { NSProcessInfo::processInfo().endActivity(&self.0) }
            }
        }
    }
    #[cfg(target_os = "macos")]
    pub use mac::Awake;

    #[cfg(not(target_os = "macos"))]
    pub struct Awake;
    #[cfg(not(target_os = "macos"))]
    impl Awake {
        pub fn start() -> Self {
            Awake
        }
    }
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
            let data = app.path().app_data_dir()?;
            app.manage(App {
                plans: JsonStore::new(data.join("plans")),
                runs: JsonStore::new(data.join("runs")),
                summaries: JsonStore::new(data.join("run-summaries")),
                running: Mutex::new(None),
                practice: tokio::sync::Mutex::new(None),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_plans, save_plan, delete_plan, list_runs, get_run, delete_run, try_plan, start_run, stop_run, export_file
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
