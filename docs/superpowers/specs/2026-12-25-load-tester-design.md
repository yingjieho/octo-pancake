# OctoPancake: desktop load tester

**Why:** a browser page can't load test well (about 6 connections per site, CORS). A desktop app sends traffic from its own engine, and the window stays HTML and JS.

**Goals:** a good-looking app for engineers; saved plans, multi-request scenarios, live results, past runs, JSON/CSV/Markdown/HTML export, light/dark mode, installers.
**Non-goals for now:** several machines sending together, recording scenarios from a browser, HTTP/2, WebSockets, code signing.
**Must never:** hit a remote host the user didn't confirm, or put secrets in exports.

## Approaches
- **Tauri with a Rust engine (chosen by the user):** small app that uses the system's own web view. Each installer must be built on its own system.
- Tauri with a bundled Node engine: all JavaScript, but loses the size advantage.
- A web page alone: nothing to install, but the browser limits above make the results useless.

## Parts
- **Engine** (`src/src/engine`): checks plans, sends the load and counts. It doesn't know about the window.
- **App shell** (`src/src/lib.rs`): commands, events, saving and the export dialog. The engine runs on background threads, so the window stays responsive.
- **Sample server** (`src/src/practice.rs`): a pretend shop on `localhost:4717`, started only when a test uses it. The tests use it too.
- **Window** (`ui`): plain HTML, CSS and JavaScript. Exports are made here, and Rust only writes the file.

## Behaviour (builder's calls)
- Closed model: each user sends, waits for the reply, then continues. Users start evenly across the ramp-up.
- Plans, runs and settings are JSON files in `OctoPancake` in the system's app data folder (`~/Library/Application Support` on macOS), readable only by the person's account. It is named after the app, as is usual there; the cache folder was ruled out because the system may empty it. Older data moves there once, all of it or nothing, and never overwrites newer data. The app ships without plans.
- Each iteration picks a scenario by weight and starts with fresh cookies and extracted values. A failed request ends that iteration. The code and saved files still call these journeys and steps, so old data opens.
- Success is any status below 400 unless the step lists expected statuses. Redirects are not followed.
- Response time covers the full reply. Timeouts count in the percentiles; connection failures don't, as they have no response time.
- When time is up no new requests start and open ones may finish. Stop cancels open ones and doesn't count them.
- Percentiles use 1% wide buckets, so they are accurate to about 0.5%.
- Limits: 500 users, 1 hour, one run at a time. A run that was stopped early is never marked passed or failed.
- Hosts must be known before the run. Remote hosts need confirmation, and the engine refuses all others. A debug run sends each request a single time, so it needs no confirmation unless an agent has changed the plan.
- Runs and exports never hold headers, bodies, variables or URL query strings. Plans hold them as plain text on this computer.

## Look
See `2026-12-25-new-look-design.md`.
