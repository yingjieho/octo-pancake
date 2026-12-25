//! Runs the real engine against the practice site on this computer.
use octo_pancake::engine::plan::{prepare, Plan, Ready};
use octo_pancake::engine::runner::{self, try_once, Label, RunResult};
use octo_pancake::practice::{self, Practice};
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

async fn site() -> (Practice, String) {
    let site = practice::start(0).await.unwrap();
    let base = format!("http://localhost:{}", site.port);
    (site, base)
}

fn plan(steps: Value, load: Value) -> Plan {
    let steps: Vec<Value> = steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let mut step = json!({ "name": "S", "method": "GET" });
            step.as_object_mut().unwrap().extend(s.as_object().unwrap().clone());
            step
        })
        .collect();
    let mut all = json!({ "users": 2, "rampUpSec": 0, "durationSec": 0.4, "timeoutMs": 3000 });
    all.as_object_mut().unwrap().extend(load.as_object().unwrap().clone());
    serde_json::from_value(json!({ "id": "p", "name": "T", "journeys": [{ "name": "J", "weight": 1, "steps": steps }], "load": all })).unwrap()
}

/// Runs it the way the app does, with a new id.
async fn run(ready: Ready, stop: CancellationToken, tick: Duration, on_tick: impl Fn(RunResult)) -> Result<RunResult, String> {
    runner::run(Label { id: uuid::Uuid::new_v4().to_string(), agent: None }, ready, stop, tick, on_tick).await
}

async fn go(ready: Ready) -> RunResult {
    run(ready, CancellationToken::new(), Duration::from_secs(1), |_| {}).await.unwrap()
}

fn journey(base: &str) -> Value {
    json!([
        { "method": "POST", "url": format!("{base}/login"), "body": "{\"u\":\"{{$user}}\"}", "extract": [{ "name": "token", "from": "json", "path": "token" }] },
        { "url": format!("{base}/account"), "headers": [{ "key": "Authorization", "value": "Bearer {{token}}" }] },
    ])
}

