# RSOverlay — Notification API

## Scope

RSOverlay implements the XSOverlay notification websocket shape at byte level,
so existing clients (VRCX, VRChat log watchers, custom scripts) work without
modification.

- Default bind: `127.0.0.1:42069`
- Path: `/api/v1/send`
- Transport: WebSocket, JSON frames
- Also XSOverlay's older UDP API on the same port: one JSON notification per
  datagram (same fields), as the XSNotifications library sends it — used by
  e.g. the XSOverlay VRChat Parser.
- Auth: apps on the same PC need nothing. Other devices are refused unless
  the user turns on Settings › Notifications › **Accept notifications from
  other devices**; then the WebSocket listens on every interface and other
  devices must send the token shown there, as `?token=<token>` in the URL or
  an `Authorization: Bearer <token>` header (401 otherwise). The UDP API
  can't carry a token and stays on `127.0.0.1`.

## Discovery (mDNS)

While network access is on, the server is advertised over mDNS / DNS-SD:

- Service type: `_rsoverlay._tcp.local.`, instance `RSOverlay <host>`
- Port: the server's port (42069)
- TXT: `path=/api/v1/send`, `api=xsoverlay` (the message shape below),
  `auth=token`

The token is never advertised: a companion app asks the user for it once
(Settings › Notifications › Copy).

## Message shape

Exactly matches XSOverlay's `/api/v1/send`:

```json
{
  "messageType": 1,
  "index": 0,
  "timeout": 3.0,
  "height": 110.0,
  "opacity": 1.0,
  "volume": 0.7,
  "audioPath": "default",
  "title": "Hello",
  "content": "RSOverlay says hi.",
  "useBase64Icon": false,
  "icon": "default",
  "sourceApp": "my-client"
}
```

### Fields

| Field | Type | Notes |
|-------|------|-------|
| `messageType` | u32 | 1 = notification. Other values reserved. |
| `index` | u32 | Notification lane index (0-based). |
| `timeout` | f32 | Seconds before auto-dismiss. |
| `height` | f32 | Pixel height of the toast at reference DPI. |
| `opacity` | f32 | 0..=1. |
| `volume` | f32 | 0..=1, multiplied with the user's alert volume. |
| `audioPath` | string | Sound **category**: `"default"`, `"warning"`, `"error"` or `"none"`. The user picks the actual sound per category, or per `sourceApp` (Settings › Notifications); `"none"` always means no sound. File paths are **not** played — anything else falls back to `"default"` (a client-supplied path, e.g. a `\\host\share` UNC path, could otherwise leak the user's NTLM hash). |
| `title` | string | Toast heading. UTF-8. |
| `content` | string | Toast body. UTF-8. |
| `useBase64Icon` | bool | If true, `icon` is a base64 data URI. |
| `icon` | string | `"default"`, a known icon name, or (with the flag above) base64 bytes. |
| `sourceApp` | string | Free-form client identifier, shown in the UI for attribution. |

## Non-compat surface

Anything beyond the bare message shape is RSOverlay-native and lives under a
versioned path (`/api/v2/…`). Compat path never changes shape; new features
go to a new path.

## Fuzz corpus

`cargo fuzz run notification_parse` drives the schema deserializer with
`libfuzzer`. The seed corpus lives in `fuzz/corpus/notification_parse/`.
Required pass before every release.
