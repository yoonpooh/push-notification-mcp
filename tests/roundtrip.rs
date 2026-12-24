use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rusqlite::{Connection, params};
use serde_json::{Value, json};

const LOGIN: &str = "tester@example.com";
const LOGIN_VARIABLE: &str = "PUSH_NOTIFICATION_TAILSCALE_LOGIN";
const DATABASE_VARIABLE: &str = "PUSH_NOTIFICATION_DATABASE";
const DEFAULT_DATABASE: &str = ".local/state/push-notification-mcp/notifications.sqlite3";

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "push-notification-mcp-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn command(&self, subcommand: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_push-notification-mcp"));
        command
            .arg(subcommand)
            .env("HOME", &self.0)
            .env("USERPROFILE", &self.0)
            .env_remove(LOGIN_VARIABLE)
            .env_remove(DATABASE_VARIABLE);
        command
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Receiver {
    process: Child,
    address: String,
}

impl Receiver {
    fn start(home: &Home, database: &Path) -> Self {
        let mut process = home
            .command("receiver")
            .arg("--database")
            .arg(database)
            .args(["--port", "0"])
            .env(LOGIN_VARIABLE, LOGIN)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(process.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line
            .trim()
            .strip_prefix("Listening on http://")
            .unwrap_or_else(|| panic!("receiver did not start: {line}"));
        assert!(address.starts_with("127.0.0.1:"));
        Self {
            address: address.to_owned(),
            process,
        }
    }

    fn send(&self, request: &[u8]) -> (u16, Value) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(request).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap())
    }

    fn get(&self, path: &str, login: &str) -> (u16, Value) {
        self.send(
            format!("GET {path} HTTP/1.1\r\nHost: test\r\nTailscale-User-Login: {login}\r\n\r\n")
                .as_bytes(),
        )
    }

    fn post(&self, login: &str, content_type: &str, body: &[u8]) -> (u16, Value) {
        let head = format!(
            "POST /notifications HTTP/1.1\r\nHost: test\r\nTailscale-User-Login: {login}\r\n\
             Content-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        self.send(&[head.as_bytes(), body].concat())
    }

    fn post_json(&self, body: &Value) -> (u16, Value) {
        self.post(LOGIN, "application/json", body.to_string().as_bytes())
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct McpClient {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    initialized: Value,
}

impl McpClient {
    fn start(command: &mut Command) -> Self {
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = Self {
            input: process.stdin.take().unwrap(),
            output: BufReader::new(process.stdout.take().unwrap()),
            process,
            initialized: Value::Null,
        };
        client.initialized = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}
            }),
        );
        client.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn write(&mut self, message: &Value) {
        writeln!(self.input, "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.write(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], 1);
        response["result"].clone()
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        assert_ne!(result["isError"], true, "{result}");
        let text = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(text).unwrap(),
            result["structuredContent"]
        );
        result["structuredContent"].clone()
    }

    fn call_error(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_owned()
    }

    fn listed_ids(&mut self, arguments: Value) -> Vec<i64> {
        ids(&self.call("list_notifications", arguments))
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn ids(page: &Value) -> Vec<i64> {
    let notifications = page["notifications"].as_array().unwrap();
    notifications
        .iter()
        .map(|row| row["id"].as_i64().unwrap())
        .collect()
}

/// Creates a database the way the Python release did.
fn create_python_database(path: &Path, rows: &[(&str, &str, &str, &str)]) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS notifications (
                id INTEGER PRIMARY KEY,
                received_at TEXT NOT NULL,
                app TEXT NOT NULL,
                title TEXT NOT NULL,
                body TEXT NOT NULL
            )",
        )
        .unwrap();
    for (received_at, app, title, body) in rows {
        connection
            .execute(
                "INSERT INTO notifications (received_at, app, title, body) VALUES (?, ?, ?, ?)",
                params![received_at, app, title, body],
            )
            .unwrap();
    }
}

