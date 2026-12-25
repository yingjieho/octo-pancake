'use strict';
// Draws a result. Shared by the window, the HTML report (inlined) and the tests.
(function expose(root, factory) {
  if (typeof module === 'object') module.exports = factory();
  else root.Results = factory();
}(this, () => {
  const MAX_POINTS = 300;
  const PLOT = { left: 52, right: 12, top: 10, bottom: 26 };
  const SIZE = { half: [470, 200], full: [980, 160] };

  const esc = (v) => String(v ?? '').replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
  const num = (v, digits = 0) => (v === null || v === undefined ? '–'
    : Number(v).toLocaleString('en-US', { maximumFractionDigits: digits }));
  const ms = (v) => (v === null || v === undefined ? '–' : `${num(v, v < 10 ? 1 : 0)} ms`);
  const pct = (v) => `${num(v, 2)}%`;

  /** Joins seconds together for long runs. Rates are averaged; p95 and users keep the highest second. */
  function condense(series) {
    const full = series.length > 1 ? series.filter((s) => !s.partial) : series;
    const size = Math.max(1, Math.ceil(full.length / MAX_POINTS));
    const points = [];
    for (let i = 0; i < full.length; i += size) {
      const group = full.slice(i, i + size);
      const timed = group.filter((s) => s.avg !== null);
      const weight = timed.reduce((n, s) => n + s.requests, 0);
      const mean = (key) => group.reduce((n, s) => n + s[key], 0) / group.length;
      points.push({
        second: group[0].second,
        users: Math.max(...group.map((s) => s.users)),
        requests: mean('requests'),
        errors: mean('errors'),
        avg: weight ? timed.reduce((n, s) => n + s.avg * s.requests, 0) / weight : null,
        p95: timed.length ? Math.max(...timed.map((s) => s.p95)) : null,
      });
    }
    return { points, size };
  }

  const CHARTS = [
    { id: 'rate', part: 'charts', size: 'half', title: 'Throughput (req/s)', series: [['requests', 'Requests'], ['errors', 'Errors']], show: (v) => num(v, 1) },
    { id: 'time', part: 'charts', size: 'half', title: 'Latency (ms)', series: [['avg', 'avg'], ['p95', 'p95']], show: ms },
    { id: 'users', part: 'vus', size: 'full', title: 'Active VUs', series: [['users', 'VUs']], show: (v) => num(v) },
  ];

  function niceMax(value) {
    if (value <= 4) return 4;
    const power = 10 ** Math.floor(Math.log10(value));
    return [1, 1.2, 1.6, 2, 2.4, 3.2, 4, 6, 8, 10, 12].map((n) => Math.round(n * power)).find((n) => n >= value && n % 4 === 0);
  }

  const xAt = (i, count, W) => PLOT.left + (count < 2 ? 0 : (i / (count - 1)) * (W - PLOT.left - PLOT.right));
  const yAt = (v, max, H) => H - PLOT.bottom - (v / max) * (H - PLOT.top - PLOT.bottom);

  function chartSvg(chart, points) {
    const [W, H] = SIZE[chart.size];
    const max = niceMax(Math.max(0, ...points.flatMap((p) => chart.series.map(([key]) => p[key] ?? 0))));
    const grid = [0, 1, 2, 3, 4].map((i) => {
      const y = yAt((max * i) / 4, max, H);
      return `<line class="${i ? 'grid' : 'axis'}" x1="${PLOT.left}" x2="${W - PLOT.right}" y1="${y}" y2="${y}"/>`
        + `<text class="tick" x="${PLOT.left - 8}" y="${y + 4}" text-anchor="end">${num((max * i) / 4, 1)}</text>`;
    }).join('');
    const gap = [1, 2, 5, 10, 15, 30, 60].find((n) => (points.length - 1) / n <= 6);
    const marks = points.map((_, i) => i).filter((i) => i % gap === 0);
    const times = marks.map((i) => {
      const anchor = i === 0 ? 'start' : i === points.length - 1 ? 'end' : 'middle';
      return `<text class="tick" x="${xAt(i, points.length, W)}" y="${H - 8}" text-anchor="${anchor}">${points[i].second}s</text>`;
    }).join('');
    const lines = chart.series.map(([key], s) => {
      let path = '';
      let pen = 'M';
      points.forEach((p, i) => {
        if (p[key] === null) { pen = 'M'; return; } // a gap: no replies in that second
        path += `${pen}${xAt(i, points.length, W).toFixed(1)} ${yAt(p[key], max, H).toFixed(1)}`;
        pen = 'L';
      });
      return `<path class="line s${s + 1}" d="${path}"/>`;
    }).join('');
    const [first] = chart.series[0];
    const ys = points.map((p) => yAt(p[first] ?? 0, max, H).toFixed(1));
    const area = `<path class="area" d="M${PLOT.left} ${H - PLOT.bottom}${ys.map((y, i) => `L${xAt(i, points.length, W).toFixed(1)} ${y}`).join('')}V${H - PLOT.bottom}Z"/>`;
    return `<svg viewBox="0 0 ${W} ${H}" role="img" tabindex="0" aria-label="${esc(chart.title)} over time. Use the arrow keys to read values.">`
      + `${grid}${times}${area}${lines}<line class="cross" y1="${PLOT.top}" y2="${H - PLOT.bottom}" hidden/></svg>`;
  }

  function chartsHtml(result, part) {
    const { points, size } = condense(result.series);
    if (!points.length) return part === 'charts' ? '<section class="card muted">Waiting for the first second of data.</section>' : '';
    return `<div class="charts">${CHARTS.filter((chart) => chart.part === part).map((chart) => `<figure class="card chart ${chart.size}" data-chart="${chart.id}">
      <figcaption>${esc(chart.title)}${chart.series.length > 1 ? `<span class="legend">${chart.series.map(([, name], i) => `<span><i class="key s${i + 1}"></i>${esc(name)}</span>`).join('')}</span>` : ''}</figcaption>
      ${chartSvg(chart, points)}<div class="tip" hidden></div></figure>`).join('')}</div>
      ${size > 1 && part === 'charts' ? `<p class="muted note">Each point covers ${size} s. p95 and active VUs show the highest second in it.</p>` : ''}`;
  }

  /** Cells are escaped. A cell made by tag() is already safe markup. */
  const cellHtml = (cell) => (cell?.markup ? cell.markup : esc(cell));
  const table = (heads, rows) => `<div class="scroll"><table><thead><tr>${heads.map(([name, right]) => `<th${right ? ' class="n"' : ''}>${esc(name)}</th>`).join('')}</tr></thead>
    <tbody>${rows.map((row) => `<tr>${row.map((cell, i) => `<td${heads[i][1] ? ' class="n"' : ''}>${cellHtml(cell)}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
  const TAGS = ['PASS', 'FAIL', 'GET', 'POST', 'PUT', 'PATCH', 'DELETE'];
  const tag = (text) => `<span class="tag${TAGS.includes(text) ? ` ${text}` : ''}">${esc(text)}</span>`;
  const cellTag = (text) => ({ markup: tag(text) });

  const REASONS = { 200: 'OK', 201: 'Created', 202: 'Accepted', 204: 'No Content', 301: 'Moved Permanently', 302: 'Found', 304: 'Not Modified', 307: 'Temporary Redirect', 308: 'Permanent Redirect', 400: 'Bad Request', 401: 'Unauthorized', 403: 'Forbidden', 404: 'Not Found', 405: 'Method Not Allowed', 408: 'Request Timeout', 409: 'Conflict', 413: 'Content Too Large', 415: 'Unsupported Media Type', 422: 'Unprocessable Content', 429: 'Too Many Requests', 500: 'Internal Server Error', 501: 'Not Implemented', 502: 'Bad Gateway', 503: 'Service Unavailable', 504: 'Gateway Timeout' };
  /** Threshold names in runs saved by earlier versions. */
  const OLD_NAMES = { '95% answered within': 'p95 latency', 'Errors at most': 'Error rate', 'Requests per second at least': 'Throughput' };
  const metric = (check) => OLD_NAMES[check.name] || check.name;

  function limitText(check, value) {
    return value === null ? 'no data' : `${num(value, 2)}${check.unit === '%' ? '%' : check.unit && ` ${check.unit}`}`;
  }
  const condition = (check) => `${metric(check) === 'Throughput' ? '≥' : '≤'} ${limitText(check, check.limit)}`;

  function size(bytes) {
    if (bytes === null || bytes === undefined) return '–';
    const step = bytes < 1000 ? 0 : Math.min(4, Math.floor(Math.log10(bytes) / 3));
    return `${num(bytes / 1000 ** step, 1)} ${['B', 'kB', 'MB', 'GB', 'TB'][step]}`;
  }
  /** Local time as YYYY-MM-DD HH:MM:SS. */
  function stamp(iso) {
    const at = new Date(iso);
    const two = (n) => String(n).padStart(2, '0');
    return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())} ${two(at.getHours())}:${two(at.getMinutes())}:${two(at.getSeconds())}`;
  }

  const FACES = {
    happy: '<circle cx="212" cy="218" r="19" fill="#1d2757"/><circle cx="300" cy="218" r="19" fill="#1d2757"/><circle cx="219" cy="211" r="6" fill="#fff"/><circle cx="307" cy="211" r="6" fill="#fff"/><path class="ink" d="M236 250c10 13 30 13 40 0"/>',
    cheer: '<path class="ink" d="M194 222c8-20 28-20 36 0M282 222c8-20 28-20 36 0"/><path d="M228 242h56c0 40-56 40-56 0z" fill="#1d2757"/><path d="M242 264c8-8 20-8 28 0-8 9-20 9-28 0z" fill="#ff8a78"/>',
    worried: '<circle cx="212" cy="222" r="17" fill="#1d2757"/><circle cx="300" cy="222" r="17" fill="#1d2757"/><circle cx="218" cy="215" r="6" fill="#fff"/><circle cx="306" cy="215" r="6" fill="#fff"/><path class="ink" d="M190 190l34-12M322 190l-34-12M236 262c10-14 30-14 40 0"/><path d="M352 128c14 20 18 28 18 38a18 18 0 01-36 0c0-10 4-18 18-38z" fill="#9fe3ff"/>',
    dizzy: '<path class="ink" d="M196 204l30 28M226 204l-30 28M286 204l30 28M316 204l-30 28"/><ellipse cx="256" cy="262" rx="17" ry="14" fill="#1d2757"/>',
  };
  const SPARKS = '<path d="M96 108l8 20 20 8-20 8-8 20-8-20-20-8 20-8zM420 72l6 15 15 6-15 6-6 15-6-15-15-6 15-6z" fill="#fff3c4"/>';

  /** The octopus on its pancakes. Moods: happy, cheer, worried, dizzy. */
  function octopus(mood, extra = '') {
    return `<svg class="octopus ${mood} ${extra}" viewBox="66 60 380 384" aria-hidden="true">
      <g fill="#c97f35"><rect x="88" y="374" width="336" height="58" rx="29"/><rect x="100" y="326" width="312" height="56" rx="28"/></g>
      <rect x="88" y="366" width="336" height="46" rx="23" fill="#f3b765"/><path d="M100 350h312v5a27 27 0 01-27 27H127a27 27 0 01-27-27z" fill="#c97f35"/><rect x="100" y="318" width="312" height="44" rx="22" fill="#f8c67c"/>
      <path d="M132 318h248c14 0 22 10 22 22 0 11-8 18-17 18s-15 6-15 17v20c0 9-6 15-14 15s-14-6-14-15v-16c0-9-6-15-15-15H170c-9 0-14 5-14 13s-6 14-13 14-13-6-13-14v-8c0-8-5-11-10-15-14-10-12-36 12-36z" fill="#ffe08a"/>
      ${mood === 'cheer' ? SPARKS : ''}<g class="bob">
      <g fill="none" stroke="#ee6a52" stroke-width="34" stroke-linecap="round"><path d="${mood === 'cheer' ? 'M176 262c-44 6-70-16-74-52M336 262c44 6 70-16 74-52' : 'M190 286c-14 34-46 44-72 30M322 286c14 34 46 44 72 30'}"/><path d="M222 290c-4 34-22 52-46 54M290 290c4 34 22 52 46 54"/></g>
      <path d="M256 82c74 0 118 52 118 116 0 48-18 72-30 98-8 18-30 24-88 24s-80-6-88-24c-12-26-30-50-30-98 0-64 44-116 118-116z" fill="#ff8a70"/>
      <path d="M344 296c-8 18-30 24-88 24s-80-6-88-24c50 12 118 8 146-32 22-32 26-90 6-150 34 21 54 51 54 84 0 48-18 72-30 98z" fill="#ee6a52" opacity=".6"/>
      <path d="M182 150c14-26 36-38 58-41" fill="none" stroke="#ffd9cc" stroke-width="13" stroke-linecap="round"/>
      <g fill="none" stroke="#1d2757" stroke-width="9" stroke-linecap="round" stroke-linejoin="round">${FACES[mood].replaceAll('class="ink"', '').replaceAll('fill="', 'stroke="none" fill="')}</g>
      <g fill="#ff6f61" opacity=".75"><ellipse cx="180" cy="250" rx="16" ry="10"/><ellipse cx="332" cy="250" rx="16" ry="10"/></g></g></svg>`;
  }

  /** The face shows how the site coped. Meeting the goals counts for more than a few errors. */
  function moodOf({ status, verdict, summary: s }) {
    if (status !== 'running' && !s.requests) return 'worried';
    if (s.errorRatePct > 10) return 'dizzy';
    if (verdict === 'pass') return 'cheer';
    return s.errorRatePct > 1 || verdict === 'fail' ? 'worried' : 'happy';
  }

  function label({ status, verdict }) {
    if (status === 'running') return 'RUNNING';
    if (status === 'stopped' || verdict === 'unfinished') return 'STOPPED';
    return { pass: 'PASS', fail: 'FAIL' }[verdict] || 'NO THRESHOLDS';
  }

  /** What the label rests on, in one line. */
  function headline(result) {
    const { summary: s, checks = [] } = result;
    if (result.status === 'running') return `${num(result.activeUsers)} of ${num(result.load.users)} VUs active`;
    if (!s.requests) return 'No requests were sent';
    if (label(result) === 'STOPPED') return `Stopped after ${num(result.elapsedSec, 1)} s${checks.length ? ', thresholds not evaluated' : ''}`;
    if (!checks.length) return 'Completed without thresholds';
    return `${checks.filter((c) => c.pass).length} of ${checks.length} threshold${checks.length === 1 ? '' : 's'} met`;
  }

  function statusHtml(result) {
    const { summary: s, load } = result;
    const running = result.status === 'running';
    const mood = moodOf(result);
    const value = (text) => `<code>${esc(text)}</code>`;
    const waiting = running && result.elapsedSec >= load.durationSec;
    const facts = running
      ? `${value(`${num(Math.min(result.elapsedSec, load.durationSec))} s / ${num(load.durationSec, 1)} s`)}${waiting ? ' · waiting for open requests' : ''}`
      : `${value(stamp(result.startedAt))} · ${value(num(load.users))} VUs · ramp-up ${value(`${num(load.rampUpSec ?? 0, 1)} s`)} · duration ${value(`${num(result.elapsedSec, 1)} s`)}`;
    return `<section class="card status"><div class="face" data-part="face" data-same="${mood}">${octopus(mood)}</div>
      <div data-part="say"><div class="title-line"><h1>${esc(result.planName)}</h1>${tag(label(result))}${result.startedBy ? '<span class="tag">AGENT</span>' : ''}<span>${esc(headline(result))}</span></div>
        <p class="muted">${facts}${result.startedBy ? ` · started by ${esc(result.startedBy)}` : ''}</p>
        <p class="muted">${value(num(s.iterations + s.failedIterations))} iterations, ${value(num(s.failedIterations))} failed</p>
        ${running ? `<progress max="100" value="${Math.min(100, (result.elapsedSec / load.durationSec) * 100).toFixed(1)}" aria-label="Elapsed time"></progress>` : ''}</div>
      <div class="actions"></div></section>`;
  }

  function kpisHtml(result) {
    const s = result.summary;
    const note = (name, other) => {
      const check = result.checks?.find((c) => metric(c) === name);
      if (check && label(result) === 'STOPPED') return `threshold ${esc(condition(check))}`;
      return check && s.requests ? `<span class="${check.pass ? 'good' : 'bad'}">${check.pass ? '✓' : '✕'} threshold ${esc(condition(check))}</span>` : other;
    };
    const alarm = s.errors > 0 && ['worried', 'dizzy'].includes(moodOf(result));
    return [
      ['Throughput', num(s.rps, 1), note('Throughput', `req/s · ${num(s.requests)} total`)],
      ['p50 latency', ms(s.p50), `avg ${ms(s.avg)}`],
      ['p95 latency', ms(s.p95), note('p95 latency', `p90 ${ms(s.p90)}`)],
      ['p99 latency', ms(s.p99), `max ${ms(s.max)}`],
      ['Error rate', pct(s.errorRatePct), note('Error rate', `${num(s.errors)} of ${num(s.requests)}`), alarm && 'alarm'],
      ['Data received', size(s.bytes), result.elapsedSec > 0 ? `${size(s.bytes / result.elapsedSec)}/s` : '–'],
    ].map(([name, value, hint, look]) => `<div class="kpi${look ? ` ${look}` : ''}">${name}<strong>${value}</strong><small>${hint}</small></div>`).join('');
  }

  function tablesHtml(result) {
    const several = new Set(result.steps.map((s) => s.journey)).size > 1;
    const requests = `<section class="card"><h2>Requests</h2>${table(
      [...(several ? [['Scenario']] : []), ['Method'], ['Name'], ['URL'], ['Count', true], ['req/s', true], ['p50', true], ['p95', true], ['p99', true], ['Max', true], ['Error rate', true]],
      result.steps.map((s) => [...(several ? [s.journey] : []), cellTag(s.method), s.name, { markup: `<code>${esc(s.url)}</code>` }, num(s.requests), num(s.rps, 1), ms(s.p50), ms(s.p95), ms(s.p99), ms(s.max), pct(s.errorRatePct)]))}</section>`;
    const checks = result.checks?.length ? table([['Metric'], ['Condition'], ['Actual', true], ['Result']],
      result.checks.map((c) => [metric(c), { markup: `<code>${esc(condition(c))}</code>` }, limitText(c, c.actual),
        ['PASS', 'FAIL'].includes(label(result)) ? cellTag(c.pass ? 'PASS' : 'FAIL') : 'Not evaluated'])) : '<p class="muted">None set.</p>';
    const share = (n) => pct(result.summary.requests ? (n / result.summary.requests) * 100 : 0);
    const replies = [
      ...Object.entries(result.statusCodes).map(([code, n]) => ['Status', `${code}${REASONS[code] ? ` ${REASONS[code]}` : ''}`, num(n), share(n)]),
      ...Object.entries(result.errors).sort((a, b) => b[1] - a[1]).map(([text, n]) => ['Error', text, num(n), share(n)]),
    ];
    return `${requests}<div class="pair"><section class="card"><h2>Thresholds</h2>${checks}</section>
      <section class="card"><h2 data-help="errors">Responses and errors</h2>${replies.length ? table([['Type'], ['Status or error'], ['Count', true], ['Share', true]], replies) : '<p class="muted">No responses yet.</p>'}</section></div>`;
  }

  function dataHtml(result) {
    const { points } = condense(result.series);
    return `<details class="card" data-keep="timeline"><summary>Time series data</summary>${table(
      [['Second', true], ['Active VUs', true], ['req/s', true], ['Errors/s', true], ['avg', true], ['p95', true]],
      points.map((p) => [p.second, num(p.users), num(p.requests, 1), num(p.errors, 1), ms(p.avg), ms(p.p95)]))}</details>`;
  }
  const html = (result) => `${statusHtml(result)}<div data-part="kpis" class="kpis">${kpisHtml(result)}</div><div data-part="charts">${chartsHtml(result, 'charts')}</div><div data-part="tables">${tablesHtml(result)}</div><div data-part="vus">${chartsHtml(result, 'vus')}</div><div data-part="data">${dataHtml(result)}</div>`;

  /** Adds the crosshair and tooltip to charts that are already on the page. */
  function attach(container, result) {
    const { points } = condense(result.series);
    for (const figure of container.querySelectorAll('[data-chart]')) {
      const chart = CHARTS.find((c) => c.id === figure.dataset.chart);
      const svg = figure.querySelector('svg');
      const [W] = SIZE[chart.size];
      const cross = figure.querySelector('.cross');
      const tip = figure.querySelector('.tip');
      let current = points.length - 1;
      const hide = () => { tip.hidden = true; cross.setAttribute('hidden', ''); };
      const show = (index) => {
        current = Math.max(0, Math.min(points.length - 1, index));
        const x = xAt(current, points.length, W);
        cross.setAttribute('x1', x);
        cross.setAttribute('x2', x);
        cross.removeAttribute('hidden');
        tip.replaceChildren();
        const head = document.createElement('div');
        head.textContent = `${points[current].second}s`;
        tip.append(head);
        chart.series.forEach(([key, name], i) => {
          const row = document.createElement('div');
          const mark = document.createElement('i');
          mark.className = `key s${i + 1}`;
          const value = document.createElement('strong');
          value.textContent = chart.show(points[current][key]);
          row.append(mark, value, ` ${name}`);
          tip.append(row);
        });
        tip.hidden = false;
        const box = svg.getBoundingClientRect();
        const px = box.left - figure.getBoundingClientRect().left + (x / W) * box.width;
        tip.style.left = `${px + tip.offsetWidth + 20 > figure.clientWidth ? px - tip.offsetWidth - 10 : px + 10}px`;
      };
      svg.addEventListener('pointermove', (event) => {
        const box = svg.getBoundingClientRect();
        const x = ((event.clientX - box.left) / box.width) * W;
        show(Math.round(((x - PLOT.left) / (W - PLOT.left - PLOT.right)) * (points.length - 1)));
      });
      svg.addEventListener('pointerleave', hide);
      svg.addEventListener('focus', () => { if (svg.matches(':focus-visible')) show(current); });
      svg.addEventListener('blur', hide);
      svg.addEventListener('keydown', (event) => {
        const move = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
        if (move) { event.preventDefault(); show(current + move); }
      });
    }
  }

  /** Draws or refreshes a result without closing open tables or the chart being read. */
  function render(container, result) {
    const next = document.createElement('template');
    next.innerHTML = html(result);
    container.dataset.state = label(result);
    const parts = [...container.querySelectorAll('[data-part]')];
    if (container.dataset.run !== result.id || !parts.length) {
      container.replaceChildren(next.content);
      container.dataset.run = result.id;
      return attach(container, result);
    }
    for (const part of parts) {
      const fresh = next.content.querySelector(`[data-part="${part.dataset.part}"]`);
      if (part.dataset.same && part.dataset.same === fresh.dataset.same) continue; // keeps the animation smooth
      const busy = part.querySelector('.tip:not([hidden])');
      const reading = part.dataset.part === 'data' && part.contains(document.activeElement);
      if ((busy || reading) && result.status === 'running') continue;
      for (const open of part.querySelectorAll('details[open][data-keep]')) {
        fresh.querySelector(`[data-keep="${open.dataset.keep}"]`)?.setAttribute('open', '');
      }
      const scrolled = [...part.querySelectorAll('.scroll')].map((box) => box.scrollTop);
      part.replaceWith(fresh);
      fresh.querySelectorAll('.scroll').forEach((box, i) => { box.scrollTop = scrolled[i] ?? 0; });
      if (fresh.querySelector('[data-chart]')) attach(fresh, result);
    }
  }

  return { render, attach, html, headline, label, octopus, moodOf, condense, niceMax, esc, num, ms, pct, size, stamp, tag, metric, condition, limitText };
}));
