import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

ROOT = Path(__file__).resolve().parent.parent
LOGIN = "tester@example.com"
NOTIFICATIONS = [
    {"app": "은행", "title": "입금 1,000원", "body": "첫 줄\n둘째 줄  끝 공백 "},
    {"app": "Messenger", "title": "", "body": "emoji 🔔 \"quoted\" <b>&amp;"},
    {"app": "Delivery", "title": "도착 예정", "body": ""},
]


def request(port, path, payload=None, login=LOGIN):
    data = None if payload is None else json.dumps(payload).encode()
    headers = {"Content-Type": "application/json", "Tailscale-User-Login": login}
    with urlopen(Request(f"http://127.0.0.1:{port}{path}", data, headers), timeout=5) as response:
        return response.status, json.load(response)


class RoundTripTest(unittest.IsolatedAsyncioTestCase):
    def start_receiver(self, database, login_variable):
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        process = subprocess.Popen(
            [sys.executable, str(ROOT / "receiver.py"),
             "--database", str(database), "--port", str(port)],
            env={"PATH": os.environ["PATH"], login_variable: LOGIN},
        )
        self.addCleanup(process.wait)
        self.addCleanup(process.terminate)
        for _ in range(100):
            try:
                self.assertEqual(request(port, "/healthz"), (200, {"ok": True}))
                return port
            except URLError:
                time.sleep(0.05)
        self.fail("receiver did not start")

    async def check(self, home, database, login_variable, server_env):
        port = self.start_receiver(database, login_variable)
        stored = []
        for notification in NOTIFICATIONS:
            status, saved = request(port, "/notifications", notification)
            self.assertEqual(status, 201)
            stored.append({**saved, **notification})
        with self.assertRaises(HTTPError) as rejected:
            request(port, "/notifications", NOTIFICATIONS[0], login="other@example.com")
        self.assertEqual(rejected.exception.code, 403)
        rejected.exception.close()

        parameters = StdioServerParameters(
            command=sys.executable, args=[str(ROOT / "server.py")],
            env={"HOME": str(home), **server_env},
        )
        async with stdio_client(parameters) as streams, ClientSession(*streams) as session:
            info = await session.initialize()
            self.assertEqual(info.serverInfo.name, "Push Notification")

            async def call(tool, **arguments):
                result = await session.call_tool(tool, arguments)
                self.assertFalse(result.isError, result.content)
                return result.structuredContent

            status = await call("get_connection_status")
            self.assertEqual(status["notification_count"], len(stored))
            page = await call("list_notifications")
            self.assertEqual(page["notifications"], stored[::-1])
            found = await call("search_notifications", query="🔔")
            self.assertEqual(found["notifications"], [stored[1]])
            self.assertEqual(await call("get_notification", notification_id=1), stored[0])

    async def test_default_database(self):
        with tempfile.TemporaryDirectory() as home:
            database = Path(home, ".local/state/push-notification-mcp/notifications.sqlite3")
            await self.check(home, database, "PUSH_NOTIFICATION_TAILSCALE_LOGIN", {})

    async def test_database_variable(self):
        with tempfile.TemporaryDirectory() as home:
            database = Path(home, "custom.sqlite3")
            await self.check(home, database, "PUSH_NOTIFICATION_TAILSCALE_LOGIN",
                             {"PUSH_NOTIFICATION_DATABASE": str(database)})


if __name__ == "__main__":
    unittest.main()