fn check_round_trip(home: &Home, database: &Path, server: &mut Command) {
    let receiver = Receiver::start(home, database);
    assert_eq!(receiver.get("/healthz", LOGIN), (200, json!({"ok": true})));

    let mut stored = Vec::new();
    for mut notification in [
        json!({"app": "은행", "title": "입금 1,000원", "body": "첫 줄\n둘째 줄  끝 공백 "}),
        json!({"app": "Messenger", "title": "", "body": "emoji 🔔 \"quoted\" <b>&amp;"}),
        json!({"app": "Delivery", "title": "도착 예정", "body": ""}),
    ] {
        let (status, receipt) = receiver.post_json(&notification);
        assert_eq!(status, 201);
        notification["id"] = receipt["id"].clone();
        notification["received_at"] = receipt["received_at"].clone();
        stored.push(notification);
    }

    let mut client = McpClient::start(server);
    assert_eq!(
        client.initialized["serverInfo"]["name"],
        "Push Notification"
    );
    assert_eq!(
        client.call("get_connection_status", json!({})),
        json!({
            "available": true,
            "read_only": true,
            "notification_count": 3,
            "latest_received_at": stored[2]["received_at"]
        })
    );
    assert_eq!(
        client.call("list_notifications", json!({})),
        json!({
            "notifications": [stored[2], stored[1], stored[0]],
            "has_more": false,
            "next_cursor": null
        })
    );
    let found = client.call("search_notifications", json!({"query": "🔔"}));
    assert_eq!(found["notifications"], json!([stored[1]]));
    assert_eq!(
        client.call("get_notification", json!({"notification_id": 1})),
        stored[0]
    );
}

#[test]
fn round_trip_through_the_default_database() {
    let home = Home::new();
    check_round_trip(
        &home,
        &home.0.join(DEFAULT_DATABASE),
        &mut home.command("server"),
    );
}

#[test]
fn round_trip_through_a_custom_database() {
    let home = Home::new();
    let database = home.0.join("custom.sqlite3");
    check_round_trip(
        &home,
        &database,
        home.command("server").env(DATABASE_VARIABLE, &database),
    );
}

#[test]
fn receiver_rejects_other_accounts_and_invalid_requests() {
    let home = Home::new();
    let database = home.0.join("notifications.sqlite3");
    let receiver = Receiver::start(&home, &database);
    let valid = br#"{"app":"a","title":"t","body":"b"}"#;
    let json = "application/json";

    let forbidden = (403, json!({"error": "Tailscale account not allowed"}));
    assert_eq!(receiver.get("/healthz", "other@example.com"), forbidden);
    assert_eq!(receiver.post("other@example.com", json, valid), forbidden);
    assert_eq!(
        receiver.send(b"GET /healthz HTTP/1.1\r\nHost: test\r\n\r\n"),
        forbidden
    );
    assert_eq!(receiver.get("/notifications", LOGIN).0, 404);
    assert_eq!(receiver.post(LOGIN, "text/plain", valid).0, 415);
    assert_eq!(receiver.post(LOGIN, json, b"").0, 400);
    for body in [
        &b"{"[..],
        br#"["a","t","b"]"#,
        br#"{"title":"t"}"#,
        br#"{"app":" ","title":"t"}"#,
        br#"{"app":"a","title":" ","body":"\n"}"#,
        br#"{"app":"a","title":null,"body":"b"}"#,
        br#"{"app":1,"title":"t"}"#,
        b"{\"app\":\"a\",\"title\":\"\xff\"}",
    ] {
        let status = receiver.post(LOGIN, json, body).0;
        assert_eq!(status, 400, "{}", String::from_utf8_lossy(body));
    }

    let mut largest = br#"{"app":"a","body":""#.to_vec();
    largest.resize(64 * 1024 - 2, b'x');
    largest.extend(br#""}"#);
    assert_eq!(receiver.post(LOGIN, json, &largest).0, 201);
    let head = format!(
        "POST /notifications HTTP/1.1\r\nHost: test\r\nTailscale-User-Login: {LOGIN}\r\n\
         Content-Type: {json}\r\nContent-Length: {}\r\n\r\n",
        largest.len() + 1
    );
    assert_eq!(receiver.send(head.as_bytes()).0, 413);

    let count: i64 = Connection::open(&database)
        .unwrap()
        .query_row("SELECT count(*) FROM notifications", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn receiver_requires_an_allowed_account() {
    let home = Home::new();
    let database = home.0.join("notifications.sqlite3");
    let output = home
        .command("receiver")
        .arg("--database")
        .arg(&database)
        .env(LOGIN_VARIABLE, " ")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains(LOGIN_VARIABLE));
    assert!(!database.exists());
}

#[cfg(unix)]
#[test]
fn receiver_creates_files_only_the_owner_can_read() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::new();
    let database = home.0.join("new/state/notifications.sqlite3");
    let _receiver = Receiver::start(&home, &database);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&database), 0o600);
    assert_eq!(mode(database.parent().unwrap()), 0o700);
    assert_eq!(mode(&home.0.join("new")), 0o700);
}

