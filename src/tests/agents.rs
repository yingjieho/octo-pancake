//! A real MCP client talks to the real agent server, and load only ever goes to the sample server on this computer.
use octo_pancake::approval::Answer;
use octo_pancake::practice::{self, Practice};
use octo_pancake::service::{Event, Kind, Options, Saved, Service, StartReply, Tried};
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{atomic::Ordering, Arc, Mutex};
use std::time::Duration;

type Client = RunningService<RoleClient, ClientConfig>;

struct Desk {
    app: Arc<Service>,
    events: Arc<Mutex<Vec<Event>>>,
    site: Practice,
    data: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

async fn desk_with(answer_within: Duration) -> Desk {
    let data = std::env::temp_dir().join(format!("octo-{}", uuid::Uuid::new_v4()));
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let app = Service::open(&data, Options { port: 0, answer_within, pause: Duration::ZERO }, move |event| log.lock().unwrap().push(event));
    app.set_access(true).await.unwrap();
    Desk { app, events, site: practice::start(0).await.unwrap(), data }
}
async fn desk() -> Desk {
    desk_with(Duration::from_secs(20)).await
}

impl Desk {
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.app.access().port.unwrap())
    }
    async fn connect(&self, name: &str) -> Client {
        let config = StreamableHttpClientTransportConfig::with_uri(self.url()).auth_header(self.app.key()).custom_headers([(reqwest::header::USER_AGENT, format!("{name}/1.0 (cli)").parse().unwrap())].into());
        let me = ClientConfig::new(ClientCapabilities::default(), Implementation::new(name, "1"));
        me.serve(StreamableHttpClientTransport::from_config(config)).await.unwrap()
    }
    /// Counts as another host, but the connection stays on this computer.
    fn far(&self) -> String {
        format!("http://0.0.0.0:{}", self.site.port)
    }
    fn near(&self) -> String {
        format!("http://localhost:{}", self.site.port)
    }
    fn reached(&self) -> usize {
        self.site.log.seen.lock().unwrap().len()
    }
    async fn question(&self) -> octo_pancake::approval::Question {
        for _ in 0..100 {
            if let Some(question) = self.app.question() {
                return question;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no question was asked");
    }
}

fn plan(base: &str) -> Value {
    json!({
        "name": "Orders",
        "journeys": [{ "name": "Main", "steps": [{ "name": "Products", "url": format!("{base}/products") }] }],
        "load": { "users": 2, "durationSec": 0.5 },
        "thresholds": { "errorRatePct": 1 },
    })
}

async fn raw(client: &Client, tool: &str, input: Value) -> (bool, String) {
    let call = CallToolRequestParams::new(tool.to_string()).with_arguments(input.as_object().unwrap().clone());
    let reply = client.call_tool(call).await.unwrap();
    (reply.is_error.unwrap_or(false), reply.content[0].as_text().unwrap().text.clone())
}
async fn call(client: &Client, tool: &str, input: Value) -> Value {
    let (failed, text) = raw(client, tool, input).await;
    assert!(!failed, "{tool}: {text}");
    serde_json::from_str(&text).unwrap()
}
async fn refused(client: &Client, tool: &str, input: Value) -> String {
    let (failed, text) = raw(client, tool, input).await;
    assert!(failed, "{tool} should be refused: {text}");
    text
}
async fn save(client: &Client, plan: Value) -> String {
    call(client, "save_plan", json!({ "plan": plan })).await["id"].as_str().unwrap().to_string()
}
/// Waits until a run or debug run is over.
async fn finish(client: &Client, tool: &str, id: &Value) -> Value {
    for _ in 0..20 {
        let now = call(client, tool, json!({ "id": id, "waitSeconds": 5 })).await;
        if !["running", "waiting_for_approval"].contains(&now["status"].as_str().unwrap()) {
            return now;
        }
    }
    panic!("it never finished");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_goes_from_a_new_plan_to_a_result() {
    let desk = desk().await;
    let agent = desk.connect("claude-code").await;
    let tools: Vec<String> = agent.list_all_tools().await.unwrap().iter().map(|t| t.name.to_string()).collect();
    for name in ["list_plans", "get_plan", "save_plan", "debug_plan", "get_debug", "start_run", "get_run", "stop_run", "list_runs"] {
        assert!(tools.contains(&name.to_string()), "{name} is missing");
    }
    assert_eq!(tools.len(), 9);

    let id = save(&agent, plan(&desk.near())).await;
    assert_eq!(call(&agent, "list_plans", json!({})).await["plans"][0]["id"], id.as_str());
    let debug = call(&agent, "debug_plan", json!({ "planId": id })).await;
    let debug = finish(&agent, "get_debug", &debug["id"]).await;
    assert_eq!((&debug["status"], &debug["requests"][0]["status"]), (&json!("done"), &json!(200)));

    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    assert_eq!(run["status"], "running");
    assert!(refused(&agent, "start_run", json!({ "planId": id })).await.contains("already in progress"));
    let result = finish(&agent, "get_run", &run["id"]).await;
    assert_eq!((&result["status"], &result["verdict"], &result["startedBy"]), (&json!("completed"), &json!("pass"), &json!("Claude Code")));
    assert!(result.get("series").is_none() && result["steps"][0]["p95"].is_number());
    let full = call(&agent, "get_run", json!({ "id": run["id"], "includeSeries": true })).await;
    assert!(full["series"].is_array());
    assert_eq!(call(&agent, "list_runs", json!({})).await["runs"][0]["id"], run["id"]);

    let events = desk.events.lock().unwrap();
    assert!(events.iter().any(|e| matches!(e, Event::Plan { by, .. } if by == "Claude Code")));
    assert!(!events.iter().any(|e| matches!(e, Event::Question(Some(_)))), "this machine never needs approval");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_host_waits_for_the_person() {
    let desk = desk().await;
    let agent = desk.connect("codex-mcp-client").await;
    let id = save(&agent, plan(&desk.far())).await;

    // Refused: nothing is sent.
    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    assert_eq!(run["status"], "waiting_for_approval");
    let question = desk.question().await;
    assert_eq!((question.agent.as_str(), question.kind, &question.hosts), ("Codex", "run", &vec![desk.far()]));
    assert!(refused(&agent, "start_run", json!({ "planId": id })).await.contains("already waiting"));
    assert!(!desk.app.answer("another", Answer::Once));
    assert!(desk.app.answer(&question.id, Answer::Refused));
    assert_eq!(finish(&agent, "get_run", &run["id"]).await["status"], "refused");
    assert_eq!(desk.reached(), 0);

    // Once: this run only. Changing the plan while the question is open doesn't change what runs.
    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    let question = desk.question().await;
    let mut changed = call(&agent, "get_plan", json!({ "id": id })).await;
    changed["journeys"][0]["steps"][0]["url"] = json!(format!("{}/swapped", desk.far()));
    save(&agent, changed).await;
    assert!(desk.app.answer(&question.id, Answer::Once));
    assert_eq!(finish(&agent, "get_run", &run["id"]).await["status"], "completed");
    assert!(desk.reached() > 0 && desk.site.log.seen.lock().unwrap().iter().all(|s| s.path == "/products"));

    // Always: a debug run asks too, and later runs don't.
    let debug = call(&agent, "debug_plan", json!({ "planId": id })).await;
    assert_eq!(debug["status"], "waiting_for_approval");
    let question = desk.question().await;
    assert_eq!(question.kind, "debug");
    desk.app.answer(&question.id, Answer::Always);
    assert_eq!(finish(&agent, "get_debug", &debug["id"]).await["status"], "done");
    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    assert_eq!(run["status"], "running");
    finish(&agent, "get_run", &run["id"]).await;

    // Taken off the list: asks again.
    desk.app.forget_host(&desk.far()).unwrap();
    assert_eq!(call(&agent, "start_run", json!({ "planId": id })).await["status"], "waiting_for_approval");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remembered_host_does_not_cover_another_port() {
    let desk = desk().await;
    let other = practice::start(0).await.unwrap();
    let agent = desk.connect("x").await;
    let id = save(&agent, plan(&desk.far())).await;
    call(&agent, "debug_plan", json!({ "planId": id })).await;
    desk.app.answer(&desk.question().await.id, Answer::Always);
    let id = save(&agent, plan(&format!("http://0.0.0.0:{}", other.port))).await;
    assert_eq!(call(&agent, "start_run", json!({ "planId": id })).await["status"], "waiting_for_approval");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_nobody_answers_means_no() {
    let desk = desk_with(Duration::from_millis(300)).await;
    let agent = desk.connect("x").await;
    let id = save(&agent, plan(&desk.far())).await;
    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    assert_eq!(finish(&agent, "get_run", &run["id"]).await["status"], "expired");
    assert!(desk.app.question().is_none());
    assert_eq!(desk.reached(), 0);
    assert!(matches!(desk.events.lock().unwrap().iter().rfind(|e| matches!(e, Event::Question(_))), Some(Event::Question(None))));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_and_switching_off_take_the_question_back() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let id = save(&agent, plan(&desk.far())).await;
    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    call(&agent, "stop_run", json!({ "id": run["id"] })).await;
    assert!(desk.app.question().is_none());
    assert_eq!(finish(&agent, "get_run", &run["id"]).await["status"], "withdrawn");

    call(&agent, "start_run", json!({ "planId": id })).await;
    let question = desk.question().await;
    let url = desk.url();
    desk.app.set_access(false).await.unwrap();
    assert!(desk.app.question().is_none() && !desk.app.answer(&question.id, Answer::Once));
    assert!(reqwest::Client::new().post(url).send().await.is_err(), "the port should be closed");
    assert_eq!(desk.reached(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_stops_its_own_run_and_not_the_persons() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let mut long = plan(&desk.near());
    long["load"]["durationSec"] = json!(30);
    let id = save(&agent, long).await;
    let run = call(&agent, "start_run", json!({ "planId": id })).await;
    call(&agent, "stop_run", json!({ "id": run["id"] })).await;
    let result = finish(&agent, "get_run", &run["id"]).await;
    assert_eq!((&result["status"], &result["verdict"]), (&json!("stopped"), &json!("unfinished")));

    let reply = desk.app.start(&id, 9, &[]).await.unwrap();
    assert!(matches!(reply, StartReply::Problems { items } if items[0].contains("just changed")), "only the version on screen may run");
    assert!(matches!(desk.app.start(&id, 1, &[]).await.unwrap(), StartReply::Started));
    assert!(refused(&agent, "start_run", json!({ "planId": id })).await.contains("already in progress"));
    refused(&agent, "stop_run", json!({ "id": run["id"] })).await;
    assert!(desk.app.is_running());
    desk.app.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_stay_hidden_and_survive_a_save() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let mut secret = plan(&desk.near());
    secret["variables"] = json!([{ "key": "api_key", "value": "k-123" }, { "key": "city", "value": "Oslo" }]);
    secret["journeys"][0]["steps"][0]["headers"] = json!([{ "key": "Authorization", "value": "Bearer s3cret" }, { "key": "X-Token", "value": "{{api_key}}" }]);
    let id = save(&agent, secret).await;

    let mut seen = call(&agent, "get_plan", json!({ "id": id })).await;
    assert!(!seen.to_string().contains("s3cret") && !seen.to_string().contains("k-123"));
    assert_eq!(seen["variables"][1]["value"], "Oslo");
    assert_eq!(seen["journeys"][0]["steps"][0]["headers"][1]["value"], "{{api_key}}", "a reference is not a secret");
    seen["name"] = json!("Renamed");
    save(&agent, seen.clone()).await;
    let stored = desk.app.plan(&id).unwrap();
    assert_eq!((stored.name.as_str(), stored.variables[0].value.as_str()), ("Renamed", "k-123"));
    assert_eq!(stored.journeys[0].steps[0].headers[0].value, "Bearer s3cret");

    // A hidden value can't be moved to a name that would show it.
    let mut moved = call(&agent, "get_plan", json!({ "id": id })).await;
    moved["variables"][0]["key"] = json!("city2");
    assert!(refused(&agent, "save_plan", json!({ "plan": moved })).await.contains("city2"));
    assert!(!desk.app.activity().iter().any(|a| format!("{a:?}").contains("s3cret")));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_copy_never_overwrites_a_newer_plan() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let id = save(&agent, plan(&desk.near())).await;
    let old = call(&agent, "get_plan", json!({ "id": id })).await;
    let mut mine = desk.app.plan(&id).unwrap();
    mine.name = "Typed by the person".into();
    assert!(matches!(desk.app.save_plan(mine.clone()).unwrap(), Saved::Saved { version: 2 }));
    assert!(refused(&agent, "save_plan", json!({ "plan": old })).await.contains("get_plan"));
    assert_eq!(desk.app.plan(&id).unwrap().name, "Typed by the person");
    assert!(matches!(desk.app.save_plan(mine).unwrap(), Saved::Conflict));
    assert!(refused(&agent, "save_plan", json!({ "plan": { "id": "nope", "name": "x" } })).await.contains("No plan"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plan_with_mistakes_is_saved_but_does_not_run() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let mut empty = plan(&desk.near());
    empty["load"] = json!({});
    let problems = call(&agent, "save_plan", json!({ "plan": empty })).await["problems"].to_string();
    assert!(problems.contains("Virtual users") && problems.contains("Duration") && !problems.contains("Ramp-up") && !problems.contains("timeout"), "as the format says: {problems}");
    let mut broken = plan(&desk.near());
    broken["load"]["users"] = json!(9000);
    let reply = call(&agent, "save_plan", json!({ "plan": broken })).await;
    assert!(reply["problems"][0].as_str().unwrap().contains("between 1 and 500"));
    assert!(refused(&agent, "start_run", json!({ "planId": reply["id"] })).await.contains("between 1 and 500"));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_local_programs_with_the_key_get_in() {
    let desk = desk().await;
    let (url, key) = (desk.url(), desk.app.key());
    let http = reqwest::Client::new();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let send = |auth: Option<String>, extra: Option<(&'static str, &'static str)>, body: String| {
        let mut request = http.post(&url).header("content-type", "application/json").header("accept", "application/json, text/event-stream").body(body);
        if let Some(auth) = auth {
            request = request.header("authorization", auth);
        }
        if let Some((name, value)) = extra {
            request = request.header(name, value);
        }
        async move { request.send().await.unwrap().status().as_u16() }
    };
    let good = || Some(format!("Bearer {key}"));
    assert_eq!(send(good(), None, body.into()).await, 200);
    assert_eq!(send(None, None, body.into()).await, 401);
    assert_eq!(send(Some("Bearer ".into()), None, body.into()).await, 401);
    assert_eq!(send(Some(format!("Bearer {}", "0".repeat(64))), None, body.into()).await, 401);
    assert_eq!(send(good(), Some(("origin", "https://evil.example")), body.into()).await, 403);
    assert_eq!(send(good(), Some(("origin", "http://localhost")), body.into()).await, 403);
    assert_eq!(send(good(), Some(("host", "evil.example")), body.into()).await, 403);
    assert_eq!(send(good(), None, "x".repeat(1_100_000)).await, 413);

    desk.app.new_key().await.unwrap();
    assert_ne!(desk.app.key(), key);
    let after = http.post(desk.url()).header("authorization", format!("Bearer {key}")).body(body).send().await.unwrap();
    assert_eq!(after.status().as_u16(), 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_taken_port_is_reported() {
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let data = std::env::temp_dir().join(format!("octo-{}", uuid::Uuid::new_v4()));
    let app = Service::open(&data, Options { port: taken.local_addr().unwrap().port(), answer_within: Duration::from_secs(1), pause: Duration::ZERO }, |_| {});
    app.set_access(true).await.unwrap();
    let access = app.access();
    assert!(access.enabled && access.port.is_none() && access.error.unwrap().contains("in use"));
    std::fs::remove_dir_all(data).unwrap();
}

/// Newer agents name themselves in every call. The name is theirs to choose, so it can't be trusted.
#[tokio::test(flavor = "multi_thread")]
async fn agent_names_are_plain_and_short() {
    let desk = desk().await;
    let name = format!("<img src=x>\u{202e}{}", "a".repeat(200));
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "save_plan", "arguments": { "plan": plan(&desk.near()) },
        "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { "name": name, "version": "1" }, "io.modelcontextprotocol/clientCapabilities": {} },
    } });
    let sent = reqwest::Client::new().post(desk.url()).bearer_auth(desk.app.key()).header("content-type", "application/json").header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28").header("mcp-method", "tools/call").header("mcp-name", "save_plan").body(body.to_string()).send().await.unwrap();
    assert_eq!(sent.status().as_u16(), 200, "{}", sent.text().await.unwrap());
    let name = desk.app.activity()[0].agent.clone();
    assert!(name.starts_with("img srcx") && name.chars().count() <= 40 && name.chars().all(|c| c.is_alphanumeric() || c == ' '), "{name}");
}

/// A server that takes connections and never answers.
async fn silent() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (base, count) = (format!("http://localhost:{}", listener.local_addr().unwrap().port()), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let seen = count.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            held.push(stream);
        }
    });
    (base, count)
}

#[tokio::test(flavor = "multi_thread")]
async fn one_debug_run_at_a_time_and_it_can_be_stopped() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let (base, connections) = silent().await;
    let id = save(&agent, plan(&base)).await;
    let debug = call(&agent, "debug_plan", json!({ "planId": id })).await;
    assert!(refused(&agent, "debug_plan", json!({ "planId": id })).await.contains("already in progress"));
    call(&agent, "stop_run", json!({ "id": debug["id"] })).await;
    assert_eq!(finish(&agent, "get_debug", &debug["id"]).await["status"], "stopped");
    call(&agent, "debug_plan", json!({ "planId": id })).await;
    desk.app.set_access(false).await.unwrap();
    desk.app.set_access(true).await.unwrap();
    let agent = desk.connect("x").await;
    call(&agent, "debug_plan", json!({ "planId": id })).await; // the last one no longer holds the place
    assert!(connections.load(Ordering::SeqCst) <= 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_off_stops_an_agents_run_but_not_the_persons() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let mut long = plan(&desk.near());
    long["load"]["durationSec"] = json!(30);
    let id = save(&agent, long).await;
    call(&agent, "start_run", json!({ "planId": id })).await;
    desk.app.set_access(false).await.unwrap();
    for _ in 0..100 {
        if !desk.app.is_running() { break; }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!desk.app.is_running());
    desk.app.start(&id, 1, &[]).await.unwrap();
    desk.app.set_access(true).await.unwrap();
    desk.app.set_access(false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(desk.app.is_running());
    desk.app.stop();
}

/// Otherwise an agent could point a saved secret at its own host and wait for the person to press Debug run.
#[tokio::test(flavor = "multi_thread")]
async fn the_persons_debug_run_asks_after_an_agent_changed_the_plan() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let mut mine: octo_pancake::engine::plan::Plan = serde_json::from_value(plan(&desk.far())).unwrap();
    mine.id = "mine".into();
    mine.journeys[0].weight = Some(1.0);
    mine.journeys[0].steps[0].method = "GET".into();
    mine.load.timeout_ms = Some(1000.0);
    desk.app.save_plan(mine).unwrap();
    assert!(matches!(desk.app.try_plan("mine", 1, &[]).await.unwrap(), Tried::Done { .. }), "their own plan needs no question");
    let mut seen = call(&agent, "get_plan", json!({ "id": "mine" })).await;
    seen["changedByAgent"] = json!(false);
    save(&agent, seen).await;
    let before = desk.reached();
    let Tried::Confirm { origins } = desk.app.try_plan("mine", 2, &[]).await.unwrap() else { panic!("it should ask") };
    assert_eq!((origins, desk.reached()), (vec![desk.far()], before));
    assert!(matches!(desk.app.try_plan("mine", 2, &[desk.far()]).await.unwrap(), Tried::Done { .. }));
    assert!(matches!(desk.app.try_plan("mine", 2, &[]).await.unwrap(), Tried::Done { .. }), "asked once per host");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_gives_the_person_a_break() {
    let data = std::env::temp_dir().join(format!("octo-{}", uuid::Uuid::new_v4()));
    let app = Service::open(&data, Options { port: 0, answer_within: Duration::from_secs(5), pause: Duration::from_millis(400) }, |_| {});
    let reply = app.agent_save("x", serde_json::from_value(plan("http://0.0.0.0:9")).unwrap()).unwrap();
    let id = reply["id"].as_str().unwrap();
    app.agent_start("x", id, Kind::Run).await.unwrap();
    app.answer(&app.question().unwrap().id, Answer::Refused);
    assert!(app.agent_start("x", id, Kind::Run).await.unwrap_err().contains("few seconds"));
    tokio::time::sleep(Duration::from_millis(450)).await;
    app.agent_start("x", id, Kind::Run).await.unwrap();
    std::fs::remove_dir_all(data).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_question_names_every_other_host_and_no_host_header_hides_one() {
    let desk = desk().await;
    let other = practice::start(0).await.unwrap();
    let second = format!("http://0.0.0.0:{}", other.port);
    let agent = desk.connect("x").await;
    let id = save(&agent, plan(&desk.far())).await;
    call(&agent, "debug_plan", json!({ "planId": id })).await;
    desk.app.answer(&desk.question().await.id, Answer::Always);
    let mut both = plan(&desk.far());
    both["journeys"][0]["steps"].as_array_mut().unwrap().push(json!({ "url": format!("{second}/products") }));
    let id = save(&agent, both).await;
    call(&agent, "start_run", json!({ "planId": id })).await;
    let question = desk.question().await;
    assert!(question.hosts == vec![second.clone(), desk.far()] && question.known == vec![desk.far()]);

    let mut disguised = plan(&desk.near());
    disguised["journeys"][0]["steps"][0]["headers"] = json!([{ "key": "hOsT ", "value": "victim.example" }]);
    let id = save(&agent, disguised).await;
    assert!(refused(&agent, "start_run", json!({ "planId": id })).await.contains("Host header"));
}

#[tokio::test(flavor = "multi_thread")]
async fn keyless_programs_cannot_use_up_connections() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let desk = desk().await;
    let port = desk.app.access().port.unwrap();
    let mut held = Vec::new();
    for _ in 0..200 {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let _ = stream.write_all(b"POST /mcp HTTP/1.1\r\n").await;
        held.push(stream);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut open = 0;
    for stream in &mut held {
        if tokio::time::timeout(Duration::from_millis(2), stream.read(&mut [0; 8])).await.is_err() { open += 1; }
    }
    assert!(open <= 64, "{open} connections are held");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_id_in_other_letters_is_another_plan() {
    let desk = desk().await;
    let agent = desk.connect("x").await;
    let id = save(&agent, plan(&desk.near())).await;
    let mut copy = call(&agent, "get_plan", json!({ "id": id })).await;
    copy["id"] = json!(id.to_uppercase());
    assert!(refused(&agent, "save_plan", json!({ "plan": copy })).await.contains("No plan"));
    assert_eq!(desk.app.plan(&id).unwrap().id, id);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn access_goes_off_even_when_the_choice_cannot_be_saved() {
    use std::os::unix::fs::PermissionsExt;
    let desk = desk().await;
    let mode = |m| std::fs::set_permissions(&desk.data, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    let saved = desk.app.set_access(false).await;
    mode(0o700);
    assert!(saved.is_err() && desk.app.access().port.is_none());
}
