//! The MCP server AI agents connect to. Only programs on this computer that have the access key get in.
use crate::engine::plan::Plan;
use crate::service::{Kind, Service};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT, WWW_AUTHENTICATE};
use hyper::{service::service_fn, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{tool, tool_handler, tool_router, ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::convert::Infallible;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

const MAX_REQUEST: usize = 1024 * 1024;
const MAX_NAME: usize = 40;
const MAX_CONNECTIONS: usize = 64;
/// For a connection that sends nothing, or only half a request.
const IDLE: Duration = Duration::from_secs(30);

const HOW_TO: &str = "OctoPancake runs HTTP load tests from this computer. The person sees everything you do in its window.

How to work:
1. Read an existing plan with get_plan, or create one with save_plan. Its reply lists validation problems to fix. None means the plan can run, not that its requests work.
2. Call debug_plan, then get_debug. It sends every request once and shows the responses. Fix the plan until all succeed.
3. Start small, for example 5 virtual users for 15 s, and set thresholds. Then raise the load step by step.
4. Call start_run, then get_run with waitSeconds 25 until it is over. Report p95 latency, error rate, throughput and the verdict.

Rules:
- Only test systems the person owns or is authorised to test. Never raise the load after errors without asking them.
- A host other than this machine needs the person's approval in the OctoPancake window. Tell them to look there. If they refuse, don't ask again.
- Values shown as •••• are hidden secrets. Send them back unchanged to keep them.
- One run and one debug run at a time.
- Plans that set a Host header can't be started by agents.

To try it out, use the sample server at http://localhost:4717: POST /login needs no body or credentials and returns {\"token\"}, GET /account needs that token as a Bearer header after /login (cookies are kept for you), GET /products needs nothing, and POST /checkout fails about 3% of the time on purpose.
Built-in variables: {{$user}} {{$iteration}} {{$uuid}} {{$timestamp}} {{$randomInt}}.";

pub struct Server {
    pub port: u16,
    stop: CancellationToken,
    tasks: TaskTracker,
}

impl Server {
    /// Ends every connection and frees the port.
    pub async fn close(self) {
        self.stop.cancel();
        self.tasks.close();
        self.tasks.wait().await;
    }
}

type Reply = Response<BoxBody<Bytes, Infallible>>;

fn refuse(status: StatusCode, text: &'static str) -> Reply {
    let mut reply = Response::new(Full::new(Bytes::from_static(text.as_bytes())).boxed());
    *reply.status_mut() = status;
    if status == StatusCode::UNAUTHORIZED {
        reply.headers_mut().insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    reply
}

/// Takes the same time wherever the first difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && std::hint::black_box(a.iter().zip(b).fold(0, |all, (x, y)| all | (x ^ y))) == 0
}

fn has_key(headers: &HeaderMap, key: &str) -> bool {
    let given = headers.get(AUTHORIZATION).and_then(|v| v.as_bytes().strip_prefix(b"Bearer "));
    !key.is_empty() && given.is_some_and(|given| same(given, key.as_bytes()))
}

/// Listens on this computer only. Port 0 picks a free one.
pub async fn serve(app: Arc<Service>, port: u16) -> std::io::Result<Server> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    let (stop, tasks) = (CancellationToken::new(), TaskTracker::new());
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_allowed_hosts([format!("127.0.0.1:{port}"), format!("localhost:{port}")])
        .enforce_origin_validation() // no web page may call it
        .with_max_request_body_bytes(MAX_REQUEST)
        .with_cancellation_token(stop.child_token());
    let tools = app.clone();
    let mcp = StreamableHttpService::new(move || Ok(Tools { app: tools.clone() }), Arc::new(LocalSessionManager::default()), config);
    let (stopped, connections) = (stop.clone(), tasks.clone());
    let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    tasks.spawn(async move {
        loop {
            let stream = tokio::select! {
                () = stopped.cancelled() => return,
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => stream,
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    }
                },
            };
            let Ok(place) = places.clone().try_acquire_owned() else { continue }; // full: hang up
            let (app, mcp, stopped) = (app.clone(), mcp.clone(), stopped.clone());
            connections.spawn(async move {
                let _place = place;
                let answer = service_fn(move |request: Request<Incoming>| {
                    let (app, mcp) = (app.clone(), mcp.clone());
                    async move {
                        Ok::<Reply, Infallible>(if !has_key(request.headers(), &app.key()) {
                            refuse(StatusCode::UNAUTHORIZED, "Wrong or missing access key. Copy the setup again from the Agents page in OctoPancake.")
                        } else if request.uri().path() != "/mcp" {
                            refuse(StatusCode::NOT_FOUND, "The address is /mcp")
                        } else {
                            mcp.handle(request).await
                        })
                    }
                });
                let connection = hyper::server::conn::http1::Builder::new().timer(TokioTimer::new()).header_read_timeout(IDLE).serve_connection(TokioIo::new(stream), answer);
                tokio::select! { () = stopped.cancelled() => {}, _ = connection => {} }
            });
        }
    });
    Ok(Server { port, stop, tasks })
}

