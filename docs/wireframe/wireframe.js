'use strict';
// Fills the wireframes with sample data. Open index.html?theme=dark#result, or click the tabs.
const root = document.documentElement;
root.dataset.theme = new URLSearchParams(location.search).get('theme') || 'light';
const all = (selector, from = document) => [...from.querySelectorAll(selector)];
const TABS = { Plans: 'home', Runs: 'runs', Agents: 'agents', Running: 'running' };
for (const screen of all('.screen')) {
  screen.insertAdjacentHTML('afterbegin', `<header class="bar row"><div class="brand row"><img src="img/logo.svg" alt="">OctoPancake</div><nav>${Object.entries(TABS)
    .filter(([name]) => name !== 'Running' || screen.id === 'running')
    .map(([name, id]) => `<a href="#${id}" class="${screen.dataset.tab === name ? 'on' : ''}">${name === 'Running' ? '<i class="dot"></i>' : ''}${name}</a>`).join('')}</nav><a class="mode">${root.dataset.theme === 'dark' ? '☀ Light' : '☾ Dark'}</a></header>`);
}
all('.mode').forEach((link) => link.addEventListener('click', () => { location.search = `?theme=${root.dataset.theme === 'dark' ? 'light' : 'dark'}`; }));

const KPIS = [['Throughput', '211.6', 'req/s · 4,231 total'], ['p50 latency', '52 ms', 'avg 58 ms'], ['p95 latency', '104 ms', '<span class="good">✓</span> threshold ≤ 500 ms'], ['p99 latency', '122 ms', 'max 139 ms'], ['Error rate', '0.73%', '<span class="good">✓</span> threshold ≤ 5%'], ['Data received', '207 kB', '10.3 kB/s']];
const SO_FAR = { 'Throughput': ['195.4', 'req/s · 2,345 so far'], 'Error rate': ['0.72%', '<span class="good">✓</span> threshold ≤ 5%'], 'Data received': ['115 kB', '9.6 kB/s'] };
all('.kpis').forEach((box) => { box.innerHTML = KPIS.map(([name, ...rest]) => [name, ...((box.closest('#running') && SO_FAR[name]) || rest)]).map(([name, value, note]) => `<div class="kpi">${name}<span class="num">${value}</span><small>${note}</small></div>`).join(''); });

const PER = [['POST', 'Sign in', '/login', '1,070', '53.5', '25', '49', '57', '65', '0%'], ['GET', 'Account', '/account', '1,069', '53.5', '2', '4', '4', '5', '0%'], ['GET', 'Products', '/products', '1,068', '53.4', '50', '99', '116', '132', '0%'], ['POST', 'Checkout', '/checkout', '1,024', '51.2', '89', '128', '134', '139', '3.03%']];
const PER_SO_FAR = [['593', '49.4'], ['592', '49.3'], ['592', '49.3'], ['568', '47.3']];
all('.per').forEach((box) => { const rows = PER.map((row, i) => (box.closest('#running') ? [...row.slice(0, 3), ...PER_SO_FAR[i], ...row.slice(5, 9), i === 3 ? '2.99%' : '0%'] : row)); box.innerHTML = `<h2>Requests</h2><table><tr><th>Method</th><th>Name</th><th>URL</th>${['Count', 'req/s', 'p50 ms', 'p95 ms', 'p99 ms', 'Max ms', 'Error rate'].map((x) => `<th class="n">${x}</th>`).join('')}</tr>${rows.map(([method, name, url, ...n]) => `<tr><td><span class="tag ${method}">${method}</span></td><td><b>${name}</b></td><td><code>{{base_url}}${url}</code></td>${n.map((x) => `<td class="n">${x}</td>`).join('')}</tr>`).join('')}</table>`; });

const RUNS = [['cheer', 'Checkout flow', '2026-12-25 18:00:00', '20', '20 s', '211.6', '52', '104', '122', '0.73%', 'PASS'], ['worried', 'Orders API', '2026-12-25 16:42:10', '100', '60 s', '148.2', '391', '812', '1,204', '3.10%', 'FAIL'], ['happy', 'Checkout flow', '2026-12-25 15:20:31', '20', '7 s', '198.4', '54', '109', '127', '0.68%', 'STOPPED'], ['dizzy', 'Orders API', '2026-12-24 11:05:47', '500', '60 s', '96.7', '2,310', '9,870', '10,000', '41.2%', 'FAIL'], ['happy', 'Search', '2026-12-24 09:12:03', '10', '30 s', '87.3', '31', '66', '80', '0%', 'NO THRESHOLDS']];
all('.runs').forEach((table) => {
  const full = table.classList.contains('all');
  table.innerHTML = `<tr><th>Plan</th><th>Started</th>${['VUs', 'Duration', 'req/s', 'p50 ms', 'p95 ms', 'p99 ms', 'Error rate'].map((x) => `<th class="n">${x}</th>`).join('')}<th>Result</th>${full ? '<th></th>' : ''}</tr>${RUNS.slice(0, full ? 5 : 3).map(([mood, name, at, ...n]) => { const result = n.pop(); return `<tr><td><span class="row"><img src="img/octopus-${mood}.svg" width="26" alt=""><b>${name}</b></span></td><td><code>${at}</code></td>${n.map((x) => `<td class="n">${x}</td>`).join('')}<td><span class="tag ${result.toLowerCase()}">${result}</span></td>${full ? '<td class="n"><span class="b sm">Open</span> <span class="b sm no bad">Delete</span></td>' : ''}</tr>`; }).join('')}`;
});

