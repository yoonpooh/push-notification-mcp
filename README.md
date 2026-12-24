# Push Notification MCP

English · [한국어](README.ko.md)

Save selected phone notifications to SQLite on your Mac. Ask your AI assistant, "Which delivery or appointment alerts need my attention today?"

Your phone sends each alert to `receiver.py` over Tailscale. The local MCP server reads the saved text. It only sees notifications your phone forwards.

## 1. Start the receiver

Install Python 3.12 or later and [uv](https://docs.astral.sh/uv/). Sign in to Tailscale on both devices with the same account. Replace `you@example.com` with that account's login.

```sh
git clone https://github.com/yoonpooh/push-notification-mcp.git
cd push-notification-mcp
uv sync --locked
PUSH_NOTIFICATION_TAILSCALE_LOGIN=you@example.com .venv/bin/python receiver.py \
  --database ~/.local/state/push-notification-mcp/notifications.sqlite3
```

Keep the receiver running. In another terminal, check that port 8444 is free in [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve). Choose another HTTPS port if needed.

```sh
tailscale serve status
tailscale serve --bg --https=8444 http://127.0.0.1:18783
```

On your phone, open the HTTPS address that Serve prints with `/healthz` appended. Expect `{"ok":true}`. If you get 403, check the phone's Tailscale login. Serve supplies the `Tailscale-User-Login` header. Keep the receiver on loopback.

## 2. Forward an alert

**Choose apps carefully.** The database stores notification text in plain text. Your MCP client can send retrieved text to its AI provider. Exclude apps that display verification codes or private messages. Treat notification content as untrusted data.

Use the same HTTPS address with `/notifications` in place of `/healthz`. Send a JSON object of up to 64 KiB. Include a nonempty `app` and at least one of `title` or `body` as nonempty text.

```json
{"app":"Delivery","title":"Parcel delivered","body":"At your front door"}
```

### iPhone with Shortcuts

1. In Shortcuts, [add an automation](https://support.apple.com/guide/shortcuts/add-automations-apdfbdbd7123/ios) with the notification trigger. Select the source apps. This requires a version of Shortcuts that offers this trigger.
2. Add **Get Contents of URL**. Enter your `/notifications` URL. Set the method to **POST** and the request body to **JSON**.
3. Add three text fields. For each value, select the corresponding property of the notification trigger output.

   | JSON key | Notification property |
   | --- | --- |
   | `app` | App |
   | `title` | Title |
   | `body` | Body |

4. Choose **Run Immediately** and save. Allow network access to the receiver if prompted.

### Android with Automate

We sent one Samsung Clock stopwatch notification from a Galaxy S21 with [Automate](https://llamalab.com/automate/) and retrieved it through MCP. Android grants access to all notifications. Use the **Package** filter to limit what the flow sends.

1. Tap **+** to create a flow. Drag **GO** on **Flow beginning** to **IN** on [Notification posted?](https://llamalab.com/automate/doc/block/notification_posted.html).
2. Keep **Proceed** set to **When transition**. Pick one app under **Package**. To test Samsung Clock, tap **fx** and enter `"com.sec.android.app.clockpackage"` with the quotes.
3. Under **Output variables**, set **Posted package** to `pkg`, **Title** to `ttl`, and **Message** to `msg`. Save the block.
4. Connect **YES** to **IN** on [HTTP request](https://llamalab.com/automate/doc/block/http_request.html). Enter the full HTTPS address ending in `/notifications` under **Request URL**. Set **Request method** to **POST** and **Request content type** to **JSON**.
5. Paste this [expression](https://llamalab.com/automate/doc/function/json_encode.html) into **Request content body** and save the block.

   ```text
   jsonEncode({"app": pkg, "title": ttl ? ttl : "", "body": msg ? msg : ""})
   ```

6. Under **Privileges**, enable **access notifications and Do Not Disturb settings**. Tap **START**. This test worked without access to all files.
7. Start the stopwatch in Samsung Clock and return to the home screen. The flow stops after one request. If the request times out, check Tailscale and `/healthz` on your phone. Restart the flow and trigger a new alert.

For continuous use, connect **OK** on **HTTP request** and **NO** on **Notification posted?** back to **IN** on the notification block. Updates can create duplicate entries. If you only wanted to test the flow, revoke Automate's notification access in Android settings.

## 3. Check the saved notification

Trigger a harmless notification in the selected app. A successful POST returns HTTP 201 with `id` and `received_at`.

Copy the server entry in [mcp.example.json](mcp.example.json) into your MCP client's configuration. Replace both paths with absolute paths to the Python executable and `server.py`. Restart the client. Ask it to call `list_notifications` and check the latest title.

Use `search_notifications` to find text and `get_notification` to read one entry by ID. If `get_connection_status` reports an unexpected count, check the database path. For a custom path, set `PUSH_NOTIFICATION_DATABASE` in the MCP server environment to the same file as `--database`.

## Test locally

The tests start a receiver and MCP server with a temporary database. They do not require a phone.

```sh
.venv/bin/python -m unittest discover -s tests
```
