# Windows

On Windows, Portway runs as a sender in the notification area. The receiver
runs on another machine; this page uses a Mac on the same
[Tailscale](https://tailscale.com) network.

```text
Claude Code, Codex, agy ──▶ portway-tray ── compressed, Tailscale ──▶ portway receive ──▶ providers
   (Windows)               127.0.0.1:8787                              100.x.y.z:8788
```

## Prepare the Mac

Install Portway with `brew install rath/tap/portway`, then save this as
`~/.config/portway/portway.toml`, with the address `tailscale ip -4` prints:

```toml
host = "100.x.y.z"
port = 8788

[upstreams]
anthropic = "https://api.anthropic.com"
codex = "https://chatgpt.com/backend-api/codex"
agy = "https://daily-cloudcode-pa.googleapis.com"
```

**The receiver does not authenticate callers.** Bound to the Tailscale
address, it answers only devices your tailnet lets in. Do not use `0.0.0.0`,
which also exposes it to the local network.

Start it with `portway receive`. To use the Mac's MagicDNS name instead of its
address on Windows, only the address you type there changes.

`--web --no-open --web-host 100.x.y.z` adds the receiver's own console, which
shows the leg from the Mac to the providers. It answers to the MagicDNS name
with `--web-allow-host your-mac.your-tailnet.ts.net`.

To start it at login, save this as
`~/Library/LaunchAgents/dev.portway.receiver.plist`, replacing the address and
`/Users/you`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>dev.portway.receiver</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/caffeinate</string><string>-s</string>
    <string>/opt/homebrew/bin/portway</string><string>receive</string>
    <string>--config</string><string>/Users/you/.config/portway/portway.toml</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>/Users/you/.config/portway/receiver.log</string>
</dict>
</plist>
```

```sh
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.portway.receiver.plist
```

`KeepAlive` starts the receiver again when Tailscale was not up in time for
its address. `caffeinate -s` keeps the Mac awake while it is on AC power;
closing the lid can still put it to sleep. With `--web`, the log holds the
console's sign-in link, so keep the data directory private.

## Install on Windows

Run `portway-setup.exe`. It installs for the current user, without
administrator rights, and asks for the Mac's Tailscale address. The installer
is not signed, so SmartScreen may ask you to confirm.

It writes `%USERPROFILE%\.config\portway\portway.toml`, which an update or a
later install leaves alone. For an unattended install, pass
`/VERYSILENT /receiver=100.x.y.z`; start Portway yourself afterwards.

## The menu

| Item | What it does |
| --- | --- |
| 대시보드 열기 | Opens this machine's console, already signed in |
| 설정 파일 열기 | Opens `portway.toml` in the program Windows associates with it |
| 설정 다시 읽기 | Applies the file; on an error the running configuration stays. A new `host` or `port` needs a restart, and a new `port` needs the clients connected again |
| Claude Code 연결 | Sets or removes `env.ANTHROPIC_BASE_URL` in `~/.claude/settings.json` |
| Codex 연결 | Sets or removes the `portway` provider in `~/.codex/config.toml` |
| Antigravity CLI 연결 | Sets or removes `CLOUD_CODE_URL` in your user environment variables |
| 윈도우 시작 시 자동 실행 | Starts Portway when you sign in |
| 종료 | Stops the forwarder. Connected clients fail until it runs again |

Connecting Claude Code or Codex changes the settings every session reads, so a
plain `claude` or `codex`, and the apps that start them, go through Portway
from their next session. `CLAUDE_CONFIG_DIR` and `CODEX_HOME` are respected. The file as it was
before the last change is kept beside it as `.portway-backup`. A client that already uses another
address or provider is left alone.

[Antigravity CLI](antigravity.md) keeps its Google sign-in. Programs read
environment variables when they start, so quit and reopen the terminal, or the
app that starts `agy`, after connecting or disconnecting it. A `portway.toml`
from before this item needs the `agy` line the menu shows.

When the Mac is off, disconnect the clients and start new sessions to reach
the providers directly.

While Codex is connected, Orca refuses to add another Codex account, because
`config.toml` names a custom provider. Disconnect Codex first.

## The console

The console is the [web console](operations.md) of the forwarder on Windows,
at `http://127.0.0.1:8790/`, so its figures are the leg between Windows and
the Mac:

| Figure | Meaning |
| --- | --- |
| Upload saved, `raw` and `wire` | Request bodies before and after compression, Windows to the Mac |
| Download, `wire` | Responses as they arrived from the Mac |

They count bodies, not headers or Tailscale's own overhead.

After Portway restarts, a console tab left open is signed out: open it from
the menu again. If another program has port 8790, forwarding still works and
the menu says why there is no console.

## What is not supported

`--daemon`, `--stop`, `--reload`, `--status`, `portway setup`, `portway
doctor` and the terminal dashboard. The installed
`portway.exe` runs the forwarder in a terminal and prints `--report`. Upload
times end when Windows accepts the last byte, not when the receiver
acknowledges it.

## Troubleshooting

The log is `%USERPROFILE%\.config\portway\portway.log`. To check the path to
the Mac, open `http://100.x.y.z:8788/__portway/health` in a browser. See
[check compression](operations.md#check-compression) for the sender's counters.

Uninstalling disconnects the clients and turns off starting at sign-in. The
configuration, log and history stay.

## Build it

On Windows with Rust 1.97 or later, the Visual C++ build tools and
[Inno Setup 6](https://jrsoftware.org/isinfo.php):

```powershell
cargo build --release --locked -p portway --features tray
iscc /DAppVersion=0.9.0 packaging\windows\portway.iss
```

The installer is `target\installer\portway-setup.exe`.