#[tokio::test(flavor = "multi_thread")]
async fn a_journey_carries_tokens_and_cookies() {
    let (site, base) = site().await;
    let r = go(prepare(plan(journey(&base), json!({}))).unwrap()).await;
    assert_eq!((r.status, r.summary.all.errors, r.verdict), ("completed", 0, "none"));
    assert!(r.summary.iterations > 0);
    assert_eq!(r.status_codes.keys().collect::<Vec<_>>(), [&200]);
    let seen = site.log.seen.lock().unwrap();
    let login = seen.iter().find(|s| s.path == "/login").unwrap();
    assert!(login.body == r#"{"u":"1"}"# || login.body == r#"{"u":"2"}"#);
    assert_eq!(login.headers["user-agent"], "octo-pancake");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_step_ends_the_journey() {
    let (site, base) = site().await;
    let r = go(prepare(plan(json!([{ "url": format!("{base}/broken") }, { "url": format!("{base}/never") }]), json!({}))).unwrap()).await;
    assert_eq!((r.summary.all.error_rate_pct, r.steps[1].stats.requests, r.summary.iterations), (100.0, 0, 0));
    assert!(r.errors["Unexpected status 500"] > 0);
    assert!(site.log.seen.lock().unwrap().iter().all(|s| s.path == "/broken"));
    let r = go(prepare(plan(json!([{ "url": format!("{base}/broken"), "expectStatus": "200, 500" }]), json!({}))).unwrap()).await;
    assert_eq!(r.summary.all.errors, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn timeouts_count_in_response_times() {
    let (_site, base) = site().await;
    let r = go(prepare(plan(json!([{ "url": format!("{base}/slow?ms=1000") }]), json!({ "timeoutMs": 100 }))).unwrap()).await;
    assert!(r.errors["Timed out"] > 0);
    assert!(r.summary.all.p95.unwrap() >= 95.0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dead_server_is_reported_without_a_busy_loop() {
    let r = go(prepare(plan(json!([{ "url": "http://127.0.0.1:1/" }]), json!({ "users": 1 }))).unwrap()).await;
    assert!(r.errors.keys().next().unwrap().starts_with("ECONNREFUSED"), "{:?}", r.errors);
    assert!((1..=3).contains(&r.summary.all.requests));
    assert_eq!(r.summary.all.p95, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn unconfirmed_sites_are_never_contacted() {
    let (site, base) = site().await;
    let mut ready = prepare(plan(json!([{ "url": format!("{base}/x") }]), json!({}))).unwrap();
    ready.origins = ["http://localhost:1".to_string()].into();
    let r = go(ready).await;
    assert!(site.log.seen.lock().unwrap().is_empty());
    assert!(r.errors.keys().next().unwrap().contains("not confirmed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_cancels_open_requests_and_judges_nothing() {
    let (_site, base) = site().await;
    let mut p = plan(json!([{ "url": format!("{base}/slow?ms=2000") }]), json!({ "durationSec": 10 }));
    p.thresholds.error_rate_pct = Some(5.0);
    let stop = CancellationToken::new();
    let later = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        later.cancel();
    });
    let began = Instant::now();
    let r = run(prepare(p).unwrap(), stop, Duration::from_secs(1), |_| {}).await.unwrap();
    assert!(began.elapsed() < Duration::from_secs(1));
    assert_eq!((r.status, r.verdict, r.summary.all.requests), ("stopped", "unfinished", 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn open_requests_may_finish_when_time_is_up() {
    let (_site, base) = site().await;
    let r = go(prepare(plan(json!([{ "url": format!("{base}/slow?ms=500") }]), json!({ "durationSec": 0.2 }))).unwrap()).await;
    assert_eq!((r.summary.all.requests, r.summary.all.errors), (2, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn many_requests_are_really_open_at_once() {
    let (site, base) = site().await;
    let r = go(prepare(plan(json!([{ "url": format!("{base}/slow?ms=400") }]), json!({ "users": 100, "durationSec": 0.6 }))).unwrap()).await;
    assert!(site.log.peak.load(Ordering::SeqCst) >= 100, "peak {}", site.log.peak.load(Ordering::SeqCst));
    assert_eq!(r.summary.all.errors, 0, "{:?}", r.errors);
}

#[tokio::test(flavor = "multi_thread")]
async fn users_arrive_gradually() {
    let (_site, base) = site().await;
    let counts = Mutex::new(Vec::new());
    let p = plan(json!([{ "url": format!("{base}/slow?ms=20") }]), json!({ "users": 10, "rampUpSec": 0.5, "durationSec": 0.7 }));
    run(prepare(p).unwrap(), CancellationToken::new(), Duration::from_millis(50), |r| counts.lock().unwrap().push(r.active_users)).await.unwrap();
    let counts = counts.into_inner().unwrap();
    assert!(counts[0] <= 4 && counts.iter().max() == Some(&10), "{counts:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn totals_agree_and_goals_are_judged() {
    let (_site, base) = site().await;
    let mut p = plan(json!([{ "url": format!("{base}/a") }, { "url": format!("{base}/broken") }]), json!({ "durationSec": 2.2 }));
    p.thresholds.p95_ms = Some(5000.0);
    p.thresholds.error_rate_pct = Some(1.0);
    p.thresholds.min_rps = Some(1.0);
    let r = go(prepare(p).unwrap()).await;
    assert_eq!(r.series.iter().map(|p| p.requests).sum::<u64>(), r.summary.all.requests);
    assert_eq!(r.series.iter().map(|p| p.errors).sum::<u64>(), r.summary.all.errors);
    assert_eq!(r.steps.iter().map(|s| s.stats.requests).sum::<u64>(), r.summary.all.requests);
    assert_eq!(r.series.iter().map(|p| p.second).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(r.series.iter().map(|p| p.partial).collect::<Vec<_>>(), [false, false, true]);
    assert_eq!(r.checks.iter().map(|c| c.pass).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(r.verdict, "fail");
}

#[tokio::test(flavor = "multi_thread")]
async fn results_hold_no_secrets() {
    let (_site, base) = site().await;
    let mut p = plan(
        json!([{ "method": "POST", "url": format!("{base}/a?key=SECRET1"), "headers": [{ "key": "X", "value": "SECRET2" }], "body": "SECRET3" },
               { "url": "http://127.0.0.1:1/?key=SECRET5" }]),
        json!({}),
    );
    p.variables = serde_json::from_value(json!([{ "key": "v", "value": "SECRET4" }])).unwrap();
    let text = serde_json::to_string(&go(prepare(p).unwrap()).await).unwrap();
    assert!(!text.contains("SECRET"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn try_once_sends_each_step_once_and_skips_after_a_failure() {
    let (site, base) = site().await;
    let steps = try_once(prepare(plan(journey(&base), json!({ "users": 50 }))).unwrap(), &CancellationToken::new()).await.unwrap();
    assert!(steps.iter().all(|s| s.status == Some(200) && s.error.is_none() && !s.skipped));
    assert!(steps[0].preview.contains("practice-token"));
    assert_eq!(site.log.seen.lock().unwrap().len(), 2);
    let steps = try_once(prepare(plan(json!([{ "url": format!("{base}/broken") }, { "url": base }]), json!({}))).unwrap(), &CancellationToken::new()).await.unwrap();
    assert!(steps[0].error.is_some() && steps[1].skipped);
}

#[tokio::test(flavor = "multi_thread")]
async fn thresholds_are_reported_live_without_a_verdict() {
    let (_site, base) = site().await;
    let mut p = plan(json!([{ "url": format!("{base}/products") }]), json!({ "durationSec": 0.5 }));
    p.thresholds.p95_ms = Some(5000.0);
    let live = Mutex::new(Vec::new());
    let done = run(prepare(p).unwrap(), CancellationToken::new(), Duration::from_millis(100), |r| live.lock().unwrap().push(r)).await.unwrap();
    let live = live.into_inner().unwrap();
    assert!(!live.is_empty());
    assert!(live.iter().all(|r| r.checks.len() == 1 && r.checks[0].name == "p95 latency" && r.verdict == "none"));
    assert_eq!(done.verdict, "pass");
}