#[test]
fn an_existing_database_is_filtered_paged_and_left_unchanged() {
    let home = Home::new();
    let database = home.0.join("notifications.sqlite3");
    create_python_database(
        &database,
        &[
            ("2024-12-31T14:59:59.999+00:00", "은행", "입금", "100%"),
            ("2024-12-31T15:00:00.000+00:00", "은행", "출금", "a_b"),
            ("2025-01-01T14:59:59.999+00:00", "Mail", "Title", "body"),
            ("2025-01-01T15:00:00.000+00:00", "Mail", "title", "입금"),
        ],
    );
    let before = fs::read(&database).unwrap();
    let receiver = Receiver::start(&home, &database);
    let mut client = McpClient::start(home.command("server").env(DATABASE_VARIABLE, &database));

    let page = client.call("list_notifications", json!({"limit": 3}));
    assert_eq!(
        (ids(&page), &page["has_more"], &page["next_cursor"]),
        (vec![4, 3, 2], &json!(true), &json!(2))
    );
    let page = client.call("list_notifications", json!({"limit": 3, "cursor": 2}));
    assert_eq!(
        (ids(&page), &page["has_more"], &page["next_cursor"]),
        (vec![1], &json!(false), &json!(null))
    );

    assert_eq!(
        client.listed_ids(json!({"since": "2025-01-01", "until": "2025-01-01"})),
        [3, 2]
    );
    assert_eq!(client.listed_ids(json!({"since": "2025-01-02"})), [4]);
    assert_eq!(client.listed_ids(json!({"until": "2024-12-31"})), [1]);
    assert_eq!(client.listed_ids(json!({"app": "은행"})), [2, 1]);
    assert!(client.listed_ids(json!({"app": "은"})).is_empty());
    for (query, expected) in [
        ("입금", vec![4, 1]),
        ("%", vec![1]),
        ("_", vec![2]),
        ("Title", vec![3]),
    ] {
        let found = client.call("search_notifications", json!({"query": query}));
        assert_eq!(ids(&found), expected, "{query}");
    }
    let found = client.call(
        "search_notifications",
        json!({"query": "입금", "app": "Mail", "since": "2025-01-01"}),
    );
    assert_eq!(ids(&found), [4]);

    assert_eq!(fs::read(&database).unwrap(), before);
    assert_eq!(
        receiver.post_json(&json!({"app": "new", "title": "t"})).1["id"],
        5
    );
    assert_eq!(client.listed_ids(json!({"limit": 1})), [5]);
}

#[test]
fn tools_are_read_only_and_reject_invalid_arguments() {
    let home = Home::new();
    let database = home.0.join("notifications.sqlite3");
    create_python_database(&database, &[]);
    let mut client = McpClient::start(home.command("server").env(DATABASE_VARIABLE, &database));

    let listed = client.request("tools/list", json!({}));
    let tools = listed["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "get_connection_status",
            "get_notification",
            "list_notifications",
            "search_notifications"
        ]
    );
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["destructiveHint"], false);
        assert_eq!(tool["outputSchema"]["type"], "object");
    }

    for arguments in [
        json!({"limit": 0}),
        json!({"limit": 51}),
        json!({"cursor": 0}),
        json!({"since": "2025-02-30"}),
        json!({"since": "2025-1-1"}),
        json!({"since": "2025-01-02", "until": "2025-01-01"}),
    ] {
        client.call_error("list_notifications", arguments);
    }
    client.call_error("search_notifications", json!({}));
    client.call_error("search_notifications", json!({"query": ""}));
    client.call_error("search_notifications", json!({"query": "🔔".repeat(501)}));
    client.call("search_notifications", json!({"query": "🔔".repeat(500)}));
    assert_eq!(
        client.call_error("get_notification", json!({"notification_id": 1})),
        "Notification not found."
    );
}

#[test]
fn server_reports_a_missing_database_without_creating_it() {
    let home = Home::new();
    let mut client = McpClient::start(&mut home.command("server"));
    assert_eq!(
        client.call("get_connection_status", json!({})),
        json!({"available": false, "read_only": true})
    );
    assert_eq!(
        client.call_error("list_notifications", json!({})),
        "The notification database could not be read."
    );
    assert!(!home.0.join(DEFAULT_DATABASE).exists());
}
