use super::plan::{Load, Ready, ReadyJourney, ReadyStep, Thresholds};
use super::stats::{round2, Counter, Outcome, Summary};
use super::template::{extract, render, Vars};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, COOKIE, SET_COOKIE};
use reqwest::{Client, Url};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::error::Error;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};
use time::format_description::well_known::Rfc3339;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const MAX_BODY: usize = 5 * 1024 * 1024;
const MAX_ERROR_KINDS: usize = 50;
const PREVIEW_CHARS: usize = 600;
/// Stops a dead server from causing a busy loop.
const ERROR_PAUSE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub id: String,
    pub plan_id: String,
    pub plan_name: String,
    /// The AI agent that started it. Missing when a person did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_by: Option<String>,
    pub status: &'static str,
    pub verdict: &'static str,
    pub started_at: String,
    pub elapsed_sec: f64,
    pub load: Load,
    pub active_users: usize,
    pub summary: Totals,
    pub checks: Vec<Check>,
    pub series: Vec<Point>,
    pub steps: Vec<StepResult>,
    pub status_codes: BTreeMap<u16, u64>,
    pub errors: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    #[serde(flatten)]
    pub all: Summary,
    pub iterations: u64,
    pub failed_iterations: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub unit: &'static str,
    pub limit: f64,
    pub actual: Option<f64>,
    pub pass: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Point {
    pub second: u64,
    pub users: usize,
    pub requests: u64,
    pub errors: u64,
    pub avg: Option<f64>,
    pub p95: Option<f64>,
    /// The last second is usually cut short, so its rate would look like a drop.
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepResult {
    pub journey: String,
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(flatten)]
    pub stats: Summary,
}

pub fn check_thresholds(goals: &Thresholds, summary: &Summary) -> Vec<Check> {
    let sent = summary.requests > 0;
    let mut checks = Vec::new();
    let mut add = |name, unit, limit: Option<f64>, actual: Option<f64>, pass: fn(f64, f64) -> bool| {
        if let Some(limit) = limit {
            checks.push(Check { name, unit, limit, actual, pass: actual.is_some_and(|a| pass(a, limit)) });
        }
    };
    add("p95 latency", "ms", goals.p95_ms, summary.p95, |a, l| a <= l);
    add("Error rate", "%", goals.error_rate_pct, sent.then_some(summary.error_rate_pct), |a, l| a <= l);
    add("Throughput", "req/s", goals.min_rps, sent.then_some(summary.rps), |a, l| a >= l);
    checks
}

/// The address without its login, query or fragment, which may hold secrets.
fn safe_url(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    match url.split_once("//") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_once('/').map_or((rest, None), |(h, p)| (h, Some(p)));
            let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
            format!("{scheme}//{host}{}", path.map(|p| format!("/{p}")).unwrap_or_default())
        }
        None => url.to_string(),
    }
}

/// Everything counted so far.
struct Tally {
    started: Instant,
    total: Counter,
    steps: Vec<Vec<Counter>>,
    points: Vec<Point>,
    second: u64,
    current: Counter,
    peak_users: usize,
    active: usize,
    codes: BTreeMap<u16, u64>,
    errors: BTreeMap<String, u64>,
    iterations: u64,
    failed: u64,
}

impl Tally {
    fn new(journeys: &[ReadyJourney]) -> Self {
        Tally {
            started: Instant::now(),
            total: Counter::default(),
            steps: journeys.iter().map(|j| j.steps.iter().map(|_| Counter::default()).collect()).collect(),
            points: Vec::new(),
            second: 0,
            current: Counter::default(),
            peak_users: 0,
            active: 0,
            codes: BTreeMap::new(),
            errors: BTreeMap::new(),
            iterations: 0,
            failed: 0,
        }
    }

    fn point(&self) -> Point {
        let s = self.current.summary(1.0);
        let partial = (self.second + 1) as f64 > self.started.elapsed().as_secs_f64();
        Point { second: self.second, users: self.peak_users, requests: s.requests, errors: s.errors, avg: s.avg, p95: s.p95, partial }
    }

    /// Closes finished seconds, so only the newest one still changes.
    fn advance(&mut self) {
        let now = self.started.elapsed().as_secs();
        while self.second < now {
            let point = self.point();
            self.points.push(point);
            self.current = Counter::default();
            self.peak_users = self.active;
            self.second += 1;
        }
    }

    fn arrive(&mut self) {
        self.advance();
        self.active += 1;
        self.peak_users = self.peak_users.max(self.active);
    }

