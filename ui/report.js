'use strict';
// Turns a result into JSON, CSV, Markdown or an HTML report. Used by the window and the tests.
(function expose(root, factory) {
  if (typeof module === 'object') module.exports = factory(require('./results'));
  else root.Report = factory(root.Results);
}(this, (Results) => {
  /** Files the HTML report carries inside itself. */
  const ASSETS = ['theme.css', 'theme.js', 'results.js'];

  const COLUMNS = ['row', 'journey', 'step', 'method', 'url', 'second', 'users', 'requests', 'errors', 'errorRatePct', 'rps', 'avg', 'min', 'p50', 'p90', 'p95', 'p99', 'max', 'bytes'];

  function csvCell(value) {
    if (value === null || value === undefined) return '';
    if (typeof value === 'number') return String(value);
    const safe = /^[=+\-@\t\r]/.test(value) ? `'${value}` : value; // stops spreadsheets running it as a formula
    return /[",\r\n]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
  }

  /** One table: a "total" row, a row per step and a row per second. Times are in ms. */
  function toCsv(run) {
    const rows = [
      { row: 'total', users: run.load.users, ...run.summary },
      ...run.steps.map((s) => ({ ...s, row: 'step', step: s.name })),
      ...run.series.map((s) => ({ row: 'second', ...s })),
    ];
    return `${[COLUMNS, ...rows.map((r) => COLUMNS.map((c) => r[c]))].map((r) => r.map(csvCell).join(',')).join('\r\n')}\r\n`;
  }

  function toMarkdown(run) {
    const { num, ms, pct, size, limitText, metric, condition, label, headline, stamp } = Results;
    const cell = (v) => String(v).replace(/[\\`*_[\]<>|]/g, '\\$&').replace(/\s+/g, ' ');
    const table = (heads, rows) => [heads, heads.map(() => '---'), ...rows.map((r) => r.map(cell))].map((r) => `| ${r.join(' | ')} |`).join('\n');
    const s = run.summary;
    const judged = ['PASS', 'FAIL'].includes(label(run));
    const parts = [
      `# Load test: ${cell(run.planName)}`,
      `**${label(run)}.** ${headline(run)}. Started ${stamp(run.startedAt)}, ${num(run.load.users)} VUs, ramp-up ${num(run.load.rampUpSec ?? 0, 1)} s, duration ${num(run.elapsedSec, 1)} s${run.startedBy ? `, started by ${cell(run.startedBy)}` : ''}.`,
      '## Summary',
      table(['Metric', 'Value'], [
        ['Requests', num(s.requests)], ['Throughput', `${num(s.rps, 1)} req/s`], ['Error rate', `${pct(s.errorRatePct)} (${num(s.errors)})`],
        ['avg', ms(s.avg)], ['p50', ms(s.p50)], ['p90', ms(s.p90)], ['p95', ms(s.p95)], ['p99', ms(s.p99)], ['max', ms(s.max)],
        ['Data received', size(s.bytes)], ['Iterations', num(s.iterations + s.failedIterations)], ['Failed iterations', num(s.failedIterations)],
      ]),
    ];
    if (run.checks?.length) {
      parts.push('## Thresholds', table(['Metric', 'Condition', 'Actual', 'Result'],
        run.checks.map((c) => [metric(c), condition(c), limitText(c, c.actual), judged ? (c.pass ? 'PASS' : 'FAIL') : 'Not evaluated'])));
    }
    parts.push('## Requests', table(['Scenario', 'Name', 'Request', 'Count', 'p50', 'p95', 'p99', 'Error rate'],
      run.steps.map((x) => [x.journey, x.name, `${x.method} ${x.url}`, num(x.requests), ms(x.p50), ms(x.p95), ms(x.p99), pct(x.errorRatePct)])));
    const codes = Object.entries(run.statusCodes);
    if (codes.length) parts.push('## Status codes', table(['Status', 'Count'], codes));
    const errors = Object.entries(run.errors);
    if (errors.length) parts.push('## Errors', table(['Error', 'Count'], errors));
    return `${parts.join('\n\n')}\n`;
  }

  /** One file that works offline: styles, charts and data are all inside it. */
  function toHtml(run, assets) {
    const data = JSON.stringify(run).replace(/</g, '\\u003c');
    return `<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Load test: ${Results.esc(run.planName)}</title>
<style>${assets['theme.css']}
body { max-width: 1280px; margin: 0 auto; padding: 20px 24px; }
header { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 14px; }</style>
<script>${assets['theme.js']}</script></head>
<body><header><strong>OctoPancake load test report</strong><button id="theme" type="button"></button></header>
<main id="result">${Results.html(run)}</main>
<script type="application/json" id="data">${data}</script>
<script>${assets['results.js']}</script>
<script>Results.attach(document.getElementById('result'), JSON.parse(document.getElementById('data').textContent));</script>
</body></html>
`;
  }

  /** `assets` holds the text of ASSETS and is needed for HTML only. */
  function exportRun(run, format, assets) {
    if (format === 'json') return `${JSON.stringify(run, null, 2)}\n`;
    if (format === 'csv') return toCsv(run);
    if (format === 'md') return toMarkdown(run);
    if (format === 'html') return toHtml(run, assets);
    throw new Error(`Unknown format ${format}`);
  }

  return { ASSETS, exportRun };
}));
