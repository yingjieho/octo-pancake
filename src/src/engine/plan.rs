use super::template::{render, Source, Vars};
use regex::Regex;
use reqwest::{Method, Url};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Duration;

pub const MAX_USERS: f64 = 500.0;
pub const MAX_SECONDS: f64 = 3600.0;
const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// A plan as the user edits it. It may be incomplete; `prepare` decides whether it can run.
// The comments on the fields below are also what AI agents read about the format.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    /// Leave out to create a plan.
    pub id: String,
    /// Goes up with every save. Send back the one you read, so nobody's changes are lost.
    pub version: u64,
    pub name: String,
    /// The scenarios. Each virtual user picks one by weight, sends its steps in order, then picks again.
    pub journeys: Vec<Journey>,
    /// Constants, used anywhere as {{name}}.
    pub variables: Vec<Pair>,
    pub load: Load,
    pub thresholds: Thresholds,
    /// Set once an agent has saved it: the person's debug run then asks before it reaches another host.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(skip)]
    pub changed_by_agent: bool,
}

/// A scenario: requests one virtual user sends in order. Cookies and extracted values carry over.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Journey {
    /// Leave out for a new scenario.
    pub id: String,
    pub name: String,
    /// Share of virtual users compared with the other scenarios. 0 switches it off.
    pub weight: Option<f64>,
    /// The requests.
    pub steps: Vec<Step>,
}

/// One HTTP request.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Step {
    /// Leave out for a new request. Keep it when changing one: hidden header values are found by it.
    pub id: String,
    pub name: String,
    /// GET, POST, PUT, PATCH, DELETE, HEAD or OPTIONS.
    pub method: String,
    /// Full URL. The host may use {{variables}} but not extracted values.
    pub url: String,
    pub headers: Vec<Pair>,
    pub body: String,
    /// Accepted status codes, comma separated, such as "200, 201". Empty accepts anything below 400.
    pub expect_status: String,
    /// Values to save from the response for later requests in this scenario.
    pub extract: Vec<Extract>,
    /// Pause after this request, in milliseconds.
    pub think_ms: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Pair {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Extract {
    /// The variable to save it as.
    pub name: String,
    /// "json", "header" or "regex".
    pub from: String,
    /// A JSON path such as data.token, a header name, or a regular expression with one group.
    pub path: String,
}

/// Closed model: each virtual user waits for a response before its next request.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Load {
    /// Required to run. Virtual users, 1 to 500.
    pub users: Option<f64>,
    /// Seconds until all virtual users are active. 0 if left out.
    pub ramp_up_sec: Option<f64>,
    /// Required to run. Total seconds including the ramp-up, up to 3600.
    pub duration_sec: Option<f64>,
    /// Request timeout in milliseconds. 10000 if left out.
    pub timeout_ms: Option<f64>,
}

/// Limits that decide PASS or FAIL. All optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Thresholds {
    /// Highest allowed p95 latency in milliseconds.
    pub p95_ms: Option<f64>,
    /// Highest allowed error rate in percent.
    pub error_rate_pct: Option<f64>,
    /// Lowest allowed requests per second.
    pub min_rps: Option<f64>,
}

/// A checked plan: everything the runner needs, with nothing left to go wrong.
#[derive(Debug)]
pub struct Ready {
    pub plan: Plan,
    pub origins: BTreeSet<String>,
    pub vars: Vars,
    pub journeys: Vec<ReadyJourney>,
    pub users: usize,
    pub ramp_up: Duration,
    pub duration: Duration,
    pub timeout: Duration,
}

#[derive(Debug)]
pub struct ReadyJourney {
    pub name: String,
    pub weight: f64,
    pub steps: Vec<ReadyStep>,
}

#[derive(Debug)]
pub struct ReadyStep {
    pub name: String,
    pub method: Method,
    pub url: String,
    pub headers: Vec<Pair>,
    pub body: String,
    pub statuses: Option<Vec<u16>>,
    pub extract: Vec<(String, Source)>,
    pub think: Duration,
}

fn parse_statuses(text: &str) -> Option<Option<Vec<u16>>> {
    if text.trim().is_empty() {
        return Some(None);
    }
    let codes: Option<Vec<u16>> =
        text.split(',').map(|s| s.trim().parse().ok().filter(|code| (100..600).contains(code))).collect();
    codes.map(Some)
}