    fn record(&mut self, journey: usize, step: usize, outcome: &Outcome) {
        self.advance();
        self.total.record(outcome);
        self.steps[journey][step].record(outcome);
        self.current.record(outcome);
        if let Some(code) = outcome.status {
            *self.codes.entry(code).or_default() += 1;
        }
        if let Some(error) = &outcome.error {
            let known = self.errors.contains_key(error) || self.errors.len() < MAX_ERROR_KINDS;
            *self.errors.entry(if known { error.clone() } else { "Other".into() }).or_default() += 1;
        }
    }
}

/// One simulated visitor's memory: fresh for every pass through a journey.
struct Visit {
    vars: Vars,
    cookies: HashMap<String, BTreeMap<String, String>>,
}

impl Visit {
    fn new(vars: &Vars, user: usize, pass: u64) -> Self {
        let mut vars = vars.clone();
        vars.insert("$user".into(), user.to_string());
        vars.insert("$iteration".into(), pass.to_string());
        Visit { vars, cookies: HashMap::new() }
    }

    fn save_cookies(&mut self, origin: &str, headers: &HeaderMap) {
        for line in headers.get_all(SET_COOKIE) {
            let line = String::from_utf8_lossy(line.as_bytes());
            let mut parts = line.split(';');
            let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else { continue };
            let expired = parts.any(|attribute| {
                let (key, value) = attribute.trim().split_once('=').unwrap_or_default();
                (key.eq_ignore_ascii_case("max-age") && value.parse::<i64>().is_ok_and(|age| age <= 0))
                    || (key.eq_ignore_ascii_case("expires")
                        && httpdate::parse_http_date(value).is_ok_and(|at| at <= SystemTime::now()))
            });
            let jar = self.cookies.entry(origin.to_string()).or_default();
            if expired {
                jar.remove(name.trim());
            } else {
                jar.insert(name.trim().to_string(), value.trim().to_string());
            }
        }
    }
}

fn describe(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "Timed out".into();
    }
    let mut source = error.source();
    let mut last = String::new();
    while let Some(cause) = source {
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            match io.kind() {
                ErrorKind::ConnectionRefused => return "ECONNREFUSED: connection refused".into(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => {
                    return "ECONNRESET: connection closed by the server".into()
                }
                _ => {}
            }
        }
        last = cause.to_string();
        source = cause.source();
    }
    if last.contains("lookup address") || last.contains("nodename") || last.contains("No such host") {
        "DNS lookup failed".into()
    } else if last.contains("too many open files") || last.contains("Too many open files") {
        "EMFILE: too many open files on this machine".into()
    } else if last.contains("before message completed") {
        "ECONNRESET: connection closed by the server".into()
    } else if last.to_lowercase().contains("certificate") {
        "TLS certificate verification failed".into()
    } else if last.is_empty() {
        "Request failed".into()
    } else {
        last
    }
}

fn build(step: &ReadyStep, visit: &Visit, origins: &BTreeSet<String>) -> Result<(Url, HeaderMap, String), String> {
    let url = Url::parse(&render(&step.url, &visit.vars)?).map_err(|_| "Invalid URL after replacing variables".to_string())?;
    let origin = url.origin().ascii_serialization();
    if !origins.contains(&origin) {
        return Err(format!("Blocked: {origin} was not confirmed for this run"));
    }
    let mut headers = HeaderMap::new();
    if let Some(jar) = visit.cookies.get(&origin).filter(|jar| !jar.is_empty()) {
        let line = jar.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
        headers.insert(COOKIE, HeaderValue::from_str(&line).map_err(|_| "Invalid cookie from the server".to_string())?);
    }
    for pair in &step.headers {
        let name = HeaderName::from_bytes(pair.key.trim().as_bytes()).map_err(|_| format!("\"{}\" isn't a valid header name", pair.key))?;
        let value = HeaderValue::from_str(&render(&pair.value, &visit.vars)?).map_err(|_| format!("The value of header \"{name}\" isn't valid"))?;
        headers.insert(name, value);
    }
    Ok((url, headers, render(&step.body, &visit.vars)?))
}

