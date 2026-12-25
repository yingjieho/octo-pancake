# OctoPancake

Desktop load testing app: a Rust engine in a Tauri 2 shell, with a plain HTML/CSS/JS window (no framework, no bundler, no build step). `README.md` covers use; `docs/superpowers/specs/` holds the design and the reasons behind it.

`CLAUDE.md` is a symlink to this file. Edit `AGENTS.md` only.

## Keep the docs current

Every technical change updates the documents it affects, in the same change and before you call it done. A technical change is anything that alters behaviour, commands, dependencies, file layout, saved data, limits, security or how the app is built.

| Document | Update it when | What it holds |
|---|---|---|
| `README.md` | something a person using or building the app would notice changes | features, setup, commands, limits, where data is kept |
| `AGENTS.md` | commands, layout, conventions or a rule to keep changes | what an agent needs to work here safely |
| `docs/superpowers/specs/` | a design decision or behaviour changes | the current design and why it was chosen |

- Read all three after the change and fix anything that is no longer true, not only the lines you had in mind.
- Check commands and paths by running them. Describe the app as it is now, and delete what no longer applies.
- Edit `AGENTS.md`, never replace the `CLAUDE.md` symlink with a file.
- In your report, say which documents you updated, or that none needed it and why.

## Commands

```sh
npm install
npm start          # run the app
npm test           # JavaScript tests, then Rust tests
npm run lint       # clippy, warnings are errors
npm run dist       # installer for this system
cargo test --manifest-path src/Cargo.toml users_arrive   # one Rust test
```

The tests don't open the window. After changing `ui/` or `src/src/lib.rs`, run the app and try the change in light and dark mode.

## Layout

- `src/src/engine/`: checking plans (`plan.rs`), `{{templates}}` and value extraction (`template.rs`), statistics (`stats.rs`), the load itself (`runner.rs`). Must not use Tauri.
- `src/src/lib.rs`: commands the window can call, events, export dialog, copying the agent setup. `store.rs`: JSON files. `practice.rs`: the built-in practice site, also used by the tests.
- `src/src/service.rs`: the rules for plans, runs and approvals, shared by the window and by AI agents. `agents.rs`: the MCP server and its tools. `approval.rs`: the question about a new host. `mask.rs`: hides secrets from agents. `settings.rs`: agent access, its key and approved hosts. None of them may use Tauri, so the tests can run them.
- `src/tauri.conf.json`: window, security policy, installer. `tauri.macos.conf.json` overrides the window on macOS, so keep sizes the same in both. `src/icons/` is generated from `ui/logo.svg` with `npx tauri icon`.
- `src/src/home.rs`: the data folder, `OctoPancake` in the system's app data folder (`~/Library/Application Support` on macOS), and the move from the older places. Never ship plans in the app. Set `OCTOPANCAKE_HOME` to a temporary folder when you run the app for a test, so a person's own data is left alone.
- `src/tests/engine.rs`: runs the real engine against the practice site. `src/tests/agents.rs`: a real MCP client against the real agent server. It uses `0.0.0.0` as "another host", which stays on this computer.
- `test/`: JavaScript tests for the exports, results and colours. `theme.test.js` fails if text is hard to read in either mode.
- `docs/wireframe/`: the approved screen designs and the word list. Draw a new screen there first, and get it approved, before changing the app.
- `ui/guide.js`: the text of the in-app guide. `test/guide.test.js` checks its limits, error messages and variables against the engine.
- `ui/`: the window. `fredoka.woff2` is only for the name in the top bar, kept in the app with its licence. Classic scripts, not ES modules. It talks to Rust through `window.__TAURI__`.

`results.js`, `theme.js` and `theme.css` in `ui/` are used by the window and also inlined into the HTML report by `report.js`. `results.js` and `report.js` are loaded by Node in the tests too. Keep them free of Tauri calls and external files.

## Rules to keep

- **Traffic safety:** `prepare` works out every target site before a run, `start_run` refuses remote ones the person hasn't confirmed, and `runner.rs` blocks any site not on the list. Keep all three, and the limits in `plan.rs`.
- **Agents ask first:** every way an agent can send traffic goes through `agent_start`, which asks the person about any host that isn't this machine or remembered. What runs is the plan as it was when they were asked. Silence, closing and switching off mean no. The question names every host other than this machine, ignores input for its first 700 ms, and can't return for 5 s after a no. Agents get one run and one debug run at a time, both stopped when access goes off.
- **Agent server:** listens on 127.0.0.1 only and checks the key, `Host` and `Origin` on every request. The key goes only into `settings.json` and copied text, never into the window, logs or results. Agents get no tool that deletes, exports or approves.
- **Agents see masked plans:** anything new that returns a plan to an agent goes through `mask()`, and anything that saves one goes through `unmask()` and sets `changed_by_agent`, which makes the person's own debug run ask about other hosts.
- **Plan versions:** each save raises `version`, and an old copy is refused. The window saves one at a time, and `start_run` and `try_plan` name the version on screen. Replace plan objects in `state.plans` only through `takePlan()`, because an open form is tied to its object.
- **Tests never contact a real site.** Use `practice.rs`.
- **No secrets in results:** runs and exports must not contain headers, bodies, variables or URL query strings. A debug run shows responses but must not store them.
- **Untrusted text:** use `h()` in `app.js`, which inserts text, never HTML, and `esc()` in `results.js`. Keep the content security policy (no inline styles or scripts) and the short permission list in `capabilities/`.
- **Results are read by JavaScript:** a field renamed in `RunResult` must also change in `ui/`, and old saved runs must still open.
- **Honest numbers:** running and stopped runs are never PASS or FAIL, and cancelled requests are not counted. Timeouts count in the percentiles; connection failures don't.
- **The octopus:** `Results.moodOf()` picks its face from the result, and the label and headline beside it must say the same in words. `art()` in `app.js` is for drawings written in this app, never for text from a person or a site.
- **The guide stays true:** when a behaviour, label, limit or message changes, change `ui/guide.js` too. Opening it must not lose the errors or debug results of the page behind it.
- **Keyboard:** `render()` rebuilds the page, and `keepFocus()` puts the cursor back. Keep it, or typing is lost when a test ends. Nothing focused may hide behind the top bar.
- **Movement:** background movement rests while a test runs (`calm` on `<body>`) and is off when the system asks for reduced motion.
- **Engineering terms** in the window, reports and engine messages: VUs, ramp-up, scenario, think time, thresholds, p95 latency, with units. Follow the word list in `docs/wireframe/README.md`. Results saved by older versions use older threshold names, which `Results.metric()` translates.
- **Colours** come from the variables in `theme.css`, set for both modes. Dark mode is a neutral dark grey, never near-black. Text needs a contrast of at least 4.5:1; `npm test` checks the main pairs.