/// The site a step talks to, worked out before the run. Values saved from replies may only appear after it.
fn step_origin(url: &str, vars: &Vars) -> Result<String, String> {
    let url = url.trim();
    let end = if url.starts_with("{{") {
        // "{{base}}/path" -> "{{base}}"
        url.match_indices("}}").map(|(i, _)| i + 2).find(|&i| url[i..].starts_with(['/', '?', '#'])).unwrap_or(url.len())
    } else {
        let from = url.find("//").map_or(0, |i| i + 2);
        url[from..].find(['/', '?', '#']).map_or(url.len(), |i| from + i)
    };
    let parsed = Url::parse(&render(&url[..end], vars)?)
        .map_err(|_| "it should look like https://example.com/page".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("it must start with http:// or https://".into());
    }
    Ok(parsed.origin().ascii_serialization())
}

pub fn is_local(origin: &str) -> bool {
    Url::parse(origin).is_ok_and(|url| {
        url.host_str().is_some_and(|host| {
            let host = host.trim_matches(['[', ']']);
            host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        })
    })
}

struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, text: impl Into<String>) {
        self.0.push(text.into());
    }

    fn range(&mut self, label: &str, value: Option<f64>, min: f64, max: f64) -> f64 {
        match value {
            Some(v) if v.is_finite() && v >= min && v <= max => v,
            _ => {
                self.add(format!("{label} must be between {min} and {max}"));
                min
            }
        }
    }
}

/// Checks a plan and turns it into something that can run, or lists everything to fix.
pub fn prepare(plan: Plan) -> Result<Ready, Vec<String>> {
    let mut problems = Problems(Vec::new());
    if plan.name.trim().is_empty() {
        problems.add("Plan name is required");
    }
    let users = problems.range("Virtual users", plan.load.users, 1.0, MAX_USERS);
    if users.fract() != 0.0 {
        problems.add("Virtual users must be a whole number");
    }
    let duration = problems.range("Duration (s)", plan.load.duration_sec, 0.1, MAX_SECONDS);
    let ramp_up = problems.range("Ramp-up (s)", plan.load.ramp_up_sec.or(Some(0.0)), 0.0, MAX_SECONDS);
    if ramp_up > duration {
        problems.add("Ramp-up must not exceed the duration");
    }
    let timeout = problems.range("Request timeout (ms)", plan.load.timeout_ms, 1.0, 120_000.0);
    for (label, value, max) in [
        ("p95 latency threshold (ms)", plan.thresholds.p95_ms, 1e9),
        ("Error rate threshold (%)", plan.thresholds.error_rate_pct, 100.0),
        ("Throughput threshold (req/s)", plan.thresholds.min_rps, 1e9),
    ] {
        if value.is_some() {
            problems.range(label, value, 0.0, max);
        }
    }

    let vars: Vars = plan
        .variables
        .iter()
        .filter(|v| !v.key.trim().is_empty())
        .map(|v| (v.key.trim().to_string(), v.value.clone()))
        .collect();
    let mut origins = BTreeSet::new();
    let mut journeys = Vec::new();
    if plan.journeys.is_empty() {
        problems.add("Add at least one scenario");
    }
    for journey in &plan.journeys {
        let place = if journey.name.trim().is_empty() { "Unnamed scenario" } else { &journey.name };
        let weight = problems.range(&format!("{place}: weight"), journey.weight, 0.0, 1000.0);
        if journey.steps.is_empty() {
            problems.add(format!("{place}: add at least one request"));
        }
        let steps = journey.steps.iter().map(|s| prepare_step(s, place, &vars, &mut origins, &mut problems)).collect();
        if weight > 0.0 {
            journeys.push(ReadyJourney { name: journey.name.clone(), weight, steps });
        }
    }
    if journeys.is_empty() && !plan.journeys.is_empty() {
        problems.add("At least one scenario needs a weight above 0");
    }
    if !problems.0.is_empty() {
        return Err(problems.0);
    }
    Ok(Ready {
        plan,
        origins,
        vars,
        journeys,
        users: users as usize,
        ramp_up: Duration::from_secs_f64(ramp_up),
        duration: Duration::from_secs_f64(duration),
        timeout: Duration::from_secs_f64(timeout / 1000.0),
    })
}

