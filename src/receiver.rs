use std::convert::Infallible;
use std::error::Error;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::time::timeout;

use crate::store::{self, NewNotification};

const LOGIN_VARIABLE: &str = "PUSH_NOTIFICATION_TAILSCALE_LOGIN";
const LOGIN_HEADER: &str = "Tailscale-User-Login";
const MAX_BODY_BYTES: u64 = 64 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);

type Reply = Response<Full<Bytes>>;

struct Receiver {
    database: PathBuf,
    allowed_login: String,
}

struct Rejection(StatusCode, &'static str);

pub async fn run(database: PathBuf, port: u16) -> Result<(), Box<dyn Error>> {
    let allowed_login = std::env::var(LOGIN_VARIABLE)
        .map(|login| login.trim().to_owned())
        .ok()
        .filter(|login| !login.is_empty())
        .ok_or_else(|| format!("{LOGIN_VARIABLE} must name the allowed Tailscale account"))?;
    store::create(&database)
        .map_err(|error| format!("cannot open database {}: {error}", database.display()))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|error| format!("cannot listen on port {port}: {error}"))?;
    eprintln!("Listening on http://{}", listener.local_addr()?);

    let receiver = Arc::new(Receiver {
        database,
        allowed_login,
    });
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                eprintln!("cannot accept a connection: {error}");
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let receiver = receiver.clone();
        let service = service_fn(move |request| {
            let receiver = receiver.clone();
            async move { Ok::<_, Infallible>(receiver.respond(request).await) }
        });
        tokio::spawn(
            http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(READ_TIMEOUT)
                .keep_alive(false)
                .serve_connection(TokioIo::new(stream), service),
        );
    }
}

impl Receiver {
    async fn respond(&self, request: Request<Incoming>) -> Reply {
        self.handle(request)
            .await
            .unwrap_or_else(|Rejection(status, message)| reply(status, &json!({"error": message})))
    }

    async fn handle(&self, request: Request<Incoming>) -> Result<Reply, Rejection> {
        // Tailscale Serve sets this header and removes any copy the client sent.
        let login = request.headers().get(LOGIN_HEADER);
        if login.map(HeaderValue::as_bytes) != Some(self.allowed_login.as_bytes()) {
            return Err(Rejection(
                StatusCode::FORBIDDEN,
                "Tailscale account not allowed",
            ));
        }
        let target = request.uri().to_string();
        match (request.method(), target.trim_start_matches('/')) {
            (&Method::GET, "healthz") => Ok(reply(StatusCode::OK, &json!({"ok": true}))),
            (&Method::POST, "notifications") => self.store(request).await,
            (&Method::GET | &Method::POST, _) => Err(Rejection(StatusCode::NOT_FOUND, "not found")),
            _ => Err(Rejection(StatusCode::NOT_IMPLEMENTED, "unsupported method")),
        }
    }

    async fn store(&self, request: Request<Incoming>) -> Result<Reply, Rejection> {
        check_headers(request.headers())?;
        let body = read_body(request.into_body()).await?;
        let notification = parse_notification(&body).ok_or(Rejection(
            StatusCode::BAD_REQUEST,
            "send a text app and a nonempty title or body",
        ))?;
        let database = self.database.clone();
        let receipt = tokio::task::spawn_blocking(move || store::insert(&database, &notification))
            .await
            .map_err(|error| storage_failure(&error))?
            .map_err(|error| storage_failure(&error))?;
        Ok(reply(StatusCode::CREATED, &receipt))
    }
}

fn check_headers(headers: &HeaderMap) -> Result<(), Rejection> {
    let media_type = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next());
    if !media_type.is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json")) {
        return Err(Rejection(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "expected application/json",
        ));
    }
    let length: u64 = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse().ok())
        .filter(|length| *length > 0)
        .ok_or(Rejection(StatusCode::BAD_REQUEST, "invalid Content-Length"))?;
    if length > MAX_BODY_BYTES {
        return Err(Rejection(
            StatusCode::PAYLOAD_TOO_LARGE,
            "notification exceeds 64 KiB",
        ));
    }
    Ok(())
}

/// Reads a body whose size `check_headers` has bounded. The timeout restarts with each chunk.
async fn read_body(mut body: Incoming) -> Result<Vec<u8>, Rejection> {
    let mut bytes = Vec::new();
    loop {
        match timeout(READ_TIMEOUT, body.frame()).await {
            Ok(Some(Ok(frame))) => bytes.extend(frame.into_data().unwrap_or_default()),
            Ok(None) => return Ok(bytes),
            Ok(Some(Err(_))) => {
                return Err(Rejection(StatusCode::BAD_REQUEST, "incomplete body"));
            }
            Err(_) => return Err(Rejection(StatusCode::REQUEST_TIMEOUT, "body timed out")),
        }
    }
}

fn parse_notification(body: &[u8]) -> Option<NewNotification> {
    let mut fields: Map<String, Value> = serde_json::from_slice(body).ok()?;
    let mut text = |key| match fields.remove(key) {
        Some(Value::String(text)) => Some(text),
        Some(_) => None,
        None => Some(String::new()),
    };
    let notification = NewNotification {
        app: text("app")?,
        title: text("title")?,
        body: text("body")?,
    };
    let is_blank = |text: &str| text.trim().is_empty();
    let is_empty = is_blank(&notification.title) && is_blank(&notification.body);
    (!is_blank(&notification.app) && !is_empty).then_some(notification)
}

fn storage_failure(error: &dyn Error) -> Rejection {
    eprintln!("cannot store a notification: {error}");
    Rejection(
        StatusCode::INTERNAL_SERVER_ERROR,
        "the notification could not be stored",
    )
}

fn reply(status: StatusCode, value: &impl Serialize) -> Reply {
    let body = serde_json::to_vec(value).expect("replies serialize to JSON");
    let mut response = Response::new(Full::new(body.into()));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}
