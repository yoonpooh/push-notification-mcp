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

This example uses [Automate](https://llamalab.com/automate/). It has not been tested on a phone.

1. Grant Automate notification access. Connect **Flow beginning** to [Notification posted](https://llamalab.com/automate/doc/block/notification_posted.html). Set **Proceed** to **When transition** and select one source app under **Package**.
2. Assign the output variables **Package** to `pkg`, **Title** to `ttl`, and **Message** to `msg`.
3. Connect **YES** to [HTTP request](https://llamalab.com/automate/doc/block/http_request.html). Set the URL to your `/notifications` endpoint, the method to `POST`, and the content type to `application/json`.
4. Switch the request body to expression mode. Use [jsonEncode](https://llamalab.com/automate/doc/function/json_encode.html) to preserve quotes and line breaks.

   ```text
   jsonEncode({"app": pkg, "title": ttl ? ttl : "", "body": msg ? msg : ""})
   ```

5. Connect **OK** on the request and **NO** on the notification block back to **Notification posted**. Start the flow. Updated notifications can produce duplicate entries.

## 3. Check the saved notification

Trigger a harmless notification in the selected app. A successful POST returns HTTP 201 with `id` and `received_at`.

Copy the server entry in [mcp.example.json](mcp.example.json) into your MCP client's configuration. Replace both paths with absolute paths to the Python executable and `server.py`. Restart the client. Ask it to call `list_notifications` and check the latest title.

Use `search_notifications` to find text and `get_notification` to read one entry by ID. If `get_connection_status` reports an unexpected count, check the database path. For a custom path, set `PUSH_NOTIFICATION_DATABASE` in the MCP server environment to the same file as `--database`.

## Test locally

The tests start a receiver and MCP server with a temporary database. They do not require a phone.

```sh
.venv/bin/python -m unittest discover -s tests
```
