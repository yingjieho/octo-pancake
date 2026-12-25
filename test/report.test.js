'use strict';
const { test, before } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const Report = require('../ui/report');
const Results = require('../ui/results');

const assets = {};
before(async () => {
  for (const name of Report.ASSETS) assets[name] = await fs.readFile(path.join(__dirname, '../ui', name), 'utf8');
});
const exportRun = (result, format) => Report.exportRun(result, format, assets);

const stats = { requests: 10, errors: 1, errorRatePct: 10, rps: 5, bytes: 99, avg: 20, min: 1, p50: 18, p90: 30, p95: 40, p99: 50, max: 60 };
const evil = '</script><script>alert(1)</script>';
const run = {
  id: 'r1', planId: 'p1', planName: evil, status: 'completed', startedAt: '2026-12-25T10:00:00.000Z', elapsedSec: 2,
  load: { users: 2, rampUpSec: 0, durationSec: 2, timeoutMs: 1000 }, activeUsers: 0,
  summary: { ...stats, iterations: 9, failedIterations: 1 },
  checks: [{ name: 'p95 latency', unit: 'ms', limit: 30, actual: 40, pass: false }], verdict: 'fail',
  series: [0, 1].map((second) => ({ second, users: 2, requests: 5, errors: second, avg: 20, p95: 40, partial: false })),
  steps: [{ journey: '=HYPERLINK("x")', name: 'a|b, "c"', method: 'GET', url: 'http://localhost/', ...stats }],
  statusCodes: { 200: 9, 500: 1 }, errors: { 'Unexpected status 500': 1 },
};

test('JSON export is the whole result', () => assert.deepEqual(JSON.parse(exportRun(run, 'json')), run));

test('CSV is one table with quoted cells and no live formulas', () => {
  const lines = exportRun(run, 'csv').trimEnd().split('\r\n');
  assert.equal(lines.length, 1 + 1 + 1 + 2);
  assert.match(lines[2], /^step,"'=HYPERLINK\(""x""\)","a\|b, ""c""",GET/);
  assert.match(lines[1], /^total,,,,,,2,10,1,10,5,20,/);
});

test('Markdown keeps table cells intact and shows the verdict', () => {
  const md = exportRun(run, 'md');
  assert.match(md, /FAIL/);
  assert.match(md, /a\\\|b/);
  assert.match(md, /\| p95 latency \| ≤ 30 ms \| 40 ms \| FAIL \|/);
});

test('reports name the agent that started a run', () => {
  const byAgent = { ...run, startedBy: evil };
  assert.match(exportRun(byAgent, 'md'), /started by \\<\/script\\>/);
  assert.doesNotMatch(exportRun(run, 'md'), /started by/);
  assert.ok(!Results.html(byAgent).includes(evil) && Results.html(byAgent).includes('AGENT'));
});

