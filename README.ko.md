# Push Notification MCP

[English](README.md) · 한국어

휴대폰에서 선택한 앱의 알림을 내 컴퓨터의 SQLite에 저장합니다. AI에게 "오늘 온 배송이나 예약 알림 중에 내가 챙길 게 있어?"라고 물어보세요.

휴대폰이 Tailscale을 통해 알림을 `push-notification-mcp receiver`로 보냅니다. MCP 클라이언트는 `push-notification-mcp server`를 실행해 저장된 알림을 읽습니다. 휴대폰에서 보낸 알림만 읽을 수 있습니다. 두 명령은 실행 파일 하나에 들어 있습니다.

## 1. 설치하기

[GitHub Releases](https://github.com/yoonpooh/push-notification-mcp/releases/latest)에서 컴퓨터에 맞는 파일을 받으세요.

| 컴퓨터 | 파일 |
| --- | --- |
| Apple Silicon Mac | `push-notification-mcp-macos-arm64.tar.gz` |
| Intel Mac | `push-notification-mcp-macos-x64.tar.gz` |
| Linux x64 | `push-notification-mcp-linux-x64.tar.gz` |
| Windows x64 | `push-notification-mcp-windows-x64.zip` |

macOS와 Linux에서는 파일 이름을 컴퓨터에 맞게 바꿔 다음 명령을 실행하세요. 세 번째 명령은 받은 파일을 `SHA256SUMS`와 대조합니다.

```sh
curl -LO https://github.com/yoonpooh/push-notification-mcp/releases/latest/download/push-notification-mcp-macos-arm64.tar.gz
curl -LO https://github.com/yoonpooh/push-notification-mcp/releases/latest/download/SHA256SUMS
shasum -a 256 --check --ignore-missing SHA256SUMS
tar -xzf push-notification-mcp-macos-arm64.tar.gz
mkdir -p ~/.local/bin
mv push-notification-mcp ~/.local/bin/
```

macOS용 실행 파일은 Apple 공증을 받지 않았습니다. 브라우저로 받으면 macOS가 실행을 막으므로 `curl`로 받으세요. Windows에서는 ZIP 파일의 `Get-FileHash` 결과를 `SHA256SUMS`와 비교한 뒤 압축을 푸세요.

## 2. 수신기 실행하기

컴퓨터와 휴대폰에서 같은 계정으로 Tailscale에 로그인하세요. 아래 `you@example.com`을 해당 계정의 로그인 주소로 바꾸세요.

```sh
PUSH_NOTIFICATION_TAILSCALE_LOGIN=you@example.com ~/.local/bin/push-notification-mcp receiver \
  --database ~/.local/state/push-notification-mcp/notifications.sqlite3
```

Windows에서는 PowerShell에서 실행하세요.

```powershell
$env:PUSH_NOTIFICATION_TAILSCALE_LOGIN = "you@example.com"
.\push-notification-mcp.exe receiver --database "$HOME\.local\state\push-notification-mcp\notifications.sqlite3"
```

Python 버전을 쓰고 있었다면 기존 수신기를 끄고 같은 `--database` 경로를 지정하세요. 저장된 알림이 그대로 유지되고 휴대폰 설정도 바꿀 필요가 없습니다.

수신기를 켜 둔 채 다른 터미널에서 [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve)의 설정을 확인하세요. 이미 8444 포트를 쓰고 있다면 두 번째 명령에서 다른 HTTPS 포트를 선택하세요.

```sh
tailscale serve status
tailscale serve --bg --https=8444 http://127.0.0.1:18783
```

Serve가 출력한 HTTPS 주소 끝에 `/healthz`를 붙여 휴대폰에서 여세요. `{"ok":true}`가 나오면 연결된 상태입니다. 403이 나오면 휴대폰의 Tailscale 로그인 계정을 확인하세요. Serve가 `Tailscale-User-Login` 헤더를 붙이므로 수신기는 로컬 주소로만 열어 두세요.

## 3. 휴대폰에서 알림 보내기

**전달할 앱을 먼저 고르세요.** 알림 내용은 DB에 평문으로 저장됩니다. MCP 클라이언트는 조회한 내용을 AI 제공업체에 보낼 수 있습니다. 인증번호나 사적인 메시지가 표시되는 앱은 제외하세요. 알림에 적힌 지시를 AI가 그대로 실행하지 않도록 주의하세요.

앞에서 확인한 HTTPS 주소의 `/healthz`를 `/notifications`로 바꾸세요. 요청 본문은 최대 64 KiB인 JSON 객체입니다. `app`은 필수이며 `title`과 `body` 중 하나 이상에 텍스트가 있어야 합니다.

```json
{"app":"Delivery","title":"Parcel delivered","body":"At your front door"}
```

### iPhone 단축어

1. 단축어에서 [자동화를 추가](https://support.apple.com/ko-kr/guide/shortcuts/add-automations-apdfbdbd7123/ios)하고 알림을 받을 때 실행하도록 설정하세요. 알림을 전달할 앱을 선택하세요. 알림 트리거를 지원하는 단축어 버전이 필요합니다.
2. **URL 콘텐츠 가져오기** 동작에 `/notifications` 주소를 입력하세요. 방법은 **POST**, 요청 본문은 **JSON**으로 지정하세요.
3. 텍스트 필드 세 개를 추가하세요. 각 값에는 알림 트리거에서 받은 변수의 해당 속성을 선택하세요.

   | JSON 키 | 알림 속성 |
   | --- | --- |
   | `app` | 앱(App) |
   | `title` | 제목(Title) |
   | `body` | 본문(Body) |

4. **즉시 실행**을 선택하고 저장하세요. 수신기 주소로 연결할 때 권한을 요청하면 허용하세요.

### Android Automate

Galaxy S21에서 [Automate](https://llamalab.com/automate/)로 삼성 시계의 스톱워치 알림 한 건을 보내고 MCP로 조회했습니다. Android의 알림 접근 권한은 모든 알림에 적용됩니다. 아래 **Package** 설정으로 전송할 앱을 제한하세요.

1. Automate에서 **+**로 플로를 만드세요. **Flow beginning**의 **GO**를 [Notification posted?](https://llamalab.com/automate/doc/block/notification_posted.html)의 **IN**으로 드래그하세요.
2. **Proceed**는 **When transition**으로 두세요. **Package**에서 앱 하나를 고르세요. 삼성 시계로 테스트하려면 **fx**를 눌러 따옴표를 포함한 `"com.sec.android.app.clockpackage"`를 입력하세요.
3. **Output variables**에서 **Posted package**에 `pkg`, **Title**에 `ttl`, **Message**에 `msg`를 입력하고 저장하세요.
4. **YES**를 [HTTP request](https://llamalab.com/automate/doc/block/http_request.html)의 **IN**에 연결하세요. **Request URL**에 HTTPS 주소 전체를 입력하세요. 경로는 `/notifications`입니다. **Request method**는 **POST**, **Request content type**은 **JSON**을 선택하세요.
5. **Request content body**에 다음 [표현식](https://llamalab.com/automate/doc/function/json_encode.html)을 입력하고 저장하세요.

   ```text
   jsonEncode({"app": pkg, "title": ttl ? ttl : "", "body": msg ? msg : ""})
   ```

6. 플로 화면의 **Privileges**에서 **access notifications and Do Not Disturb settings**를 허용하세요. **START**를 누르세요. 이번 테스트에는 모든 파일 접근 권한이 필요하지 않았습니다.
7. 삼성 시계에서 스톱워치를 시작하고 홈 화면으로 나가세요. 알림 한 건을 전송하면 플로가 멈춥니다. 연결 시간이 초과되면 휴대폰의 Tailscale 연결과 `/healthz` 응답을 확인한 뒤 플로를 다시 시작하고 새 알림을 발생시키세요.

계속 수신하려면 **HTTP request**의 **OK**와 **Notification posted?**의 **NO**를 알림 블록의 **IN**에 다시 연결하세요. 같은 알림이 갱신되면 중복 저장될 수 있습니다. 테스트만 했다면 Android 설정에서 Automate의 알림 접근 권한을 해제하세요.

## 4. 저장된 알림 확인하기

선택한 앱에서 민감한 내용이 없는 알림을 받아 보세요. 저장에 성공하면 수신기가 HTTP 201과 함께 `id`, `received_at`을 반환합니다.

[mcp.example.json](mcp.example.json)의 서버 항목을 MCP 클라이언트 설정에 복사하세요. `command`를 `push-notification-mcp`의 실제 절대 경로로 바꾸세요. Windows에서는 `.exe`까지 쓰고 백슬래시를 `\\`로 적으세요. 클라이언트를 다시 시작한 뒤 `list_notifications`로 최근 알림 제목을 확인해 달라고 요청하세요.

`search_notifications`로 내용을 검색하고 `get_notification`으로 ID에 해당하는 알림을 읽을 수 있습니다. `get_connection_status`의 알림 수가 예상과 다르면 DB 경로를 확인하세요. 기본 경로를 바꿨다면 MCP 서버의 환경 변수 `PUSH_NOTIFICATION_DATABASE`에 수신기의 `--database`와 같은 파일을 지정하세요.

## 빌드와 테스트

[Rust](https://rust-lang.org/tools/install/)와 C 컴파일러를 설치하세요. 테스트는 임시 DB로 수신기와 MCP 서버를 실행합니다. 휴대폰 없이 실행할 수 있습니다.

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

`cargo build --release --locked`를 실행하면 `target/release/`에 실행 파일이 생깁니다.

## 새 버전 릴리스하기

1. `Cargo.toml`의 `version`을 바꾸세요. `cargo check`로 `Cargo.lock`을 갱신하고 두 파일을 병합하세요.
2. `v0.2.0`처럼 같은 버전의 태그를 푸시하세요. [Release 워크플로](.github/workflows/release.yml)가 빌드마다 테스트를 실행하고, 압축 파일 네 개와 `SHA256SUMS`가 담긴 릴리스 초안을 만듭니다.
3. GitHub에서 초안을 확인하고 게시하세요.
