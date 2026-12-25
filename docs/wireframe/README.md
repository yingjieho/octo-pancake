# OctoPancake wireframes: a UI for engineers

**Status:** approved by the user and built on 2026-12-25. These pictures are the design; the app follows them, with the differences listed below.

**Why:** the first UI looked good but spoke to non-technical people. Engineers should see the terms, units and numbers they know from other load testing tools, with less scrolling.

Open `index.html` in a browser to click through the screens in light and dark. All data is made up.

| Screen | Light | Dark |
|---|---|---|
| Plans (start screen) | [light](home-light.png) | [dark](home-dark.png) |
| Plan editor | [light](editor-light.png) | [dark](editor-dark.png) |
| Run in progress | [light](running-light.png) | [dark](running-dark.png) |
| Run result | [light](result-light.png) | [dark](result-dark.png) |
| Runs | [light](runs-light.png) | [dark](runs-dark.png) |
| Guide | [light](guide-light.png) | [dark](guide-dark.png) |
| Guide: reading results | [light](guide-results-light.png) | [dark](guide-results-dark.png) |
| Agents | [light](agents-light.png) | [dark](agents-dark.png) |
| An agent asks for a host | [light](approve-light.png) | [dark](approve-dark.png) |
| Confirm target hosts | [light](confirm-light.png) | [dark](confirm-dark.png) |

## Agents
Lets AI agents use the app, approved by the user on 2026-12-25. The reasons are in `docs/superpowers/specs/2026-12-25-agent-access-design.md`.
- **Agents** is a tab. It holds the on/off switch, ready setup text to copy, approved hosts and recent activity.
- The question about a new host starts on Don't allow, and Allow once is the highlighted choice.
- Built differently from the pictures: the Claude Code command also has `--scope user`, so it works in every folder, and "What agents can see" also mentions URLs.

## Guide
A guide inside the app teaches an engineer to use it, asked for by the user on 2026-12-25. The user chose a full page, opened by a button at the bottom right, over a tab in the top bar or a small panel.
- The Guide button sits at the bottom right of every screen. On the guide page it becomes Close guide and returns to the screen you came from, with its errors and debug results still there.
- Topics are on the left, one shows at a time, and Next leads through them in order. The guide reopens on the last topic.
- A small `?` beside Scenario, Variables, Load profile, Thresholds and "Responses and errors" opens the matching topic. A plan with several scenarios has no Scenario heading, so there the link beside Variables serves both.
- All text ships inside the app and works offline.

## What stays
The logo, the bright colours, both modes and the sea, now as a slim banner. The octopus still reacts, but it is smaller and the PASS or FAIL label leads.

## What changes
- **Start screen:** a request bar with method, URL, VUs, ramp-up and duration. Plans and runs are tables, not cards.
- **Editor:** request settings in tabs (Headers, Body, Extract, Assertions, Think time). Load profile as a graph. Thresholds as conditions.
- **Results:** p50, p95 and p99 side by side, with the threshold under the number it applies to. Every request shows its own percentiles.
- **Style:** system font for text, monospace for numbers, URLs and code. The rounded font stays in the logo only. Smaller corners, tighter rows, and strong colour only for status, methods and Run.
- **Dark mode:** dark neutral grey instead of indigo, asked for by the user on 2026-12-25. The page is `#1a1c20` and cards are `#24272c`. A warm glow on the horizon and the coral octopus keep it from looking flat.
- **Keyboard:** Cmd+Enter (Ctrl+Enter on Windows and Linux) starts a run.

The engine already measures every number shown. Only its messages change. Saved plans, saved runs and JSON field names stay the same, so old data still opens.

## Words
| Before | Now |
|---|---|
| Your tests | Test plans |
| History, Latest results | Runs, Recent runs |
| Users | Virtual users (VUs) |
| Arrive over | Ramp-up |
| Test length | Duration |
| Gentle, Busy, Rush | Smoke, Load, Stress, each with its numbers |
| What each visitor does, journey | Scenario |
| Share | Weight |
| Step | Request |
| Save something from the reply | Extract |
| Expected status | Assertions |
| Pause afterwards | Think time |
| Give up on a reply after | Request timeout |
| Reusable values | Variables |
| Goals | Thresholds |
| Try once | Debug run (1x) |
| Practice shop | Sample plan |
| 95% answered within | p95 latency |
| Average response | avg |
| Requests per second | Throughput (req/s) |
| Errors | Error rate |
| Journeys finished, cut short | Iterations, failed iterations |
| It met both goals | PASS, 2 of 2 thresholds met |
| Stopped early, so not judged | STOPPED |
| Are you allowed to test this? | Confirm target hosts |
| A few things to fix first | Plan has validation errors |
| Connection refused: is the server running? | ECONNREFUSED: connection refused |
| Site not found: check the address | DNS lookup failed |

## Differences in the app
- The target host is shown while a run is in progress, but not on a finished result. It can come from a variable, and saved results must not hold variable values.
- The result page also keeps the active VUs chart and the time series table, below the tables.
- In a narrow window the runs tables leave out p50 and p99, which are on the run's own page.

## Safety that stays
The app still asks before sending load to any other machine, names each host and starts on Cancel. A stopped run is never PASS or FAIL.