/// Sends one step. None means the test was stopped while it was open.
async fn perform(client: &Client, step: &ReadyStep, visit: &mut Visit, origins: &BTreeSet<String>, keep_preview: bool, stop: &CancellationToken) -> Option<Outcome> {
    let (url, headers, body) = match build(step, visit, origins) {
        Ok(request) => request,
        Err(error) => return Some(Outcome { error: Some(error), ..Outcome::default() }),
    };
    let origin = url.origin().ascii_serialization();
    let mut request = client.request(step.method.clone(), url).headers(headers);
    if !body.is_empty() {
        request = request.body(body);
    }
    let keep = keep_preview || !step.extract.is_empty();
    let began = Instant::now();
    let work = async {
        let mut reply = request.send().await?;
        let (mut kept, mut bytes) = (Vec::new(), 0u64);
        while let Some(chunk) = reply.chunk().await? {
            bytes += chunk.len() as u64;
            if keep && kept.len() < MAX_BODY {
                kept.extend_from_slice(&chunk);
            }
        }
        Ok::<_, reqwest::Error>((reply.status().as_u16(), reply.headers().clone(), kept, bytes))
    };
    let reply = tokio::select! {
        biased;
        () = stop.cancelled() => return None,
        reply = work => reply,
    };
    let ms = began.elapsed().as_secs_f64() * 1000.0;
    let (status, headers, kept, bytes) = match reply {
        Ok(reply) => reply,
        Err(error) => return Some(Outcome { ms: error.is_timeout().then_some(ms), error: Some(describe(&error)), ..Outcome::default() }),
    };
    visit.save_cookies(&origin, &headers);
    let text = String::from_utf8_lossy(&kept);
    let expected = step.statuses.as_ref().map_or(status < 400, |codes| codes.contains(&status));
    let mut error = (!expected).then(|| format!("Unexpected status {status}"));
    if error.is_none() {
        for (name, source) in &step.extract {
            match extract(name, source, &text, &headers) {
                Ok(value) => {
                    visit.vars.insert(name.clone(), value);
                }
                Err(why) => {
                    error = Some(why);
                    break;
                }
            }
        }
    }
    let preview = if keep_preview { text.chars().take(PREVIEW_CHARS).collect() } else { String::new() };
    Some(Outcome { ms: Some(ms), status: Some(status), bytes, error, preview })
}

fn client(ready: &Ready) -> Result<Client, String> {
    Client::builder()
        .user_agent("octo-pancake")
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .http1_only()
        .pool_max_idle_per_host(ready.users)
        .timeout(ready.timeout)
        .build()
        .map_err(|e| format!("Could not set up connections: {e}"))
}

fn pick(journeys: &[ReadyJourney]) -> usize {
    let mut point = fastrand::f64() * journeys.iter().map(|j| j.weight).sum::<f64>();
    journeys
        .iter()
        .position(|j| {
            point -= j.weight;
            point < 0.0
        })
        .unwrap_or(journeys.len() - 1)
}

struct Shared {
    ready: Ready,
    client: Client,
    tally: Mutex<Tally>,
    /// Cancel everything, including open requests.
    stop: CancellationToken,
    /// Start nothing new. Cancelled together with `stop`.
    closing: CancellationToken,
}

impl Shared {
    fn tally(&self) -> MutexGuard<'_, Tally> {
        self.tally.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn pause(&self, time: Duration) {
        if !time.is_zero() {
            tokio::select! { () = self.closing.cancelled() => {}, () = tokio::time::sleep(time) => {} }
        }
    }

    async fn user(self: Arc<Self>, index: usize) {
        self.pause(self.ready.ramp_up.mul_f64(index as f64 / self.ready.users as f64)).await;
        if self.closing.is_cancelled() {
            return;
        }
        self.tally().arrive();
        let mut pass = 0;
        while !self.closing.is_cancelled() {
            pass += 1;
            self.visit(index + 1, pass).await;
        }
        self.tally().active -= 1;
    }

    async fn visit(&self, user: usize, pass: u64) {
        let j = pick(&self.ready.journeys);
        let mut visit = Visit::new(&self.ready.vars, user, pass);
        for (s, step) in self.ready.journeys[j].steps.iter().enumerate() {
            if self.closing.is_cancelled() {
                return;
            }
            let Some(outcome) = perform(&self.client, step, &mut visit, &self.ready.origins, false, &self.stop).await else { return };
            self.tally().record(j, s, &outcome);
            if outcome.error.is_some() {
                self.tally().failed += 1;
                if outcome.ms.is_none() {
                    self.pause(ERROR_PAUSE).await;
                }
                return;
            }
            self.pause(step.think).await;
        }
        self.tally().iterations += 1;
    }

