# End-to-end checks (real window)

These scenarios drive the real Serux window: they click buttons, type into
fields, read what the page shows, and restart the app to see what survived.
They sit next to, not inside, the unit tests. A unit test can prove a function
is right and still miss that two parts do not connect in the running app; the
first "empty screen with a cursor" bug was exactly that.

## How it works

Serux's webview is WebView2 on Windows. It speaks the Chrome DevTools Protocol
when started with `--remote-debugging-port`. `e2e/run.mjs` starts
`npm run tauri dev` with that flag set for its own process tree only, then
`e2e/cdp.mjs` talks to the page over a WebSocket. Nothing is installed: Node 22
has a built-in WebSocket client. This differs from AgentMix, which uses
WebdriverIO, `tauri-driver` and `msedgedriver`. That route adds npm packages and a
cargo install, and Serux keeps its dependency list short.

## Prerequisites

- Windows 11 with a desktop session. The window must be able to open.
- Node 22 and the usual project setup (`npm install`, Rust toolchain).
- Port 1420 free. If a dev server is already running there, the script stops and
  says so. It never kills a process it did not start.

## Run

```
node e2e/run.mjs c4-devices
```

Options: `--keep-home <dir>` to reuse a data directory, `--out <dir>` for
screenshots and logs, `--port <n>` for the debugging port (default 9333).

The default data directory is a fresh folder under `tmp/e2e/` in the repository
(git-ignored), so your real `~/.serux` is never touched. Screenshots and logs go
to a fresh folder there too. Each run prints where the screenshots and
the per-phase dev logs went.

## Scenarios

| Scenario | Covers |
|---|---|
| `c4-devices` | Create a device with only a name (AC-60) and one with a model, software version and two new tags. Restart. Everything is still there (AC-54, checkpoint C4). |

A scenario is a file in `e2e/scenarios/` exporting `phases`, a list of
`{ name, run(page, ctx) }`. Every phase starts a new app process on the same data
directory, so a restart is real. `run` returns the list of failed checks.

## Not part of `npm test` or CI

It needs a desktop session and compiles the app, which takes minutes. Run it at
the checkpoints (C4, C5 and so on) and before a release, as a manual gate.

## What it does not cover

- Anything outside the page: the native title bar, the installer, the OS
  file dialogs.
- Ubuntu. WebKitGTK has no equivalent of this debugging port, so a Linux run
  needs a different driver (ADR-0001, not yet decided).
- Visual correctness. Screenshots are saved so a person can look at them, but
  nothing compares them to the mockup.