fn prepare_step(step: &Step, place: &str, vars: &Vars, origins: &mut BTreeSet<String>, problems: &mut Problems) -> ReadyStep {
    let place = format!("{place} / {}", if step.name.trim().is_empty() { "unnamed request" } else { &step.name });
    if !METHODS.contains(&step.method.as_str()) {
        problems.add(format!("{place}: unknown method {}", step.method));
    }
    match step_origin(&step.url, vars) {
        Ok(origin) => {
            origins.insert(origin);
        }
        Err(why) => problems.add(format!("{place}: invalid URL, {why}")),
    }
    let statuses = parse_statuses(&step.expect_status).unwrap_or_else(|| {
        problems.add(format!("{place}: expected status should be a code such as 200, or several such as 200, 201"));
        None
    });
    let mut extract = Vec::new();
    for rule in &step.extract {
        let name = rule.name.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || "_.-".contains(c)) {
            problems.add(format!("{place}: an extracted value needs a variable name made of letters, digits, _ . or -"));
        }
        if rule.path.trim().is_empty() {
            problems.add(format!("{place}: the expression that extracts \"{name}\" is empty"));
        }
        let source = match rule.from.as_str() {
            "json" => Source::Json(rule.path.trim().to_string()),
            "header" => Source::Header(rule.path.trim().to_string()),
            "regex" => match Regex::new(&rule.path) {
                Ok(pattern) => Source::Pattern(pattern),
                Err(_) => {
                    problems.add(format!("{place}: \"{}\" is an invalid regex", rule.path));
                    continue;
                }
            },
            other => {
                problems.add(format!("{place}: unknown source {other}"));
                continue;
            }
        };
        extract.push((name.to_string(), source));
    }
    let think = problems.range(&format!("{place}: think time (ms)"), step.think_ms.or(Some(0.0)), 0.0, 600_000.0);
    ReadyStep {
        name: step.name.clone(),
        method: step.method.parse().unwrap_or(Method::GET),
        url: step.url.trim().to_string(),
        headers: step.headers.iter().filter(|h| !h.key.trim().is_empty()).cloned().collect(),
        body: step.body.clone(),
        statuses,
        extract,
        think: Duration::from_secs_f64(think / 1000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plan(step: serde_json::Value) -> Plan {
        serde_json::from_value(json!({
            "id": "p", "name": "Test",
            "journeys": [{ "name": "J", "weight": 1, "steps": [step] }],
            "variables": [{ "key": "base", "value": "https://api.example.com/v1" }, { "key": "host", "value": "b.example.com" }],
            "load": { "users": 1, "rampUpSec": 0, "durationSec": 1, "timeoutMs": 1000 },
        }))
        .unwrap()
    }
    fn step(url: &str) -> serde_json::Value {
        json!({ "name": "S", "method": "GET", "url": url })
    }
    fn problems(plan: Plan) -> String {
        prepare(plan).unwrap_err().join("; ")
    }

    #[test]
    fn finds_sites_through_variables_before_the_run() {
        for (url, origin) in [
            ("{{base}}/users/{{id}}", "https://api.example.com"),
            ("http://{{host}}:81/{{id}}", "http://b.example.com:81"),
            ("http://localhost?next=http://evil.com/", "http://localhost"),
            ("http://good.com@evil.com/x", "http://evil.com"),
        ] {
            assert_eq!(prepare(plan(step(url))).unwrap().origins, BTreeSet::from([origin.to_string()]), "{url}");
        }
    }

    #[test]
    fn lists_what_to_fix() {
        assert!(problems(plan(step("ftp://x/"))).contains("http://"));
        assert!(problems(plan(step(""))).contains("should look like"));
        assert!(problems(plan(step("http://{{fromReply}}/x"))).contains("Undefined variable"));
        assert!(problems(Plan::default()).contains("at least one scenario"));
        let mut p = plan(step("http://localhost/"));
        p.load.users = Some(501.0);
        assert!(problems(p.clone()).contains("Virtual users must be between 1 and 500"));
        p.load.users = Some(1.5);
        assert!(problems(p.clone()).contains("whole number"));
        p.load.users = None;
        assert!(problems(p.clone()).contains("Virtual users"));
        p.load.users = Some(1.0);
        p.load.ramp_up_sec = Some(5.0);
        assert!(problems(p).contains("Ramp-up"));
        let mut s = step("http://localhost/");
        s["expectStatus"] = json!("ok");
        s["extract"] = json!([{ "name": "a b", "from": "regex", "path": "(" }]);
        let text = problems(plan(s));
        assert!(text.contains("expected status") && text.contains("variable name") && text.contains("invalid regex"));
    }

    #[test]
    fn only_this_computer_counts_as_local() {
        for o in ["http://localhost:3000", "http://127.0.0.1", "http://127.9.9.9", "http://[::1]:80"] {
            assert!(is_local(o), "{o}");
        }
        for o in ["http://localhost.evil.com", "http://127.0.0.1.evil.com", "http://10.0.0.1", "http://0.0.0.0"] {
            assert!(!is_local(o), "{o}");
        }
    }
}