    fn result(&self, label: &Label, started_at: &str, status: &'static str) -> RunResult {
        let plan = &self.ready.plan;
        let mut tally = self.tally();
        tally.advance();
        let elapsed = tally.started.elapsed().as_secs_f64();
        let all = tally.total.summary(elapsed);
        let checks = check_thresholds(&plan.thresholds, &all);
        let verdict = match status {
            _ if checks.is_empty() => "none",
            "running" => "none", // thresholds are shown live, but only a finished run is judged
            "stopped" => "unfinished", // stopped early: neither passed nor failed
            _ if checks.iter().all(|c| c.pass) => "pass",
            _ => "fail",
        };
        let mut series = tally.points.clone();
        series.push(tally.point());
        RunResult {
            id: label.id.clone(),
            started_by: label.agent.clone(),
            plan_id: plan.id.clone(),
            plan_name: plan.name.clone(),
            status,
            verdict,
            started_at: started_at.into(),
            elapsed_sec: round2(elapsed),
            load: plan.load.clone(),
            active_users: tally.active,
            summary: Totals { all, iterations: tally.iterations, failed_iterations: tally.failed },
            checks,
            series,
            steps: self
                .ready
                .journeys
                .iter()
                .zip(&tally.steps)
                .flat_map(|(j, counters)| {
                    j.steps.iter().zip(counters).map(|(s, c)| StepResult {
                        journey: j.name.clone(),
                        name: s.name.clone(),
                        method: s.method.to_string(),
                        url: safe_url(&s.url),
                        stats: c.summary(elapsed),
                    })
                })
                .collect(),
            status_codes: tally.codes.clone(),
            errors: tally.errors.clone(),
        }
    }
}

/// What a run is called, and which agent started it.
#[derive(Debug, Clone)]
pub struct Label {
    pub id: String,
    pub agent: Option<String>,
}

/// Runs a checked plan to the end. `stop` ends it early; `on_tick` gets a live result.
pub async fn run(label: Label, ready: Ready, stop: CancellationToken, tick: Duration, on_tick: impl Fn(RunResult)) -> Result<RunResult, String> {
    let started_at = time::OffsetDateTime::now_utc().replace_nanosecond(0).unwrap_or(time::OffsetDateTime::UNIX_EPOCH).format(&Rfc3339).map_err(|e| e.to_string())?;
    let shared = Arc::new(Shared {
        client: client(&ready)?,
        tally: Mutex::new(Tally::new(&ready.journeys)),
        closing: stop.child_token(),
        stop,
        ready,
    });
    let mut users = JoinSet::new();
    for index in 0..shared.ready.users {
        users.spawn(shared.clone().user(index));
    }
    let deadline = tokio::time::sleep(shared.ready.duration);
    tokio::pin!(deadline);
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + tick, tick);
    loop {
        tokio::select! {
            done = users.join_next() => match done {
                None => break,
                Some(Ok(())) => {}
                Some(Err(error)) => {
                    shared.stop.cancel();
                    return Err(format!("The load engine failed: {error}"));
                }
            },
            () = &mut deadline, if !shared.closing.is_cancelled() => shared.closing.cancel(),
            _ = ticker.tick() => on_tick(shared.result(&label, &started_at, "running")),
        }
    }
    let status = if shared.stop.is_cancelled() { "stopped" } else { "completed" };
    Ok(shared.result(&label, &started_at, status))
}

#[derive(Debug, Serialize)]
pub struct TryStep {
    pub journey: String,
    pub name: String,
    pub status: Option<u16>,
    pub ms: Option<f64>,
    pub error: Option<String>,
    pub preview: String,
    pub skipped: bool,
}

/// Sends every journey once, so mistakes show up before any load does. Nothing is stored. `stop` skips what is left.
pub async fn try_once(ready: Ready, stop: &CancellationToken) -> Result<Vec<TryStep>, String> {
    let client = client(&ready)?;
    let mut steps = Vec::new();
    for journey in &ready.journeys {
        let mut visit = Visit::new(&ready.vars, 1, 1);
        let mut broken = false;
        for step in &journey.steps {
            let outcome = if broken || stop.is_cancelled() { None } else { perform(&client, step, &mut visit, &ready.origins, true, stop).await };
            let skipped = outcome.is_none();
            let o = outcome.unwrap_or_default();
            broken |= o.error.is_some();
            steps.push(TryStep { journey: journey.name.clone(), name: step.name.clone(), status: o.status, ms: o.ms.map(round2), error: o.error, preview: o.preview, skipped });
        }
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_lose_their_secrets() {
        assert_eq!(safe_url("https://me:pw@a.com/x/y@z?key=1#k"), "https://a.com/x/y@z");
        assert_eq!(safe_url("{{base}}/x?key=1"), "{{base}}/x");
        assert_eq!(safe_url("http://a.com?key=1"), "http://a.com");
    }
}
