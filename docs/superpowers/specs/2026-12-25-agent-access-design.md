# AI agents can use OctoPancake

**Status:** approved by the user on 2026-12-25, built the same day.

**Why:** AI agents should be able to load test through OctoPancake: write a plan, debug it, run it, read the result, change something and compare. Today only a person using the window can.

**Goals**
- An agent such as Claude Code or Codex connects with one copied command, and needs nothing else installed.
- The person sees what an agent does, live, and stays in charge of which hosts receive traffic.
- An agent can do a whole load test without help, except for that approval.

**Non-goals:** a CLI (dropped by the user on 2026-12-25), agents on other computers, use while the app is closed, agents deleting plans or runs, agents exporting files.
**Must never:** send an agent's traffic to a host the person didn't approve, be reachable from the network or from a web page, hand saved secrets to an agent, or write the access key to a log, run or export.

## Approaches
1. **MCP server inside the app, on a local address (chosen):** agents connect to `http://127.0.0.1:4718/mcp`. One program, live view, and the app can ask the person. It only works while the app is open.
2. **A command the agent starts, which talks to the app:** could open the app by itself. Needs a second program, and the user prefers no CLI.
3. **A separate tool that shares the saved files:** works without the app, but nothing can ask the person, which the user requires.

The server is part of the product, so it lives in this repository and not with the user's personal MCP servers.

## What the person sees
Pictures: `docs/wireframe/`, screens `agents` and `approve`.
- **Agents page**, a new tab. Agent access is **off** until it is switched on, then stays as left. The page shows the state, a ready command for Claude Code and settings for Codex with a Copy button each, approved hosts with Remove, and the last 20 things agents did. New key replaces the access key and cuts off everyone using the old one.
- **Approval question:** names the host, the plan and the load. Buttons: Don't allow (selected first), Always allow, Allow once (highlighted, so nobody is nudged towards the wider permission). It closes as "not allowed" after 2 minutes. The app asks for attention if it is in the background.
- **Always allow** covers any later agent run or debug run against that exact host (scheme, name and port), up to the app's normal limits. The question says so.
- An agent's run appears live like any other, with an "Agent" label in the run and in Runs. The person can stop it.
- The window shows an agent's new and changed plans at once.
- The Guide gets a topic, "AI agents".

## What an agent can do
| Tool | What it does |
|---|---|
| `list_plans`, `get_plan` | read plans |
| `save_plan` | create or change a plan; replies with the same validation errors the app shows |
| `debug_plan`, `get_debug` | send each request once and return the responses |
| `start_run` | start a run and return at once |
| `get_run` | live or final result of a run; can wait up to 25 s for a change |
| `stop_run` | stop a run an agent started |
| `list_runs` | past runs, newest first |

- `start_run` and `debug_plan` reply `waiting_for_approval` with an id when a host needs approval. The agent then calls `get_run`, or `get_debug` for a debug run, until there is an answer. No call lasts longer than 25 s, because agents give up on slow calls.
- A debug result is kept in memory only, for 10 minutes.
- The server tells agents how to work: read the plan format, debug first, start small, set thresholds, report p95 and error rate, never raise load after errors without asking.
- Results sent to agents leave out the per-second series unless asked for, to stay short.

## Rules
- **Approval applies to debug runs too.** In the window a debug run doesn't ask, because the person pressed the button. An agent could otherwise send saved headers to any host.
- **Secrets are masked.** Header and variable values whose names look secret (auth, cookie, token, secret, passw, pwd, key, credential, session, jwt, signature) reach agents as `••••`. A value that only points at a variable, such as `Bearer {{token}}`, is shown. Saving `••••` back keeps the stored value. URLs, request bodies and debug responses are not masked, because agents need them; the Agents page says so.
- **What masking can't do:** it stops secrets from reaching an agent by accident. An agent set on getting one could still use it in a request to a server it runs on this machine. The Agents page advises test credentials only.
- **A saved secret doesn't go to a new host unnoticed:** an agent's run asks about the host, and so does the person's own debug run once an agent has changed the plan (once per host until the app closes). Hosts on this machine never ask.
- **Connection:** listens on 127.0.0.1 only. Every request needs the access key, a local `Host`, and no foreign `Origin`, or it is refused. Requests over 1 MB are refused.
- **Access key:** 32 random bytes, made on first use. Kept with the approved hosts in `settings.json` in the app's data folder, `.octopancake`, readable only by the person's account. The Rust side puts it straight on the clipboard, so the window never holds it.
- **What was shown is what runs:** the plan is checked and frozen when the question opens, so changing it meanwhile has no effect.
- **Hard to answer by mistake:** the question ignores clicks and keys for its first 700 ms, keeps hosts and buttons in view however long the names are, and can't come back for 5 s after a refusal or withdrawal.
- **Every other host is named,** also the ones that are always allowed. Agents can't start plans with a `Host` header, which could name another site.
- **One debug run at a time** for agents, or many would add up to real load. `stop_run` stops it.
- **Switching off** closes every connection, takes back an open question and stops what agents are running. It works even if the choice can't be saved.
- **At most 64 connections,** and half-sent requests are dropped after 30 s.
- **One question at a time:** a second request is refused with a clear message while one is open.
- **The agent's name** is its own claim. Only letters, digits, spaces and `-_.` are kept, up to 40 characters.
- **One run at a time** stays, whoever starts it. The second starter gets a clear message.
- **No lost edits:** every plan has a version. A save based on an old version is refused, for agents and for the window. The window then loads the newer plan and says an agent changed it. A run started from the window names the version on screen, and is refused if the plan has changed.
- If port 4718 is taken, the Agents page says so and nothing listens. The app works as before.
- The engine's own host check stays the last line of defence, unchanged.

## Built with
The official Rust library, `rmcp` 3.x, for the protocol. Starting, stopping, validating and saving runs move from `lib.rs` into one shared part that both the window and the agent server call, so the rules can't differ.

## Done when
- Tests with a real MCP client against the sample server cover: connect, the whole plan-to-result loop, wrong or missing key, foreign `Host` and `Origin`, approval given, refused and timed out, remembered hosts, masked secrets kept on save, version conflicts, and a second run refused.
- Claude Code and Codex have each connected to the real app and finished a load test of the sample plan.
- No test contacts a real site.
- `README.md`, `AGENTS.md`, the Guide and the wireframes are up to date.

## Tried with real agents
On 2026-12-25 Claude Code connected to the app and, on its own, created, debugged and ran a plan against the sample server's `/products` (906 requests, PASS). It would not send the sample sign-in, because the organisation's rules forbid agents to log in. It also found the tool texts unclear about the sample sign-in, required load settings and what "no problems" means, so those now say it. Still to try: Codex, and the approval question with a real agent.

## Builder's calls, open to change
Port 4718; 2 minutes to answer; off by default; no deleting by agents; approval also for debug runs; masking by name.