function spread() { // an example latency distribution: fast hump, long tail
  const f = (v) => (v < 20 ? 0 : ((v - 20) / 26) ** 1.6 * Math.exp(-(v - 20) / 21));
  const x = (v) => 20 + v * 3.6; const y = (v) => 118 - f(v) * 270;
  const curve = Array.from({ length: 221 }, (_, v) => `${x(v)} ${y(v).toFixed(1)}`).join('L');
  const mark = (v, name, value) => `<path d="M${x(v)} 14V118" stroke="var(--ink)" stroke-dasharray="3 3"/><text x="${x(v) + 6}" y="22" style="fill:var(--ink);font-weight:650">${name}</text><text x="${x(v) + 6}" y="36">${value}</text>`;
  return `<svg viewBox="0 0 830 138"><path d="M${curve}V118H20z" fill="var(--s1)" opacity=".2"/><path d="M${curve}" fill="none" stroke="var(--s1)" stroke-width="2"/><path d="M20 118H812" stroke="var(--axis)"/>${mark(68, 'p50', '68 ms')}${mark(136, 'p95', '136 ms')}${mark(174, 'p99', '174 ms')}<text x="20" y="133">fast</text><text x="812" y="133" text-anchor="end">slow</text></svg>`;
}
const lines = { rate: { title: 'Throughput (req/s)', max: 320, names: ['Requests', 'Errors'], data: [(s) => Math.min(5, s + 1) * 46 + 14 * Math.sin(s * 1.7), (s) => (s % 4 === 2 ? 3 : 1)] }, time: { title: 'Latency (ms)', max: 160, limit: null, names: ['avg', 'p95'], data: [(s) => 58 + 7 * Math.sin(s), (s) => 104 + 18 * Math.sin(s * 1.3)] } };
for (const box of all('[data-chart]')) {
  if (box.dataset.chart === 'profile') {
    box.innerHTML = '<svg viewBox="0 0 340 112"><path d="M34 90L110 18H330V90z" fill="var(--s1)" opacity=".18"/><path d="M34 90L110 18H330" fill="none" stroke="var(--s1)" stroke-width="2"/><path d="M34 90H330" stroke="var(--axis)"/><text x="4" y="22">20</text><text x="12" y="94">0</text><text x="32" y="107">0 s</text><text x="102" y="107">5 s</text><text x="306" y="107">20 s</text></svg>';
    continue;
  }
  if (box.dataset.chart === 'spread') { box.innerHTML = spread(); continue; }
  const { title, max, names, data } = lines[box.dataset.chart];
  const count = box.closest('#running') ? 12 : 20;
  const x = (s) => 40 + (s / 19) * 540; const y = (v) => 160 - (v / max) * 146;
  box.innerHTML = `<div class="row between"><h2>${title}</h2><span class="muted">${names.map((name, i) => `<i class="key ${i ? 'two' : ''}"></i>${name}`).join('')}</span></div><svg viewBox="0 0 590 180">${[0, 1, 2, 3, 4].map((i) => `<path d="M40 ${y((max / 4) * i)}H580" stroke="var(--${i ? 'line' : 'axis'})"/><text x="32" y="${y((max / 4) * i) + 4}" text-anchor="end">${(max / 4) * i}</text>`).join('')}${[0, 5, 10, 15].map((s) => `<text x="${x(s)}" y="176" text-anchor="middle">${s}s</text>`).join('')}${data.map((f, i) => `<path fill="none" stroke="var(--s${i + 1})" stroke-width="2" d="${Array.from({ length: count }, (_, s) => `${s ? 'L' : 'M'}${x(s).toFixed(1)} ${y(f(s)).toFixed(1)}`).join('')}"/>`).join('')}</svg>`;
}

// #editor is a screen, #guide/load is a topic of the guide. Closing the guide goes back to the last screen.
let last = 'home';
function show() {
  const [id, topic = 'start'] = (location.hash.slice(1) || 'home').split('/');
  all('.screen').forEach((screen) => screen.classList.toggle('on', screen.id === id));
  all('.guide-text').forEach((text) => { text.hidden = text.id !== `guide/${topic}`; });
  all('.toc a').forEach((link) => link.classList.toggle('on', link.hash === `#guide/${topic}`));
  if (id !== 'guide') last = id;
  const button = document.querySelector('.guide-button');
  button.hidden = ['confirm', 'approve'].includes(id);
  button.textContent = id === 'guide' ? '✕ Close guide' : '? Guide';
  button.href = id === 'guide' ? `#${last}` : '#guide/start';
  scrollTo(0, 0);
}
addEventListener('hashchange', show);
show();
