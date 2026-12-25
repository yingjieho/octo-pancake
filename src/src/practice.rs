//! A small pretend shop on this computer, so people can try the app safely.
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderMap, AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use hyper::{service::service_fn, Request, Response};
use hyper_util::rt::TokioIo;
use std::convert::Infallible;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;

pub const PORT: u16 = 4717;
const KEEP: usize = 1000;

#[derive(Debug)]
pub struct Seen {
    pub path: String,
    pub headers: HeaderMap,
    pub body: String,
}

/// What reached the server. The tests read it.
#[derive(Default)]
pub struct Log {
    pub seen: Mutex<Vec<Seen>>,
    pub open: AtomicUsize,
    pub peak: AtomicUsize,
}

pub struct Practice {
    pub port: u16,
    pub log: Arc<Log>,
}

/// Starts the server on this computer only. Port 0 picks a free one.
pub async fn start(port: u16) -> std::io::Result<Practice> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    let log = Arc::new(Log::default());
    let shared = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let log = shared.clone();
            tokio::spawn(async move {
                log.peak.fetch_max(log.open.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                let answer = service_fn(|request| answer(request, log.clone()));
                // A visitor hanging up is normal here.
                let _ = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), answer).await;
                log.open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Ok(Practice { port, log })
}

fn json(status: u16, body: &'static str) -> Response<Full<Bytes>> {
    let mut reply = Response::new(Full::new(Bytes::from_static(body.as_bytes())));
    *reply.status_mut() = hyper::StatusCode::from_u16(status).unwrap_or_default();
    reply.headers_mut().insert(CONTENT_TYPE, hyper::header::HeaderValue::from_static("application/json"));
    reply
}

async fn answer(request: Request<Incoming>, log: Arc<Log>) -> Result<Response<Full<Bytes>>, Infallible> {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_string();
    let body = body.collect().await.map(|b| b.to_bytes()).unwrap_or_default();
    let has = |name, value: &str| parts.headers.get(name).is_some_and(|v| v == value);
    let signed_in = has(AUTHORIZATION, "Bearer practice-token") && has(COOKIE, "session=s1");
    {
        let mut seen = log.seen.lock().unwrap_or_else(|p| p.into_inner());
        if seen.len() < KEEP {
            seen.push(Seen { path: path.clone(), headers: parts.headers.clone(), body: String::from_utf8_lossy(&body).into_owned() });
        }
    }
    let wait = |ms| tokio::time::sleep(Duration::from_millis(ms));
    Ok(match path.as_str() {
        "/login" => {
            wait(fastrand::u64(15..40)).await;
            let mut reply = json(200, r#"{"token":"practice-token","user":{"id":7,"name":"Sam"}}"#);
            reply.headers_mut().insert(SET_COOKIE, hyper::header::HeaderValue::from_static("session=s1; Path=/"));
            reply
        }
        "/account" if signed_in => json(200, r#"{"ok":true}"#),
        "/account" => json(401, r#"{"error":"Please sign in"}"#),
        "/products" => {
            wait(fastrand::u64(20..90)).await;
            json(200, r#"{"items":[{"id":1,"name":"Blueberry stack"},{"id":2,"name":"Maple stack"}]}"#)
        }
        "/checkout" if fastrand::u8(0..100) < 3 => json(503, r#"{"error":"The kitchen is busy"}"#),
        "/checkout" => {
            wait(fastrand::u64(40..160)).await;
            json(200, r#"{"order":"ready"}"#)
        }
        "/slow" => {
            let ms = parts.uri.query().and_then(|q| q.strip_prefix("ms=")).and_then(|v| v.parse().ok()).unwrap_or(300);
            wait(ms).await;
            json(200, r#"{"ok":true}"#)
        }
        "/broken" => json(500, r#"{"ok":false}"#),
        _ => json(200, r#"{"ok":true}"#),
    })
}
