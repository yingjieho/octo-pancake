# AI agent access: implementation plan

**Status:** built and reviewed on 2026-12-25. Where this plan and the design differ, the design is right. Codex has not been tried yet.
**Goal:** AI agents build plans, run load tests and read results through an MCP server inside OctoPancake, and the person approves every new host.
**Spec:** `docs/superpowers/specs/2026-12-25-agent-access-design.md` (approved). Screens: `docs/wireframe/`, `agents` and `approve`.
**How:** one shared part (`service.rs`) holds the rules for plans and runs. The window and the MCP server both call it, so the rules can't differ.
**New library:** `rmcp` 3.17, the official one, with its streamable HTTP server. The test client is for tests only.

## Rules for every task
- Write the test first and watch it fail. Tests use only the sample server and local ports, never a real site.
- The access key and masked secrets never appear in logs, runs, exports or error messages.
- Old saved plans and runs still open. The engine's own host check and limits don't change.
- No commit until everything passes and you approve it.

## Task 1: Shared rules and settings
- Files: new `src/src/service.rs` and `src/src/settings.rs`; `lib.rs` keeps only the window's commands; `plan.rs` gets `version`; `RunResult` gets an optional `startedBy`.
- `Service` does: list, get and save plans; start, stop and read runs; debug. It reports changes through one event callback.
- `save_plan(plan, based_on)` refuses an old version. A plan without a version counts as version 0.
- `settings.json` holds the on/off switch, the key (32 random bytes) and approved hosts. Only your account can read it.
- Tests: version conflict, old plan opens, second run refused, key and hosts survive a restart, file permissions, damaged settings mean access is off.

## Task 2: Approvals and hidden secrets
- Files: new `src/src/approval.rs` and `src/src/mask.rs`.
- `Approvals` asks once per host set and returns allowed, refused or expired after 2 minutes. "Always" is saved for the exact scheme, name and port. "Once" covers only the plan version that was shown.
- `mask(plan)` hides secret-looking values as `••••`. `unmask(new, stored)` puts the stored values back.
- Tests: each answer, expiry, two agents asking at once, plan edited while the question is open, host removed later, `••••` kept on save, `••••` on a renamed or new header refused.

## Task 3: The MCP server
- File: new `src/src/agents.rs`, listening on `127.0.0.1:4718/mcp`.
- Checks on every request: access key (compared in constant time), local `Host`, no foreign `Origin`, at most 1 MB.
- Tools: `list_plans`, `get_plan`, `save_plan`, `debug_plan`, `get_debug`, `start_run`, `get_run`, `stop_run`, `list_runs`. No call waits longer than 25 s.
- `stop_run` only stops runs an agent started. Results leave out the per-second numbers unless asked for.
- The agent's name comes from its connection details, shortened and shown as plain text, or "Agent" if missing.
- Tests, with a real MCP client: the full loop from new plan to PASS, wrong or missing key, foreign `Host` and `Origin`, too-large request, approval waiting then given, port in use, switching off ends connections, new key locks out the old one.

## Task 4: The window
- Files: `ui/app.js`, `app.css`, `index.html`, `guide.js`.
- Agents page as drawn: switch, Copy for Claude Code and Codex, New key, approved hosts, last 20 actions. The full key is fetched only when Copy is pressed.
- Approval question as drawn: starts on Don't allow, shows the countdown, waits its turn behind an open question, and asks for attention when the app is in the background.
- Agent runs show live with an "Agent" label. Plans refresh when an agent changes them. If you were editing the same plan, the newer one loads and a message says so.
- New Guide topic, "AI agents".
- Tests: existing window checks still pass, plus both new screens in light and dark at 1280×860 and 900×620, keyboard use, typing not lost when an agent saves a different plan, and long or hostile agent names shown as text.

## Task 5: Prove it and finish
- Run all tests, lint and the real-app walkthrough, with a real MCP client completing a load test of the sample plan.
- Claude Code and Codex each connect to the real app. **You run the two connect commands**, because they carry the access key and change your own settings.
- A fresh reviewer checks the whole change; I fix what they find.
- Update `README.md`, `AGENTS.md`, the design docs and wireframe notes, rebuild, open the app for you, then ask before committing.

## What the reviewer must look at hardest
- An agent reaching a host nobody approved, for example by changing the plan or a variable between approval and start.
- Lost edits when you and an agent change the same plan.
- A question left open when the run is stopped, the agent disconnects or the app closes.
- Secrets leaking through error messages, activity or debug results.
- A web page or another computer reaching the server.

## How I'd do the work
- I build the tasks in order myself, since each one depends on the last. A swarm wouldn't help.
- **Your call:** the reviewer should run through `hc`, which this session can't use. I suggest a reviewer inside this session, as last time.
- When you say start, I copy this plan to `docs/superpowers/plans/2026-12-25-agent-access.md` and mark the design as approved.
