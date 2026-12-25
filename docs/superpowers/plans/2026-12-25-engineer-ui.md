# Engineer UI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the approved engineer-focused design, with the grey dark mode and standard load testing terms.

**Architecture:** `theme.css` and `results.js` hold what the window and the HTML report share. `app.css` and `app.js` hold the window. The engine changes its messages and also reports threshold checks during a run.

**Tech Stack:** plain HTML, CSS and classic scripts, Tauri 2, Rust, `node --test`.

**Spec:** `docs/wireframe/README.md` and its pictures.

## Global Constraints
- Every rule in `AGENTS.md` still holds: traffic safety, no secrets in results, escaped text, strict security policy, no new packages.
- Saved plans, saved runs, and JSON and CSV field names do not change.
- Text contrast is at least 4.5:1. Nothing scrolls sideways at 900 x 620.
- A run in progress or stopped early is never PASS or FAIL.
- No commit or push without the user's approval.

## Review Focus
- Runs saved with the old threshold names show the new ones (Task 1).
- A run with no requests or no thresholds reads sensibly (Task 1).
- Very long names and URLs never widen the page (Task 2).
- Cmd+Enter does nothing during a run or while a question is open (Task 2).
- Typing survives a run ending in the background (Task 2).

### Task 1: Results, report, colours and engine messages
**Files:** `ui/theme.css`, `ui/results.js`, `ui/report.js`, `src/src/engine/{plan,runner,template}.rs`, `src/src/lib.rs`; tests in `test/` and `src/`.
**Produces:** `Results.label(run) -> 'RUNNING' | 'STOPPED' | 'PASS' | 'FAIL' | 'NO THRESHOLDS'`, `Results.headline(run)`, `Results.stamp(iso) -> 'YYYY-MM-DD HH:MM:SS'`, `Results.tag(text) -> html`, and an empty `.actions` element that the window fills.

- [ ] Change the tests to the new words and add: old threshold names, live checks without a verdict, labels, data size. Watch them fail.
- [ ] Implement, then watch them pass.

### Task 2: Window
**Files:** `ui/index.html`, `ui/app.css`, `ui/app.js`.
- [ ] Plans page with quick run, plan table and recent runs; Runs page; editor with tabs; run page; confirm question; Cmd+Enter.
- [ ] Update the screen checks, run them in both modes and sizes, and compare each picture with its wireframe.

### Task 3: Check it for real
- [ ] Full tests, lint, real-app walkthrough, and a fresh reviewer. Fix confirmed problems.
- [ ] Update `README.md`, `AGENTS.md` and both specs. Build, open the app for the user and stage the work.
