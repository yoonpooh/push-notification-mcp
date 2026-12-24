# Push Notification MCP

English · [한국어](README.ko.md)

Save selected phone notifications to SQLite on your computer. Ask your AI assistant, "Which delivery or appointment alerts need my attention today?"

Your phone sends each alert over Tailscale to `push-notification-mcp receiver`. Your MCP client starts `push-notification-mcp server`, which reads the saved text. It only sees notifications your phone forwards. Both commands are in one executable file.

## 1. Install the program

Download the file for your computer from [GitHub Releases](https://github.com/yoonpooh/push-notification-mcp/releases/latest).

| Computer | File |
| --- | --- |
| Mac with Apple silicon | `push-notification-mcp-macos-arm64.tar.gz` |
| Mac with an Intel processor | `push-notification-mcp-macos-x64.tar.gz` |
| Linux x64 | `push-notification-mcp-linux-x64.tar.gz` |
| Windows x64 | `push-notification-mcp-windows-x64.zip` |

On macOS or Linux, run these commands with the file name for your computer. The third command checks the download against `SHA256SUMS`.

```sh
curl -LO https://github.com/yoonpooh/push-notification-mcp/releases/latest/download/push-notification-mcp-macos-arm64.tar.gz
curl -LO https://github.com/yoonpooh/push-notification-mcp/releases/latest/download/SHA256SUMS
shasum -a 256 --check --ignore-missing SHA256SUMS
tar -xzf push-notification-mcp-macos-arm64.tar.gz
mkdir -p ~/.local/bin
mv push-notification-mcp ~/.local/bin/
```

The macOS program is not notarized by Apple. macOS blocks it if you download it with a browser, so use `curl`. On Windows, compare the `Get-FileHash` output for the ZIP file with `SHA256SUMS`, and then extract the file.

## 2. Start the receiver

Sign in to Tailscale on both devices with the same account. Replace `you@example.com` with that account's login.

```sh
PUSH_NOTIFICATION_TAILSCALE_LOGIN=you@example.com ~/.local/bin/push-notification-mcp receiver \
  --database ~/.local/state/push-notification-mcp/notifications.sqlite3
```

On Windows, run the receiver in PowerShell:

```powershell
$env:PUSH_NOTIFICATION_TAILSCALE_LOGIN = "you@example.com"
.\push-notification-mcp.exe receiver --database "$HOME\.local\state\push-notification-mcp\notifications.sqlite3"
```

If you used the Python version, stop its receiver and pass the same `--database` path. The new receiver keeps your saved notifications, and your phone settings stay the same.

Keep the receiver running. In another terminal, check that port 8444 is free in [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve). Choose another HTTPS port if needed.

```sh
tailscale serve status
tailscale serve --bg --https=8444 http://127.0.0.1:18783
```

On your phone, open the HTTPS address that Serve prints with `/healthz` appended. Expect `{"ok":true}`. If you get 403, check the phone's Tailscale login. Serve supplies the `Tailscale-User-Login` header. Keep the receiver on loopback.

## 3. Forward an alert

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

## 4. Check the saved notification

Trigger a harmless notification in the selected app. A successful POST returns HTTP 201 with `id` and `received_at`.

Copy the server entry in [mcp.example.json](mcp.example.json) into your MCP client's configuration. Replace the `command` path with the absolute path to `push-notification-mcp`. On Windows, include `.exe` and write each backslash as `\\`. Restart the client. Ask it to call `list_notifications` and check the latest title.

Use `search_notifications` to find text and `get_notification` to read one entry by ID. If `get_connection_status` reports an unexpected count, check the database path. For a custom path, set `PUSH_NOTIFICATION_DATABASE` in the MCP server environment to the same file as `--database`.

## Build and test

Install [Rust](https://rust-lang.org/tools/install/) and a C compiler. The tests start a receiver and MCP server with a temporary database. They do not require a phone.

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

`cargo build --release --locked` writes the program to `target/release/`.

## Release a version

1. Set `version` in `Cargo.toml`. Run `cargo check` to update `Cargo.lock`, and merge both files.
2. Push a tag with the same version, such as `v0.2.0`. The [Release workflow](.github/workflows/release.yml) tests each build and creates a draft release with four archives and `SHA256SUMS`.
3. Check the draft on GitHub and publish it.
