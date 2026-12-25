//! The rules for plans and runs, shared by the window and by AI agents so they can't differ. Must not use Tauri.
use crate::agents;
use crate::approval::{Answer, Approvals, Question};
use crate::awake::Awake;
use crate::engine::plan::{is_local, prepare, Plan, Ready};
use crate::engine::runner::{self, Label, RunResult, TryStep};
use crate::mask::{mask, unmask};
use crate::practice;
use crate::settings::{Host, Settings};
use crate::store::JsonStore;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use time::format_description::well_known::Rfc3339;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub const PORT: u16 = 4718;
pub const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// Agents give up on slow calls, so none waits longer than this.
const LONGEST_WAIT: Duration = Duration::from_secs(25);
/// How long an agent can still ask about something that ended.
const KEEP_JOBS: Duration = Duration::from_secs(600);
/// How long agents have to leave the person alone after a "no".
pub const PAUSE: Duration = Duration::from_secs(5);
const KEEP_ACTIVITY: usize = 20;
const LIST: usize = 50;

/// Something the window should show.
#[derive(Debug, Clone)]
pub enum Event {
    Run(RunEvent),
    /// An agent saved a plan.
    Plan { plan: Box<Plan>, by: String },
    /// A question to show, or None when it is no longer open.
    Question(Option<Question>),
    /// Something on the Agents page changed.
    Agents,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RunEvent {
    /// An agent started a run.
    Started { by: String, plan: String, hosts: Vec<String> },
    Tick { result: Box<RunResult> },
    Done { result: Box<RunResult>, warning: Option<String> },
    Failed { message: String },
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum StartReply {
    Started,
    Problems { items: Vec<String> },
    /// Load would leave this computer: the person has to say yes to these sites first.
    Confirm { origins: Vec<String> },
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Tried {
    Done { steps: Vec<TryStep> },
    Problems { items: Vec<String> },
    /// An agent has changed the plan, so the person has to say yes to these sites first.
    Confirm { origins: Vec<String> },
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Saved {
    Saved { version: u64 },
    /// The stored plan is newer than the one being saved.
    Conflict,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Access {
    pub enabled: bool,
    /// Set while agents can connect.
    pub port: Option<u16>,
    pub error: Option<String>,
}

/// One line of "Recent activity". Never holds values from a plan.
#[derive(Debug, Clone, Serialize)]
pub struct Activity {
    #[serde(skip)]
    id: String,
    pub at: String,
    pub agent: String,
    pub action: String,
    pub plan: String,
    pub outcome: String,
}

pub struct Options {
    pub port: u16,
    pub answer_within: Duration,
    /// See PAUSE.
    pub pause: Duration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Run,
    Debug,
}

/// Something an agent started.
struct Job {
    kind: Kind,
    status: &'static str,
    detail: Option<String>,
    output: Option<Value>,
    since: Instant,
}

impl Job {
    fn open(&self) -> bool {
        matches!(self.status, "running" | "waiting_for_approval")
    }
}

struct Running {
    id: String,
    by_agent: bool,
    stop: CancellationToken,
    live: Option<RunResult>,
}

pub struct Service {
    plans: JsonStore,
    runs: JsonStore,
    /// Small copies of the runs, so the history opens fast.
    summaries: JsonStore,
    settings: Settings,
    /// Held while a plan is compared and written.
    saving: Mutex<()>,
    running: Mutex<Option<Running>>,
    /// The debug run an agent started. One at a time, or many could add up to real load.
    debugging: Mutex<Option<(String, CancellationToken)>>,
    /// Hosts the person agreed to for debug runs of plans an agent changed, as (plan, host), until the app closes.
    agreed: Mutex<HashSet<(String, String)>>,
    practice: tokio::sync::Mutex<Option<practice::Practice>>,
    approvals: Approvals,
    jobs: Mutex<HashMap<String, Job>>,
    /// Goes up whenever a job changes, to wake up waiting agents.
    pulse: watch::Sender<u64>,
    activity: Mutex<VecDeque<Activity>>,
    server: tokio::sync::Mutex<Option<agents::Server>>,
    access: Mutex<Access>,
    options: Options,
    emit: Box<dyn Fn(Event) + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

fn now() -> String {
    time::OffsetDateTime::now_utc().replace_nanosecond(0).ok().and_then(|t| t.format(&Rfc3339).ok()).unwrap_or_default()
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn list_problems(items: &[String]) -> String {
    format!("The plan has validation errors:\n- {}", items.join("\n- "))
}

/// Fills in what an agent may leave out, and gives every part its own id.
fn complete(plan: &mut Plan) {
    let mut used = HashSet::new();
    let mut fix = |id: &mut String| {
        let fine = (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        if !fine || !used.insert(id.clone()) {
            *id = new_id();
            used.insert(id.clone());
        }
    };
    plan.load.timeout_ms.get_or_insert(10_000.0);
    plan.load.ramp_up_sec.get_or_insert(0.0);
    for (j, journey) in plan.journeys.iter_mut().enumerate() {
        fix(&mut journey.id);
        journey.weight.get_or_insert(1.0);
        if journey.name.trim().is_empty() {
            journey.name = format!("Scenario {}", j + 1);
        }
        for (s, step) in journey.steps.iter_mut().enumerate() {
            fix(&mut step.id);
            step.think_ms.get_or_insert(0.0);
            if step.method.trim().is_empty() {
                step.method = "GET".into();
            }
            if step.name.trim().is_empty() {
                step.name = format!("Request {}", s + 1);
            }
        }
    }
}

impl Service {
    pub fn open(data: &Path, options: Options, emit: impl Fn(Event) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Service {
            plans: JsonStore::new(data.join("plans")),
            runs: JsonStore::new(data.join("runs")),
            summaries: JsonStore::new(data.join("run-summaries")),
            settings: Settings::open(data),
            saving: Mutex::new(()),
            running: Mutex::new(None),
            debugging: Mutex::new(None),
            agreed: Mutex::new(HashSet::new()),
            practice: tokio::sync::Mutex::new(None),
            approvals: Approvals::new(options.pause),
            jobs: Mutex::new(HashMap::new()),
            pulse: watch::Sender::new(0),
            activity: Mutex::new(VecDeque::new()),
            server: tokio::sync::Mutex::new(None),
            access: Mutex::new(Access::default()),
            options,
            emit: Box::new(emit),
        })
    }

    // --- Plans ---
    pub fn plans(&self) -> Result<Vec<Value>, String> {
        self.plans.list()
    }

    pub fn plan(&self, id: &str) -> Result<Plan, String> {
        // Some disks treat "A" and "a" as the same file name.
        self.find_plan(id)?.filter(|plan| plan.id == id).ok_or_else(|| format!("No plan with the id \"{id}\""))
    }

    fn find_plan(&self, id: &str) -> Result<Option<Plan>, String> {
        let Some(saved) = self.plans.find(id)? else { return Ok(None) };
        serde_json::from_value(saved).map(Some).map_err(|e| format!("The saved plan is damaged: {e}"))
    }

    /// Saves unless the stored plan has changed since this copy was read.
    pub fn save_plan(&self, mut plan: Plan) -> Result<Saved, String> {
        let _saving = lock(&self.saving);
        let stored = self.find_plan(&plan.id)?.map(|p| p.version);
        if stored.is_some_and(|version| version != plan.version) {
            return Ok(Saved::Conflict);
        }
        plan.version = stored.unwrap_or(0) + 1;
        self.plans.save(&plan.id, &plan)?;
        Ok(Saved::Saved { version: plan.version })
    }

    pub fn delete_plan(&self, id: &str) -> Result<(), String> {
        let _saving = lock(&self.saving);
        self.plans.delete(id)
    }

    // --- Runs ---
    pub fn runs(&self) -> Result<Vec<Value>, String> {
        self.summaries.list()
    }

    pub fn run(&self, id: &str) -> Result<Value, String> {
        self.runs.get(id)
    }

    pub fn delete_run(&self, id: &str) -> Result<(), String> {
        self.summaries.delete(id)?;
        self.runs.delete(id)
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

    /// Starts the built-in practice site the first time a test needs it.
    async fn open_practice(&self, origins: &BTreeSet<String>) -> Result<(), String> {
        let mut site = self.practice.lock().await;
        if site.is_none() && origins.contains(&format!("http://localhost:{}", practice::PORT)) {
            *site = Some(practice::start(practice::PORT).await.map_err(|e| format!("The sample server could not start: {e}"))?);
        }
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        lock(&self.running).is_some()
    }

    pub fn stop(&self) {
        if let Some(running) = lock(&self.running).as_ref() {
            running.stop.cancel();
        }
    }

    /// The plan the person is looking at, or what to tell them when an agent has just changed it.
    fn seen_plan(&self, id: &str, version: u64) -> Result<Ready, Vec<String>> {
        let plan = self.plan(id).map_err(|e| vec![e])?;
        if plan.version != version {
            return Err(vec!["The plan has just changed. Check it, then try again".into()]);
        }
        prepare(plan)
    }

    /// Sends every request once, for the person using the window. It asks only when an agent has changed the plan,
    /// because a saved secret could now go to a host the person hasn't noticed.
    pub async fn try_plan(&self, id: &str, version: u64, confirmed: &[String]) -> Result<Tried, String> {
        match self.seen_plan(id, version) {
            Err(items) => Ok(Tried::Problems { items }),
            Ok(ready) => {
                if ready.plan.changed_by_agent {
                    let place = |origin: &String| (id.to_string(), origin.clone());
                    let mut agreed = lock(&self.agreed);
                    agreed.extend(confirmed.iter().map(place));
                    let origins: Vec<String> = ready.origins.iter().filter(|o| !is_local(o) && !agreed.contains(&place(o))).cloned().collect();
                    if !origins.is_empty() {
                        return Ok(Tried::Confirm { origins });
                    }
                }
                self.open_practice(&ready.origins).await?;
                Ok(Tried::Done { steps: runner::try_once(ready, &CancellationToken::new()).await? })
            }
        }
    }

    /// Starts a run for the person using the window. `confirmed` lists the sites they agreed to send load to.
    pub async fn start(self: &Arc<Self>, id: &str, version: u64, confirmed: &[String]) -> Result<StartReply, String> {
        let ready = match self.seen_plan(id, version) {
            Ok(ready) => ready,
            Err(items) => return Ok(StartReply::Problems { items }),
        };
        let remote: Vec<String> = ready.origins.iter().filter(|o| !is_local(o)).cloned().collect();
        if remote.iter().any(|origin| !confirmed.contains(origin)) {
            return Ok(StartReply::Confirm { origins: remote });
        }
        match self.launch(ready, Label { id: new_id(), agent: None }).await? {
            true => Ok(StartReply::Started),
            false => Ok(StartReply::Problems { items: vec!["A run is already in progress".into()] }),
        }
    }

    /// Starts sending load. The caller has made sure every site is allowed. False when a run is in progress.
    async fn launch(self: &Arc<Self>, ready: Ready, label: Label) -> Result<bool, String> {
        self.open_practice(&ready.origins).await?;
        let stop = CancellationToken::new();
        {
            let mut running = lock(&self.running);
            if running.is_some() {
                return Ok(false);
            }
            *running = Some(Running { id: label.id.clone(), by_agent: label.agent.is_some(), stop: stop.clone(), live: None });
        }
        if let Some(by) = &label.agent {
            let hosts = ready.origins.iter().cloned().collect();
            (self.emit)(Event::Run(RunEvent::Started { by: by.clone(), plan: ready.plan.name.clone(), hosts }));
        }
        let app = self.clone();
        tokio::spawn(async move {
            let awake = Awake::start();
            let live = |result: RunResult| {
                if let Some(running) = lock(&app.running).as_mut() {
                    running.live = Some(result.clone());
                }
                (app.emit)(Event::Run(RunEvent::Tick { result: Box::new(result) }));
            };
            let outcome = runner::run(label.clone(), ready, stop, Duration::from_secs(1), live).await;
            drop(awake);
            let event = match outcome {
                Ok(result) => {
                    let warning = app.save_run(&result).err();
                    RunEvent::Done { result: Box::new(result), warning }
                }
                Err(message) => RunEvent::Failed { message },
            };
            {
                // Sent while the place is still held, so the next run's first event can't overtake it.
                let mut running = lock(&app.running);
                (app.emit)(Event::Run(event.clone()));
                *running = None;
            }
            match event {
                RunEvent::Done { result, warning } => {
                    let mut output = serde_json::to_value(&result).ok();
                    if let (Some(output), Some(warning)) = (&mut output, warning) {
                        output["warning"] = json!(format!("This run could not be saved: {warning}"));
                    }
                    app.finish(&label.id, "done", None, output, outcome_of(&result));
                }
                RunEvent::Failed { message } => app.finish(&label.id, "failed", Some(message), None, "Failed"),
                RunEvent::Started { .. } | RunEvent::Tick { .. } => {}
            }
        });
        Ok(true)
    }

    // --- Agent access ---
    /// Called when the app opens: listens again if access was left on.
    pub async fn resume_access(self: &Arc<Self>) {
        self.listen(self.settings.enabled()).await;
    }

    /// Switching off also stops what agents started, and works even when the choice can't be saved.
    pub async fn set_access(self: &Arc<Self>, on: bool) -> Result<(), String> {
        if on {
            self.settings.enable(true)?;
            self.listen(true).await;
            return Ok(());
        }
        self.listen(false).await;
        if let Some((_, stop)) = lock(&self.debugging).as_ref() {
            stop.cancel();
        }
        if let Some(running) = lock(&self.running).as_ref().filter(|r| r.by_agent) {
            running.stop.cancel();
        }
        self.settings.enable(false).map_err(|e| format!("Agent access is off for now, but would be on again after a restart. {e}"))
    }

    /// Makes the old key useless at once, also for connections that are open.
    pub async fn new_key(self: &Arc<Self>) -> Result<(), String> {
        self.settings.new_key()?;
        self.listen(self.settings.enabled()).await;
        Ok(())
    }

    /// Closes the server and every connection, then opens it again if access is on.
    async fn listen(self: &Arc<Self>, enabled: bool) {
        let mut server = self.server.lock().await;
        if let Some(old) = server.take() {
            old.close().await;
        }
        self.withdraw();
        let mut access = Access { enabled, ..Access::default() };
        if enabled {
            match agents::serve(self.clone(), self.options.port).await {
                Ok(open) => {
                    access.port = Some(open.port);
                    *server = Some(open);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                    access.error = Some(format!("Port {} is in use by another program. Close it, then switch agent access off and on.", self.options.port));
                }
                Err(e) => access.error = Some(format!("Could not listen on port {}: {e}", self.options.port)),
            }
        }
        *lock(&self.access) = access;
        (self.emit)(Event::Agents);
    }

    pub fn access(&self) -> Access {
        lock(&self.access).clone()
    }

    pub fn key(&self) -> String {
        self.settings.key()
    }

    pub fn hosts(&self) -> Vec<Host> {
        self.settings.hosts()
    }

    pub fn forget_host(&self, origin: &str) -> Result<(), String> {
        self.settings.forget(origin)?;
        (self.emit)(Event::Agents);
        Ok(())
    }

    pub fn activity(&self) -> Vec<Activity> {
        lock(&self.activity).iter().cloned().collect()
    }

    fn log(&self, id: &str, agent: &str, action: impl Into<String>, plan: &str, outcome: impl Into<String>) {
        {
            let mut activity = lock(&self.activity);
            activity.push_front(Activity { id: id.into(), at: now(), agent: agent.into(), action: action.into(), plan: plan.into(), outcome: outcome.into() });
            activity.truncate(KEEP_ACTIVITY);
        }
        (self.emit)(Event::Agents);
    }

    // --- Approval ---
    pub fn question(&self) -> Option<Question> {
        self.approvals.current()
    }

    /// The person's answer. False when the question is no longer open.
    pub fn answer(&self, id: &str, answer: Answer) -> bool {
        self.approvals.answer(id, answer)
    }

    fn withdraw(&self) {
        if let Some(question) = self.approvals.current() {
            self.approvals.answer(&question.id, Answer::Withdrawn);
        }
    }

    // --- What agents can do ---
    fn woke(&self) {
        self.pulse.send_modify(|n| *n += 1);
    }

    /// Records how a job ended. Runs a person started are not jobs, and are left out.
    fn finish(&self, id: &str, status: &'static str, detail: Option<String>, output: Option<Value>, outcome: &str) {
        if let Some(job) = lock(&self.jobs).get_mut(id) {
            job.status = status;
            job.detail = detail;
            job.output = output;
            job.since = Instant::now();
        }
        if let Some(line) = lock(&self.activity).iter_mut().find(|line| line.id == id) {
            line.outcome = outcome.into();
        }
        self.woke();
        (self.emit)(Event::Agents);
    }

    pub fn agent_plans(&self) -> Result<Value, String> {
        let mut plans: Vec<Plan> = self.plans.list()?.into_iter().filter_map(|p| serde_json::from_value(p).ok()).collect();
        plans.sort_by_key(|p| p.name.to_lowercase());
        let rows: Vec<Value> = plans
            .iter()
            .map(|p| json!({ "id": p.id, "version": p.version, "name": p.name, "load": p.load, "scenarios": p.journeys.len(), "requests": p.journeys.iter().map(|j| j.steps.len()).sum::<usize>() }))
            .collect();
        Ok(json!({ "plans": rows }))
    }

    pub fn agent_plan(&self, id: &str) -> Result<Value, String> {
        serde_json::to_value(mask(self.plan(id)?)).map_err(|e| e.to_string())
    }

    pub fn agent_save(&self, agent: &str, mut plan: Plan) -> Result<Value, String> {
        let is_new = plan.id.is_empty();
        let stored = if is_new { Plan::default() } else { self.plan(&plan.id)? };
        unmask(&mut plan, &stored)?;
        if is_new {
            plan.id = new_id();
            plan.version = 0;
        }
        complete(&mut plan);
        plan.changed_by_agent = true;
        let Saved::Saved { version } = self.save_plan(plan.clone())? else {
            return Err("The plan has changed since you read it. Call get_plan again and make your change to that copy.".into());
        };
        plan.version = version;
        let reply = json!({ "id": plan.id, "version": version, "problems": prepare(plan.clone()).err().unwrap_or_default() });
        (self.emit)(Event::Plan { plan: Box::new(plan.clone()), by: agent.into() });
        self.log("", agent, if is_new { "Created a plan" } else { "Changed a plan" }, &plan.name, "Saved");
        Ok(reply)
    }

    /// Starts a run or debug run, or asks the person first when it would reach a new host.
    /// What runs is the plan as it is now, whatever happens to it while the question is open.
    pub async fn agent_start(self: &Arc<Self>, agent: &str, plan_id: &str, kind: Kind) -> Result<Value, String> {
        let ready = prepare(self.plan(plan_id)?).map_err(|items| list_problems(&items))?;
        if kind == Kind::Run && self.is_running() {
            return Err("A run is already in progress. Wait for it to finish.".into());
        }
        if ready.journeys.iter().flat_map(|j| &j.steps).flat_map(|s| &s.headers).any(|h| h.key.trim().eq_ignore_ascii_case("host")) {
            return Err("Agents can't start a plan that sets a Host header, because it can name another site than the one the person approves.".into());
        }
        let id = new_id();
        let stop = CancellationToken::new();
        if kind == Kind::Debug && lock(&self.debugging).is_some() {
            return Err("A debug run is already in progress. Wait for it, or stop it with stop_run.".into());
        }
        let mut hosts: Vec<String> = ready.origins.iter().filter(|o| !is_local(o)).cloned().collect();
        hosts.sort_by_key(|o| self.settings.allows(o)); // new ones first, where they are seen
        let known: Vec<String> = hosts.iter().filter(|o| self.settings.allows(o)).cloned().collect();
        let ask = known.len() < hosts.len();
        let name = ready.plan.name.clone();
        let action = if kind == Kind::Run { "Started a run" } else { "Debug run" };
        let status = if ask { "waiting_for_approval" } else { "running" };
        let waiting = if !ask {
            None
        } else {
            let question = Question {
                id: id.clone(),
                agent: agent.into(),
                kind: if kind == Kind::Run { "run" } else { "debug" },
                plan: name.clone(),
                hosts: hosts.clone(),
                known,
                load: ready.plan.load.clone(),
                scenarios: ready.journeys.len(),
                requests: ready.journeys.iter().map(|j| j.steps.len()).sum(),
                seconds_left: self.options.answer_within.as_secs(),
            };
            Some(self.approvals.open(question, self.options.answer_within)?)
        };
        {
            let mut jobs = lock(&self.jobs);
            jobs.retain(|_, job| job.open() || job.since.elapsed() < KEEP_JOBS);
            jobs.insert(id.clone(), Job { kind, status, detail: None, output: None, since: Instant::now() });
        }
        let Some(answer) = waiting else {
            self.log(&id, agent, action, &name, "Running");
            self.begin(ready, &id, agent, kind, stop).await;
            return self.job(&id, kind);
        };
        self.log(&id, agent, format!("Asked for {}", hosts.join(", ")), &name, "Waiting for you");
        (self.emit)(Event::Question(self.approvals.current()));
        let (app, agent, job) = (self.clone(), agent.to_string(), id.clone());
        tokio::spawn(async move {
            let answer = app.approvals.wait(&job, answer, app.options.answer_within).await;
            (app.emit)(Event::Question(app.approvals.current()));
            let outcome = match answer {
                Answer::Once => "Allowed once",
                Answer::Always => match app.settings.allow(&hosts, &now()[..10]) {
                    Ok(()) => "Always allowed",
                    Err(_) => "Allowed once, could not be saved",
                },
                Answer::Refused => return app.finish(&job, "refused", Some("The person did not allow this host. Don't ask again unless they tell you to.".into()), None, "Not allowed"),
                Answer::Expired => return app.finish(&job, "expired", Some("Nobody answered in the OctoPancake window in time, so nothing was sent.".into()), None, "No answer"),
                Answer::Withdrawn => return app.finish(&job, "withdrawn", Some("The request was taken back, so nothing was sent.".into()), None, "Taken back"),
            };
            // The question keeps its own line, and the run gets a new one.
            if let Some(line) = lock(&app.activity).iter_mut().find(|line| line.id == job) {
                line.outcome = outcome.into();
                line.id.clear();
            }
            app.log(&job, &agent, action, &name, "Running");
            app.begin(ready, &job, &agent, kind, stop).await;
        });
        self.job(&id, kind)
    }

    async fn begin(self: &Arc<Self>, ready: Ready, id: &str, agent: &str, kind: Kind, stop: CancellationToken) {
        if let Some(job) = lock(&self.jobs).get_mut(id) {
            job.status = "running";
        }
        self.woke();
        if kind == Kind::Run {
            let refused = match self.launch(ready, Label { id: id.into(), agent: Some(agent.into()) }).await {
                Ok(true) => return,
                Ok(false) => "A run is already in progress. Wait for it to finish.".to_string(),
                Err(message) => message,
            };
            return self.finish(id, "failed", Some(refused), None, "Not started");
        }
        let free = {
            let mut debugging = lock(&self.debugging);
            let free = debugging.is_none();
            if free {
                *debugging = Some((id.into(), stop.clone()));
            }
            free
        };
        if !free {
            return self.finish(id, "failed", Some("A debug run is already in progress.".into()), None, "Not started");
        }
        let (app, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            let tried = match app.open_practice(&ready.origins).await {
                Ok(()) => runner::try_once(ready, &stop).await,
                Err(message) => Err(message),
            };
            *lock(&app.debugging) = None;
            match tried {
                Ok(_) if stop.is_cancelled() => app.finish(&id, "stopped", Some("The debug run was stopped.".into()), None, "Stopped"),
                Ok(steps) => {
                    let good = steps.iter().filter(|s| !s.skipped && s.error.is_none()).count();
                    let outcome = format!("{good} of {} OK", steps.len());
                    app.finish(&id, "done", None, Some(json!({ "id": id, "status": "done", "requests": steps })), &outcome);
                }
                Err(message) => app.finish(&id, "failed", Some(message), None, "Failed"),
            }
        });
    }

    /// What an agent is told about something it started.
    fn job(&self, id: &str, kind: Kind) -> Result<Value, String> {
        let tool = if kind == Kind::Run { "get_run" } else { "get_debug" };
        let mut jobs = lock(&self.jobs);
        jobs.retain(|_, job| job.open() || job.since.elapsed() < KEEP_JOBS);
        let job = jobs.get(id).filter(|j| j.kind == kind).ok_or_else(|| format!("Nothing with the id \"{id}\". Results of debug runs are kept for 10 minutes."))?;
        if let Some(output) = &job.output {
            return Ok(output.clone());
        }
        let mut reply = json!({ "id": id, "status": job.status });
        let message = match job.status {
            "waiting_for_approval" => Some(format!("The person has to allow this host in the OctoPancake window. Tell them, then call {tool} with this id and waitSeconds 25 until the status changes.")),
            "running" => Some(format!("Call {tool} with this id and waitSeconds 25 for the result.")),
            _ => job.detail.clone(),
        };
        reply["message"] = json!(message);
        Ok(reply)
    }

    /// Waits up to `wait` for the job to move on, so agents don't have to ask all the time.
    async fn settle(&self, id: &str, wait: Duration) {
        let mut pulse = self.pulse.subscribe();
        let status = || lock(&self.jobs).get(id).filter(|j| j.open()).map(|j| j.status);
        let Some(first) = status() else { return };
        let until = tokio::time::Instant::now() + wait.min(LONGEST_WAIT);
        while status() == Some(first) {
            if !matches!(tokio::time::timeout_at(until, pulse.changed()).await, Ok(Ok(()))) {
                return;
            }
        }
    }

    pub async fn agent_debug(&self, id: &str, wait: Duration) -> Result<Value, String> {
        self.settle(id, wait).await;
        self.job(id, Kind::Debug)
    }

    pub async fn agent_run(&self, id: &str, wait: Duration, series: bool) -> Result<Value, String> {
        self.settle(id, wait).await;
        let live = lock(&self.running).as_ref().filter(|r| r.id == id).and_then(|r| r.live.clone());
        let done = lock(&self.jobs).get(id).is_some_and(|j| j.output.is_some());
        let mut result = match live {
            Some(live) if !done => serde_json::to_value(live).map_err(|e| e.to_string())?,
            _ => match self.job(id, Kind::Run) {
                Ok(job) => job,
                Err(_) => self.runs.find(id)?.ok_or_else(|| format!("No run with the id \"{id}\""))?,
            },
        };
        if let Some(fields) = result.as_object_mut().filter(|_| !series) {
            fields.remove("series");
        }
        Ok(result)
    }

    pub fn agent_runs(&self, plan_id: Option<&str>) -> Result<Value, String> {
        let mut runs = self.summaries.list()?;
        runs.retain(|r| plan_id.is_none_or(|id| r["planId"] == id));
        runs.sort_by(|a, b| b["startedAt"].as_str().cmp(&a["startedAt"].as_str()));
        runs.truncate(LIST);
        Ok(json!({ "runs": runs }))
    }

    /// Stops a run an agent started, or takes back its question.
    pub fn agent_stop(&self, id: &str) -> Result<Value, String> {
        if self.approvals.answer(id, Answer::Withdrawn) {
            return Ok(json!({ "id": id, "status": "withdrawn" }));
        }
        if let Some((_, stop)) = lock(&self.debugging).as_ref().filter(|(debug, _)| debug == id) {
            stop.cancel();
            return Ok(json!({ "id": id, "status": "stopping" }));
        }
        match lock(&self.running).as_ref() {
            Some(running) if running.id == id && running.by_agent => {
                running.stop.cancel();
                Ok(json!({ "id": id, "status": "stopping" }))
            }
            _ => Err("No agent run with that id is in progress. Runs a person started can only be stopped in the app.".into()),
        }
    }
}

fn outcome_of(result: &RunResult) -> &'static str {
    match (result.status, result.verdict) {
        ("stopped", _) => "Stopped",
        (_, "pass") => "PASS",
        (_, "fail") => "FAIL",
        _ => "Done",
    }
}
