import argparse
import json
import os
import sqlite3
from contextlib import closing
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MAX_BODY_BYTES = 64 * 1024


class Receiver(ThreadingHTTPServer):
    def __init__(self, port, db_path, allowed_login):
        self.db_path = db_path
        self.allowed_login = allowed_login
        super().__init__(("127.0.0.1", port), NotificationHandler)

    def get_request(self):
        connection, address = super().get_request()
        connection.settimeout(10)
        return connection, address


class NotificationHandler(BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        pass

    def reply(self, status, value):
        body = json.dumps(value).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def authorized(self):
        # Serve supplies this header. The receiver listens only on loopback.
        if self.headers.get("Tailscale-User-Login") == self.server.allowed_login:
            return True
        self.reply(403, {"error": "Tailscale account not allowed"})
        return False

    def do_GET(self):
        if not self.authorized():
            return
        if self.path == "/healthz":
            self.reply(200, {"ok": True})
        else:
            self.reply(404, {"error": "not found"})

    def do_POST(self):
        if not self.authorized():
            return
        if self.path != "/notifications":
            self.reply(404, {"error": "not found"})
            return
        if self.headers.get_content_type() != "application/json":
            self.reply(415, {"error": "expected application/json"})
            return

        try:
            length = int(self.headers.get("Content-Length", "0"))
            if length <= 0:
                raise ValueError
        except ValueError:
            self.reply(400, {"error": "invalid Content-Length"})
            return
        if length > MAX_BODY_BYTES:
            self.reply(413, {"error": "notification exceeds 64 KiB"})
            return

        try:
            payload = json.loads(self.rfile.read(length).decode("utf-8"))
            if not isinstance(payload, dict):
                raise ValueError
            app = payload.get("app")
            title = payload.get("title", "")
            body = payload.get("body", "")
            if not all(isinstance(value, str) for value in (app, title, body)):
                raise ValueError
            if not app.strip() or not (title.strip() or body.strip()):
                raise ValueError
            for value in (app, title, body):
                value.encode("utf-8")
        except ValueError:
            self.reply(400, {"error": "send a text app and a nonempty title or body"})
            return

        received_at = datetime.now(timezone.utc).isoformat(timespec="milliseconds")
        with closing(sqlite3.connect(self.server.db_path)) as connection, connection:
            row = connection.execute(
                "INSERT INTO notifications (received_at, app, title, body) VALUES (?, ?, ?, ?)",
                (received_at, app, title, body),
            )
            notification_id = row.lastrowid
        self.reply(201, {"id": notification_id, "received_at": received_at})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--database", type=Path, required=True)
    parser.add_argument("--port", type=int, default=18783)
    args = parser.parse_args()
    allowed_login = os.environ.get("PUSH_NOTIFICATION_TAILSCALE_LOGIN", "").strip()
    if not allowed_login:
        parser.error("PUSH_NOTIFICATION_TAILSCALE_LOGIN must name the allowed Tailscale account")

    os.umask(0o077)
    args.database.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    with closing(sqlite3.connect(args.database)) as connection:
        connection.execute("""
            CREATE TABLE IF NOT EXISTS notifications (
                id INTEGER PRIMARY KEY,
                received_at TEXT NOT NULL,
                app TEXT NOT NULL,
                title TEXT NOT NULL,
                body TEXT NOT NULL
            )
        """)
        connection.commit()
    with Receiver(args.port, args.database, allowed_login) as server:
        server.serve_forever()


if __name__ == "__main__":
    main()
