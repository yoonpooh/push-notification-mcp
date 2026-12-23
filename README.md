# Push Notification MCP

앱 푸시 알림을 HTTP로 받아 Mac의 SQLite DB에 저장하고, MCP로 조회합니다. 앱 종류를 가리지 않으며 제목과 본문을 받은 그대로 저장합니다.

- `receiver.py`: 알림을 받아 DB에 저장하는 HTTP 수신기
- `server.py`: DB를 읽기 전용으로 여는 stdio MCP 서버

## 설치

Python 3.12 이상과 uv가 필요합니다.

```sh
uv sync --locked
```

`mcp.example.json`을 MCP 클라이언트 설정에 복사하고 경로를 실제 절대 경로로 바꿉니다. 도구와 입력값 설명은 MCP `tools/list` 응답이 기준입니다.

## 수신기

```sh
PUSH_NOTIFICATION_TAILSCALE_LOGIN=you@example.com .venv/bin/python receiver.py \
  --database ~/.local/state/push-notification-mcp/notifications.sqlite3
```

`127.0.0.1:18783`에서만 받습니다. 포트는 `--port`로 바꿉니다. Tailscale Serve를 앞에 두며, Serve가 붙이는 `Tailscale-User-Login` 헤더가 허용한 계정과 같을 때만 요청을 처리합니다.

`POST /notifications`에 64 KiB 이하의 JSON을 보냅니다. `app`은 필수이고, `title`과 `body` 중 하나는 비어 있지 않아야 합니다.

```json
{"app": "Example App", "title": "제목", "body": "본문"}
```

저장하면 `201`과 함께 `id`, `received_at`을 반환합니다. `GET /healthz`로 상태를 확인합니다.

## 환경 변수

| 변수 | 사용하는 곳 | 기본값 |
| --- | --- | --- |
| `PUSH_NOTIFICATION_DATABASE` | `server.py` | `~/.local/state/push-notification-mcp/notifications.sqlite3` |
| `PUSH_NOTIFICATION_TAILSCALE_LOGIN` | `receiver.py` | 없음, 필수 |

수신기의 DB 경로는 `--database`로 지정합니다. `server.py`와 같은 파일이어야 합니다.

## 테스트

```sh
.venv/bin/python -m unittest discover -s tests
```

임시 DB와 빈 포트로 수신기와 MCP 서버를 실행해, 보낸 알림이 MCP 조회 결과와 같은지 확인합니다.