/// The name the person sees. It comes from the agent, so only plain characters are kept.
fn plain_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric() || " -_.".contains(*c)).take(MAX_NAME).collect();
    match kept.trim().to_lowercase() {
        n if n.is_empty() || n == "rmcp" => "Agent".into(),
        n if n.starts_with("claude-code") || n.starts_with("claude code") => "Claude Code".into(),
        n if n.starts_with("codex") => "Codex".into(),
        _ => kept.trim().into(),
    }
}

fn agent_name(context: &RequestContext<RoleServer>) -> String {
    // Older clients only introduce themselves once, so fall back to the program name every request carries.
    let named = context.client_info().map(|info| plain_name(&info.name)).filter(|name| name != "Agent");
    named.unwrap_or_else(|| {
        let parts = context.extensions.get::<hyper::http::request::Parts>();
        let program = parts.and_then(|p| p.headers.get(USER_AGENT)).and_then(|v| v.to_str().ok()).unwrap_or_default();
        plain_name(program.split(['/', ' ']).next().unwrap_or_default())
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct PlanId {
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SavePlan {
    /// The whole plan. Anything left out is removed from an existing plan.
    plan: Plan,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct StartPlan {
    plan_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct GetDebug {
    id: String,
    /// Wait up to this many seconds, at most 25, for the status to change.
    #[serde(default)]
    wait_seconds: u8,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct GetRun {
    id: String,
    /// Wait up to this many seconds, at most 25, for the status to change.
    #[serde(default)]
    wait_seconds: u8,
    /// Also return the numbers for every second. Long.
    #[serde(default)]
    include_series: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ListRuns {
    /// Only runs of this plan.
    #[serde(default)]
    plan_id: Option<String>,
}

type Outcome = Result<CallToolResult, ErrorData>;

fn reply(result: Result<Value, String>) -> Outcome {
    Ok(match result {
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
        Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
    })
}

#[derive(Clone)]
struct Tools {
    app: Arc<Service>,
}

#[tool_router]
impl Tools {
    #[tool(description = "List the test plans.", annotations(read_only_hint = true))]
    async fn list_plans(&self) -> Outcome {
        reply(self.app.agent_plans())
    }

    #[tool(description = "Read a test plan. Values that look secret are shown as ••••.", annotations(read_only_hint = true))]
    async fn get_plan(&self, Parameters(input): Parameters<PlanId>) -> Outcome {
        reply(self.app.agent_plan(&input.id))
    }

    #[tool(
        description = "Create a test plan (leave out id), or replace one (send the whole plan as get_plan returned it, with your changes). Replies with its id, new version and any validation problems. An empty list means the plan can run; use debug_plan to check that its requests work.",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn save_plan(&self, Parameters(input): Parameters<SavePlan>, context: RequestContext<RoleServer>) -> Outcome {
        reply(self.app.agent_save(&agent_name(&context), input.plan))
    }

    #[tool(
        description = "Send every request of a plan once, to check that it works before any load. Returns an id for get_debug. A new host needs the person's approval first.",
        annotations(read_only_hint = false, open_world_hint = true)
    )]
    async fn debug_plan(&self, Parameters(input): Parameters<StartPlan>, context: RequestContext<RoleServer>) -> Outcome {
        reply(self.app.agent_start(&agent_name(&context), &input.plan_id, Kind::Debug).await)
    }

    #[tool(description = "Get the responses of a debug run. Kept for 10 minutes.", annotations(read_only_hint = true))]
    async fn get_debug(&self, Parameters(input): Parameters<GetDebug>) -> Outcome {
        reply(self.app.agent_debug(&input.id, Duration::from_secs(input.wait_seconds.into())).await)
    }

    #[tool(
        description = "Start a load test. Returns at once with an id for get_run. A new host needs the person's approval first. Only for systems the person owns or is authorised to test.",
        annotations(read_only_hint = false, destructive_hint = true, open_world_hint = true)
    )]
    async fn start_run(&self, Parameters(input): Parameters<StartPlan>, context: RequestContext<RoleServer>) -> Outcome {
        reply(self.app.agent_start(&agent_name(&context), &input.plan_id, Kind::Run).await)
    }

    #[tool(
        description = "Get a run: live numbers while it runs, the full result after. Latency is in ms. The verdict is pass or fail against the thresholds, none without thresholds or while running, unfinished if stopped early.",
        annotations(read_only_hint = true)
    )]
    async fn get_run(&self, Parameters(input): Parameters<GetRun>) -> Outcome {
        reply(self.app.agent_run(&input.id, Duration::from_secs(input.wait_seconds.into()), input.include_series).await)
    }

    #[tool(description = "Stop a run or debug run an agent started, or take back its approval question.", annotations(read_only_hint = false, destructive_hint = false))]
    async fn stop_run(&self, Parameters(input): Parameters<PlanId>) -> Outcome {
        reply(self.app.agent_stop(&input.id))
    }

    #[tool(description = "List finished runs, newest first, at most 50.", annotations(read_only_hint = true))]
    async fn list_runs(&self, Parameters(input): Parameters<ListRuns>) -> Outcome {
        reply(self.app.agent_runs(input.plan_id.as_deref()))
    }
}

#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(HOW_TO);
        info.server_info = Implementation::new("octopancake", env!("CARGO_PKG_VERSION"));
        info
    }
}
