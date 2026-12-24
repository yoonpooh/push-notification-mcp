use std::fs::{DirBuilder, OpenOptions};
use std::io;
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, named_params, params};
use schemars::JsonSchema;
use serde::Serialize;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS notifications (
        id INTEGER PRIMARY KEY,
        received_at TEXT NOT NULL,
        app TEXT NOT NULL,
        title TEXT NOT NULL,
        body TEXT NOT NULL
    )
";

pub struct NewNotification {
    pub app: String,
    pub title: String,
    pub body: String,
}

#[derive(Serialize)]
pub struct Receipt {
    pub id: i64,
    pub received_at: String,
}

#[derive(Serialize, JsonSchema)]
pub struct Notification {
    pub id: i64,
    pub received_at: String,
    pub app: String,
    pub title: String,
    pub body: String,
}

pub struct Filter {
    pub app: Option<String>,
    pub received_from: Option<DateTime<Utc>>,
    pub received_before: Option<DateTime<Utc>>,
    pub text: Option<String>,
    pub before_id: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
pub struct Summary {
    pub notification_count: i64,
    pub latest_received_at: Option<String>,
}

/// Creates the database, readable only by its owner, or leaves an existing one unchanged.
pub fn create(database: &Path) -> io::Result<()> {
    let mut directory = DirBuilder::new();
    let mut file = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        directory.mode(0o700);
        file.mode(0o600);
    }
    if let Some(parent) = database.parent() {
        directory.recursive(true).create(parent)?;
    }
    file.append(true).create(true).open(database)?;
    open(database, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|connection| connection.execute_batch(SCHEMA))
        .map_err(io::Error::other)
}

pub fn insert(database: &Path, notification: &NewNotification) -> rusqlite::Result<Receipt> {
    let received_at = timestamp(Utc::now());
    let connection = open(database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    connection.execute(
        "INSERT INTO notifications (received_at, app, title, body) VALUES (?, ?, ?, ?)",
        params![
            received_at,
            notification.app,
            notification.title,
            notification.body
        ],
    )?;
    Ok(Receipt {
        id: connection.last_insert_rowid(),
        received_at,
    })
}

pub fn summary(database: &Path) -> rusqlite::Result<Summary> {
    open_read_only(database)?.query_row(
        "SELECT count(*), max(received_at) FROM notifications",
        [],
        |row| {
            Ok(Summary {
                notification_count: row.get(0)?,
                latest_received_at: row.get(1)?,
            })
        },
    )
}

pub fn get(database: &Path, id: i64) -> rusqlite::Result<Option<Notification>> {
    open_read_only(database)?
        .query_row(
            "SELECT id, received_at, app, title, body FROM notifications WHERE id = ?",
            [id],
            read_notification,
        )
        .optional()
}

/// Returns up to `limit` matching notifications, newest first.
pub fn find(database: &Path, filter: &Filter, limit: i64) -> rusqlite::Result<Vec<Notification>> {
    open_read_only(database)?
        .prepare(
            "SELECT id, received_at, app, title, body FROM notifications
             WHERE id < ifnull(:before_id, 9223372036854775807)
               AND (:app IS NULL OR app = :app)
               AND (:received_from IS NULL OR received_at >= :received_from)
               AND (:received_before IS NULL OR received_at < :received_before)
               AND (:text IS NULL OR instr(title, :text) > 0 OR instr(body, :text) > 0)
             ORDER BY id DESC LIMIT :limit",
        )?
        .query_map(
            named_params! {
                ":before_id": filter.before_id,
                ":app": filter.app,
                ":received_from": filter.received_from.map(timestamp),
                ":received_before": filter.received_before.map(timestamp),
                ":text": filter.text,
                ":limit": limit,
            },
            read_notification,
        )?
        .collect()
}

fn open(database: &Path, access: OpenFlags) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(database, access | OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

fn open_read_only(database: &Path) -> rusqlite::Result<Connection> {
    open(database, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn read_notification(row: &Row) -> rusqlite::Result<Notification> {
    Ok(Notification {
        id: row.get(0)?,
        received_at: row.get(1)?,
        app: row.get(2)?,
        title: row.get(3)?,
        body: row.get(4)?,
    })
}

/// Formats every stored and compared time alike, because SQLite compares them as text.
fn timestamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, false)
}
