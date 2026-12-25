# OctoPancake
Load testing software tool

A small desktop app for engineers that load tests HTTP endpoints and reports throughput, latency percentiles and errors. The window is HTML and JavaScript; the engine is Rust, using [Tauri](https://tauri.app).

**Only test systems you own or are allowed to load test.**

## Start it

Needs a recent Node.js and Rust, plus Tauri's [system requirements](https://tauri.app/start/prerequisites/).

```sh
npm install
npm start
```

New here? Press **Guide** at the bottom right. Or press **Add sample plan**, then **Run**: the sample targets a small server inside the app, on `localhost:4717`.

## Features

**Build a test**
- **Quick run:** method, URL, virtual users (VUs), ramp-up and duration in one line, with Smoke, Load and Stress presets.
- **Test plans:** saved as you type. Duplicate, edit and rerun them.
- **Scenarios:** several requests in a row, such as sign in, browse, check out. With several scenarios, weights set how often each is picked.
- **Requests:** headers, body, expected status codes and think time for each one. Cookies are kept within an iteration.
- **Variables and extraction:** take a value from one response (JSON path, header or regex) and use it later as `{{name}}`. Built-in variables give user numbers, UUIDs, timestamps and random numbers.
- **Thresholds:** optional limits on p95 latency, error rate and throughput that decide PASS or FAIL.
- **Debug run (1×):** sends each request once and shows the responses, so you can fix mistakes before a real run.

**Run it and read the results**
- **Live results:** throughput, p50, p95, p99, error rate and data received, with charts and thresholds that update every second. Stop a run at any time.
- **Details:** percentiles for every request, status codes, error messages, active VUs and the numbers over time.
- **Run history:** every finished run is kept, with its result.
- **Export:** a single-file HTML report, Markdown, CSV or JSON.

**In the app**
- **Guide:** the button at the bottom right teaches the app inside the app, from a first run to fixing errors. The small `?` links open the matching topic.
- **Sample plan:** targets a small server inside the app, so you can practise without touching a real service.
- **Safety check:** asks before sending load to any host that isn't this machine, and only contacts the hosts you confirmed.
- **Light and dark mode:** follows your computer until you choose.
- **Keyboard:** Cmd+Enter (Ctrl+Enter on Windows and Linux) starts a run.
- **An octopus that reacts:** it cheers on PASS, worries about errors and gets dizzy when more than 10% of requests fail.

## Good to know

- Limits: 500 VUs, 1 hour, one run at a time.
- Closed model: each VU waits for a response before its next request, so a slow server also receives fewer requests.
- Any status below 400 is a success unless a request lists its expected status codes. Redirects are not followed, and system proxy settings are not used.
- Latency percentiles count timeouts but not failed connections, which have no response time.
- Plans, including headers and variables, are stored unencrypted on your computer. Runs and exports leave out headers, bodies, variable values and anything after `?` in URLs.

## Where your data is kept

Plans and runs are JSON files in the app's data folder:

- **macOS:** `~/Library/Application Support/io.github.octo-pancake/`
- **Windows:** `%APPDATA%\io.github.octo-pancake\`
- **Linux:** `~/.local/share/io.github.octo-pancake/`

## Test and build

```sh
npm test        # JavaScript and Rust tests
npm run lint    # Rust lints
npm run dist    # installer for the system you are on, in src/target/release/bundle/
```

Installers have to be built on the system they are for. They are not signed by a registered developer, so macOS and Windows warn when someone else opens them.

The font of the name in the top bar is [Fredoka](https://github.com/hafontia/Fredoka-One), under the SIL Open Font License (`ui/fredoka-license.txt`).

The design is in `docs/superpowers/specs/`, with pictures of the screens in `docs/wireframe/`. Working on the code? Read `AGENTS.md` first, and update the documents with every technical change.