test('HTML report stands alone and escapes names', () => {
  const html = exportRun(run, 'html');
  assert.ok(!html.includes('<script>alert(1)'));
  assert.doesNotMatch(html, /(?:src|href)=/);
  assert.doesNotMatch(html, /url\("(?!data:)/);
  const data = html.match(/id="data">([^]*?)<\/script>/)[1];
  assert.deepEqual(JSON.parse(data), run);
});

test('an empty run still exports', () => {
  const none = { avg: null, min: null, p50: null, p90: null, p95: null, p99: null, max: null, requests: 0, errors: 0 };
  const empty = { ...run, summary: { ...run.summary, ...none }, series: [], steps: [], checks: [], verdict: 'none', statusCodes: {}, errors: {} };
  for (const format of ['json', 'csv', 'md', 'html']) assert.ok(exportRun(empty, format).length > 50, format);
});

test('long runs are condensed without hiding slow seconds', () => {
  const series = Array.from({ length: 3600 }, (_, second) => ({ second, users: 1, requests: 2, errors: 0, avg: 10, p95: second === 1234 ? 999 : 10, partial: false }));
  const { points, size } = Results.condense(series);
  assert.equal(size, 12);
  assert.equal(points.length, 300);
  assert.equal(Math.max(...points.map((p) => p.p95)), 999);
  assert.equal(points[0].requests, 2);
});

test('chart scales always cover the highest value', () => {
  for (let v = 0.5; v < 1e6; v *= 1.07) assert.ok(Results.niceMax(v) >= v && Results.niceMax(v) <= Math.max(4, v * 2.5), `${v} -> ${Results.niceMax(v)}`);
});

test('a passed test cheers unless the site is falling over', () => {
  const mood = (errorRatePct, verdict, status = 'completed') => Results.moodOf({ status, verdict, summary: { requests: 100, errorRatePct } });
  assert.deepEqual([mood(0, 'none'), mood(0, 'pass'), mood(0, 'fail'), mood(5, 'pass'), mood(50, 'pass')], ['happy', 'cheer', 'worried', 'cheer', 'dizzy']);
  for (const name of ['happy', 'cheer', 'worried', 'dizzy']) assert.match(Results.octopus(name), /<svg/);
});

test('mood limits are "more than", and an empty run is not a success', () => {
  const mood = (changes, summary) => Results.moodOf({ status: 'completed', verdict: 'none', ...changes, summary: { requests: 100, errorRatePct: 0, ...summary } });
  assert.equal(mood({}, { errorRatePct: 1 }), 'happy');
  assert.equal(mood({}, { errorRatePct: 10 }), 'worried');
  assert.equal(mood({}, { requests: 0 }), 'worried');
  assert.equal(mood({ status: 'stopped', verdict: 'unfinished' }), 'happy');
});

test('the error rate only alarms when errors are the problem', () => {
  const tile = (verdict, errors, errorRatePct) => Results.html({ ...run, verdict, summary: { ...run.summary, errors, errorRatePct } }).match(/class="kpi ?(\w*)">Error rate/)[1];
  assert.equal(tile('pass', 31, 0.73), '');
  assert.equal(tile('pass', 5, 5), '');
  assert.equal(tile('none', 5, 5), 'alarm');
  assert.equal(tile('fail', 0, 0), '');
});

test('empty and older results still open', () => {
  const none = { avg: null, min: null, p50: null, p90: null, p95: null, p99: null, max: null, requests: 0, errors: 0, errorRatePct: 0, rps: 0 };
  const empty = Results.html({ ...run, summary: { ...run.summary, ...none }, series: [], steps: [], checks: [], verdict: 'none', statusCodes: {}, errors: {} });
  assert.doesNotMatch(empty, /NaN|undefined/);
  const { checks, ...old } = run;
  assert.doesNotMatch(Results.html({ ...old, verdict: 'none' }), /NaN|undefined/);
});

test('labels and headlines match the outcome', () => {
  const say = (changes) => { const r = { ...run, ...changes }; return `${Results.label(r)}: ${Results.headline(r)}`; };
  const [check] = run.checks;
  assert.equal(say({}), 'FAIL: 0 of 1 threshold met');
  assert.equal(say({ checks: [check, { ...check, pass: true }] }), 'FAIL: 1 of 2 thresholds met');
  assert.equal(say({ verdict: 'pass', checks: [{ ...check, pass: true }] }), 'PASS: 1 of 1 threshold met');
  assert.equal(say({ verdict: 'unfinished', status: 'stopped' }), 'STOPPED: Stopped after 2 s, thresholds not evaluated');
  assert.equal(say({ verdict: 'none', status: 'stopped', checks: [] }), 'STOPPED: Stopped after 2 s');
  assert.equal(say({ verdict: 'none', checks: [] }), 'NO THRESHOLDS: Completed without thresholds');
  assert.equal(say({ verdict: 'none', checks: [], summary: { ...run.summary, requests: 0 } }), 'NO THRESHOLDS: No requests were sent');
  assert.equal(say({ status: 'running', verdict: 'none' }), 'RUNNING: 0 of 2 VUs active');
});

test('a run in progress shows its thresholds without a verdict', () => {
  const html = Results.html({ ...run, status: 'running', verdict: 'none' });
  assert.match(html, /✕ threshold ≤ 30 ms/);
  assert.match(html, /RUNNING/);
  assert.doesNotMatch(html, />(PASS|FAIL)</);
});

test('runs saved with the old threshold names still read well', () => {
  const old = ['95% answered within', 'Errors at most', 'Requests per second at least'].map((name, i) => ({ name, unit: ['ms', '%', ''][i], limit: 10, actual: 5, pass: true }));
  const html = Results.html({ ...run, verdict: 'pass', checks: old });
  for (const text of ['p95 latency', '≤ 10 ms', '≤ 10%', '≥ 10']) assert.ok(html.includes(text), text);
  assert.doesNotMatch(html, /answered within|at most|at least/);
  assert.match(exportRun({ ...run, checks: old }, 'md'), /\| Throughput \| ≥ 10 \|/);
});

test('data sizes use the nearest unit', () => {
  assert.deepEqual([null, 0, 999, 1000, 207319, 5e9].map(Results.size), ['–', '0 B', '999 B', '1 kB', '207.3 kB', '5 GB']);
});
