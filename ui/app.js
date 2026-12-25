'use strict';
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const main = document.getElementById('main');
const PRESETS = {
  Smoke: { users: 5, rampUpSec: 3, durationSec: 15 },
  Load: { users: 25, rampUpSec: 10, durationSec: 30 },
  Stress: { users: 100, rampUpSec: 20, durationSec: 60 },
};
const state = {
  view: 'home', plans: [], planId: null, runs: [], run: null, live: null, running: false, problems: null, debug: null, debugging: false,
  agents: { access: {}, hosts: [], activity: [] }, question: null,
  open: new Set(), tabs: new Map(), topic: Guide.TOPICS[0].id, back: null, quick: { method: 'GET', url: '', ...PRESETS.Smoke },
};

const SAMPLE = 'http://localhost:4717';
const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];

// --- Building blocks ---
/** Builds an element. Text always goes in as text, never as HTML. */
function h(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
    else if (key in node && !key.startsWith('aria')) node[key] = value;
    else node.setAttribute(key, value);
  }
  node.append(...children.flat().filter((c) => c !== null && c !== undefined && c !== false));
  return node;
}
const button = (text, onclick, className = '') => h('button', { type: 'button', className, onclick }, text);
/** A name that opens something. Long ones are cut after two lines. */
const link = (text, onclick) => button(h('span', { title: text }, text), onclick, 'link');
const secs = (n) => `${Results.num(n, 1)} s`;
const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;
const RUN_KEY = /Mac/.test(navigator.platform) ? '⌘↵' : 'Ctrl+↵';
const runLabel = () => (state.running ? ['Run in progress'] : ['Run ', h('kbd', { 'aria-hidden': 'true' }, RUN_KEY)]);

function newId() {
  if (crypto.randomUUID) return crypto.randomUUID();
  return [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('');
}
const newStep = (fields) => ({ id: newId(), name: 'Request 1', method: 'GET', url: '', headers: [], body: '', expectStatus: '', extract: [], thinkMs: 0, ...fields });
const newJourney = (name, steps) => ({ id: newId(), name, weight: 1, steps });
const loadOf = ({ users, rampUpSec, durationSec }) => ({ users, rampUpSec, durationSec, timeoutMs: 10000 });
const newPlan = (fields) => ({
  id: newId(), name: 'New plan', journeys: [newJourney('Main', [newStep()])], variables: [],
  load: loadOf(PRESETS.Smoke), thresholds: { p95Ms: null, errorRatePct: null, minRps: null }, ...fields,
});

function toast(text) {
  const note = h('div', { className: 'toast' }, text);
  document.getElementById('toasts').append(note);
  setTimeout(() => note.remove(), 6000);
}
function showError(error) {
  console.error(error);
  toast(`Error: ${error.message || error}`);
}
const guard = (work) => async (...args) => {
  try { await work(...args); } catch (error) { showError(error); }
};

/** Asks a question. Resolves to true only when the action button is pressed. */
function ask({ title, lead, items, facts, text, action, danger }) {
  const dialog = document.getElementById('dialog');
  dialog.setAttribute('aria-labelledby', 'dialog-title');
  dialog.replaceChildren(...[h('h2', { id: 'dialog-title' }, title), lead && h('p', {}, lead),
    items && h('ul', {}, items.map((i) => h('li', {}, i))),
    facts && h('dl', {}, facts.flatMap(([name, value]) => [h('dt', {}, name), h('dd', {}, value)])),
    h('p', { className: 'muted' }, text),
    h('div', { className: 'row' },
      h('button', { type: 'button', autofocus: true, onclick: () => dialog.close('no') }, 'Cancel'),
      button(action, () => dialog.close('yes'), danger ? 'danger' : 'primary'))].filter(Boolean));
  dialog.returnValue = 'no';
  dialog.showModal();
  return new Promise((resolve) => { dialog.addEventListener('close', () => resolve(dialog.returnValue === 'yes'), { once: true }); });
}

/** Ignores a second press while the first is still being handled. */
function once(work) {
  let busy = false;
  return guard(async () => {
    if (busy) return;
    busy = true;
    try { await work(); } finally { busy = false; }
  });
}

// --- Saving: changes are saved by themselves shortly after typing stops ---
const currentPlan = () => state.plans.find((p) => p.id === state.planId);
const unsaved = new Map();
let saveTimer;
function changed() {
  const plan = currentPlan();
  unsaved.set(plan.id, plan);
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => flush().catch(showError), 300);
  setSaved('Saving…');
}
/** One save at a time: each needs the version number the last one returned. */
let saving = Promise.resolve();
function flush() {
  clearTimeout(saveTimer);
  saving = saving.catch(() => {}).then(saveAll);
  return saving;
}
async function saveAll() {
  const waiting = [...unsaved.values()];
  unsaved.clear();
  await Promise.all(waiting.map(async (plan) => {
    let reply;
    try {
      reply = await invoke('save_plan', { plan });
    } catch (error) {
      if (!unsaved.has(plan.id)) unsaved.set(plan.id, plan); // tried again with the next save
      setSaved('Not saved');
      throw error;
    }
    if (reply.status === 'saved') plan.version = reply.version;
    else {
      if (unsaved.get(plan.id) === plan) unsaved.delete(plan.id); // more typing on the same old copy
      const newer = (await invoke('list_plans')).find((p) => p.id === plan.id);
      if (newer) takePlan(newer, 'An agent', true);
      else toast(`"${plan.name}" no longer exists, so your last edit was not saved.`);
    }
  }));
  if (!unsaved.size) setSaved('Saved');
}
/** Puts an agent's newer plan in place. Other plans keep their objects, because an open form is tied to its own. */
const arrived = new Map(); // plans agents saved while the list was loading
function takePlan(plan, by, refused = false) {
  arrived.set(plan.id, plan);
  const at = state.plans.findIndex((p) => p.id === plan.id);
  if (at >= 0 && plan.version <= state.plans[at].version) {
    if (refused) toast(`${by} changed "${plan.name}" first, so your last edit was not saved.`);
    return;
  }
  if (at >= 0) state.plans[at] = plan;
  else state.plans.push(plan);
  const lost = unsaved.delete(plan.id) || refused;
  const open = plan.id === state.planId && [state.view, state.view === 'guide' && state.back.view].includes('plan');
  if (open) Object.assign(state, { debug: null, problems: null });
  if (open || state.view === 'home') render();
  if (open || lost) toast(`${by} changed ${open ? 'this plan' : `"${plan.name}"`}, so the newer version is shown.${lost ? ' Your last edit was not saved.' : ''}`);
}
function setSaved(text) {
  const label = document.getElementById('saved');
  if (label) label.textContent = text;
}
addEventListener('beforeunload', () => { flush().catch(() => {}); });
addEventListener('blur', () => { flush().catch(showError); });

async function loadPlans() {
  await flush();
  arrived.clear();
  const loaded = new Map((await invoke('list_plans')).map((plan) => [plan.id, plan]));
  for (const [id, plan] of arrived) if (!(loaded.get(id)?.version >= plan.version)) loaded.set(id, plan);
  state.plans = [...loaded.values()].sort((a, b) => a.name.localeCompare(b.name));
}
async function loadRuns() {
  state.runs = (await invoke('list_runs')).sort((a, b) => b.startedAt.localeCompare(a.startedAt));
}
async function addPlan(plan) {
  await invoke('save_plan', { plan });
  await loadPlans();
  openPlan(plan.id);
}

// --- Plans ---
/** "api.com" -> "https://api.com"; this computer gets http. */
function fullUrl(text) {
  const url = text.trim();
  if (/^https?:\/\//i.test(url)) return url;
  return `${/^(localhost|127\.|\[::1\])/.test(url) ? 'http' : 'https'}://${url}`;
}

/** The hosts a plan talks to, for display only. The engine works out the real list before a run. */
function target(plan) {
  const values = new Map(plan.variables.map((v) => [v.key.trim(), v.value]));
  const hosts = new Set();
  for (const { url } of plan.journeys.flatMap((journey) => journey.steps)) {
    try {
      hosts.add(new URL(url.trim().replace(/\{\{\s*([^{}]+?)\s*\}\}/g, (whole, name) => values.get(name) ?? whole)).host);
    } catch { /* not a full URL yet */ }
  }
  const [first] = hosts;
  if (!first) return '–';
  return hosts.size > 1 ? `${first} +${hosts.size - 1}` : first;
}

const quickRun = once(async () => {
  if (state.running) return;
  const { method, url: text, users, rampUpSec, durationSec } = state.quick;
  let url;
  try {
    url = new URL(fullUrl(text));
    if (!url.hostname) throw new Error('no host');
  } catch {
    toast('Invalid URL. Expected something like https://api.example.com/v1/orders');
    return;
  }
  const path = url.pathname === '/' ? '' : url.pathname;
  await addPlan(newPlan({ name: `${url.host}${path}`, load: loadOf({ users, rampUpSec, durationSec }), journeys: [newJourney('Main', [newStep({ name: path || url.host, method, url: url.href })])] }));
  await start();
});

const addSample = once(() => addPlan(newPlan({
  name: 'Sample: checkout flow',
  load: { users: 20, rampUpSec: 5, durationSec: 20, timeoutMs: 10000 },
  thresholds: { p95Ms: 500, errorRatePct: 5, minRps: null },
  variables: [{ key: 'base_url', value: SAMPLE }],
  journeys: [newJourney('Buy pancakes', [
    newStep({ name: 'Sign in', method: 'POST', url: '{{base_url}}/login', body: '{"user": "visitor-{{$user}}"}', extract: [{ name: 'token', from: 'json', path: 'token' }] }),
    newStep({ name: 'Account', url: '{{base_url}}/account', headers: [{ key: 'Authorization', value: 'Bearer {{token}}' }] }),
    newStep({ name: 'Products', url: '{{base_url}}/products', thinkMs: 200 }),
    newStep({ name: 'Checkout', method: 'POST', url: '{{base_url}}/checkout', body: '{"item": 1}' }),
  ])],
})));

/** Turns fixed drawings from this app into elements. Never pass it anything a person or a site wrote. */
function art(markup) {
  const holder = document.createElement('template');
  holder.innerHTML = markup;
  return holder.content.firstElementChild;
}
const tag = (text, look = text) => h('span', { className: `tag ${look}` }, text);

const WAVE = (y, size) => `M0 ${y}q180 -${size} 360 0${'t360 0'.repeat(9)}V70H0z`;
const SEA = (look, y, size) => `<svg class="sea ${look}" viewBox="0 0 2880 70" preserveAspectRatio="none" aria-hidden="true"><path d="${WAVE(y, size)}"/></svg>`;

function quickForm() {
  const { quick } = state;
  const set = (key, isNumber) => (event) => {
    quick[key] = isNumber ? (event.target.value === '' ? null : Number(event.target.value)) : event.target.value;
    mark();
  };
  const cell = (label, control) => h('label', {}, label, control);
  const number = (key, label, max) => cell(label, h('input', { id: `quick-${key}`, type: 'number', min: 0, max, step: 'any', value: quick[key] ?? '', oninput: set(key, true) }));
  const presets = Object.entries(PRESETS).map(([name, load]) => [load, button(`${name} · ${load.users} VUs · ${secs(load.durationSec)}`, () => { Object.assign(quick, load); render(); }, 'small')]);
  const mark = () => presets.forEach(([load, control]) => control.setAttribute('aria-pressed', String(Object.keys(load).every((key) => load[key] === quick[key]))));
  mark();
  return h('form', { id: 'quick', className: 'quick', onsubmit: (event) => { event.preventDefault(); quickRun(); } },
    h('div', { className: 'line' },
      cell('Method', h('select', { id: 'quick-method', oninput: set('method') }, METHODS.map((m) => h('option', { value: m, selected: m === quick.method }, m)))),
      cell('URL', h('input', { id: 'quick-url', value: quick.url, placeholder: 'https://api.example.com/v1/orders', spellcheck: false, autocapitalize: 'off', oninput: set('url') })),
      number('users', 'VUs', 500), number('rampUpSec', 'Ramp-up (s)', 3600), number('durationSec', 'Duration (s)', 3600),
      h('button', { className: 'primary', disabled: state.running }, runLabel())),
    h('div', { className: 'row presets', role: 'group', 'aria-label': 'Load presets' }, h('span', {}, 'Presets'), presets.map(([, control]) => control)));
}

function plansTable() {
  const { ms, pct, label } = Results;
  if (!state.plans.length) return h('p', { className: 'muted' }, 'No plans yet. Use quick run above, or add the sample plan: it targets a server inside this app.');
  const latest = new Map();
  for (const run of state.runs) if (!latest.has(run.planId)) latest.set(run.planId, run); // newest first
  const at = (plan) => latest.get(plan.id)?.startedAt || '';
  const heads = [['Name'], ['Target'], ['Requests', 1], ['VUs', 1], ['Ramp-up', 1], ['Duration', 1], ['Last run'], ['p95', 1], ['Error rate', 1], ['', 1]];
  return grid('plans', heads, [...state.plans].sort((a, b) => at(b).localeCompare(at(a))).map((plan) => {
    const last = latest.get(plan.id);
    const { users, rampUpSec, durationSec } = plan.load;
    return [link(plan.name || 'Unnamed plan', () => openPlan(plan.id)), h('code', {}, target(plan)),
      plan.journeys.reduce((n, journey) => n + journey.steps.length, 0), users ?? '–', secs(rampUpSec ?? 0), secs(durationSec ?? 0),
      last ? tag(label(last)) : h('span', { className: 'muted' }, 'Never run'), last ? ms(last.summary.p95) : '–', last ? pct(last.summary.errorRatePct) : '–',
      h('button', { type: 'button', className: 'small primary', 'aria-label': `Run ${plan.name}`, disabled: state.running, onclick: guard(async () => { openPlan(plan.id); await start(); }) }, 'Run')];
  }));
}

/** A table from headings ([text, is a number]) and rows of text or elements. */
function grid(look, heads, rows) {
  const side = (i) => (heads[i][1] ? 'n' : '');
  return h('div', { className: `wide ${look}` }, h('table', {},
    h('thead', {}, h('tr', {}, heads.map(([text], i) => h('th', { className: side(i) }, text)))),
    h('tbody', {}, rows.map((cells) => h('tr', {}, cells.map((cell, i) => h('td', { className: side(i) }, cell instanceof Node ? cell : String(cell))))))));
}

const homeView = () => [
  h('section', { className: 'banner' }, art(SEA('back', 26, 24)), h('div', { className: 'raft' }, art(Results.octopus('happy'))), art(SEA('front', 48, 18)),
    h('div', { className: 'pitch' }, h('h1', {}, 'Quick run'), quickForm())),
  h('section', { className: 'card' }, h('div', { className: 'row between' }, h('h2', {}, 'Test plans'),
    h('div', { className: 'row' }, button('Add sample plan', addSample, 'small'), button('+ New plan', createPlan, 'small'))), plansTable()),
  state.runs.length > 0 && h('section', { className: 'card' }, h('div', { className: 'row between' }, h('h2', {}, 'Recent runs'), button('All runs', showHistory, 'small')), runsTable(state.runs.slice(0, 5))),
];

// --- Editor ---
function input(object, key, { label, type = 'text', placeholder, wide, options, area, onchange, max } = {}) {
  const set = (event) => {
    const { value } = event.target;
    object[key] = type === 'number' ? (value === '' ? null : Number(value)) : value;
    changed();
    onchange?.();
  };
  const props = { oninput: set, value: object[key] ?? '', placeholder: placeholder || '', 'aria-label': label };
  let control;
  if (options) {
    control = h('select', { oninput: set, 'aria-label': label }, options.map(([value, text]) => h('option', { value, selected: value === object[key] }, text)));
  } else if (area) {
    control = h('textarea', { ...props, spellcheck: false });
  } else {
    control = h('input', { type, ...props, spellcheck: false, autocapitalize: 'off' });
    if (type === 'number') Object.assign(control, { min: 0, max: max ?? '', step: 'any' });
  }
  return { control, field: h('label', { className: wide ? 'wide' : '' }, label, control) };
}
const field = (object, key, options) => input(object, key, options).field;
const bare = (object, key, options) => input(object, key, options).control;
const edit = (work) => () => { work(); state.debug = null; changed(); render(); };

function rows(title, items, blank, cells) {
  return h('div', { className: 'group' },
    items.map((item, i) => h('div', { className: 'row' }, cells(item),
      h('button', { type: 'button', className: 'small quiet', 'aria-label': `Remove ${title}`, onclick: edit(() => items.splice(i, 1)) }, '✕'))),
    h('div', { className: 'row' }, button(`+ Add ${title}`, edit(() => items.push(blank())), 'small')));
}
const pairCells = (item) => [bare(item, 'key', { label: 'Name', placeholder: 'name' }), bare(item, 'value', { label: 'Value', placeholder: 'value' })];

const tabLabel = (name, count) => (count ? `${name} (${count})` : name);
/** Request settings in tabs. Only the open tab is drawn. */
function tabs(step, pages) {
  const names = Object.keys(pages);
  if (!state.tabs.has(step.id)) state.tabs.set(step.id, step.body ? 'Body' : 'Headers');
  const open = state.tabs.get(step.id);
  const idOf = (name) => `tab-${step.id}-${name.replace(' ', '-')}`;
  const show = (name) => { state.tabs.set(step.id, name); render(); };
  const move = (event) => {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!by) return;
    event.preventDefault();
    const next = names[(names.indexOf(open) + by + names.length) % names.length];
    show(next);
    document.getElementById(idOf(next)).focus();
  };
  return [h('div', { className: 'tabs', role: 'tablist', onkeydown: move }, names.map((name) =>
    h('button', { type: 'button', id: idOf(name), role: 'tab', 'aria-controls': `panel-${step.id}`, 'aria-selected': String(name === open), tabIndex: name === open ? 0 : -1, onclick: () => show(name) },
      tabLabel(name, pages[name].count)))),
  h('div', { role: 'tabpanel', id: `panel-${step.id}`, 'aria-labelledby': idOf(open) }, pages[open].body())];
}

function debugChips(result) {
  if (!result) return [];
  if (result.skipped) return [h('span', { className: 'muted' }, 'not sent')];
  return [result.status ? tag(String(result.status), result.error ? 'FAIL' : 'PASS') : tag('ERROR', 'FAIL'), result.ms !== null && h('code', { className: 'muted' }, Results.ms(result.ms))];
}

function requestCard(step, index, journey, result) {
  const method = h('span', {});
  const name = h('strong', {});
  const url = h('code', { className: 'url muted' });
  const think = h('span', { className: 'muted' });
  const assertions = () => (step.expectStatus.trim() ? 1 : 0);
  const refresh = () => {
    method.className = `tag ${step.method}`;
    method.textContent = step.method;
    name.textContent = step.name;
    url.textContent = step.url || 'no URL';
    think.textContent = step.thinkMs > 0 ? `think ${step.thinkMs} ms` : '';
  };
  refresh();
  const move = (by) => edit(() => { journey.steps.splice(index + by, 0, ...journey.steps.splice(index, 1)); });
  const card = h('details', { className: 'req', open: state.open.has(step.id) },
    h('summary', {}, method, name, url, think, debugChips(result)),
    h('div', { className: 'body' },
      h('div', { className: 'request' },
        field(step, 'method', { label: 'Method', options: METHODS.map((m) => [m, m]), onchange: refresh }),
        field(step, 'url', { label: 'URL', placeholder: 'https://api.example.com/v1/orders', onchange: refresh }),
        field(step, 'name', { label: 'Name', onchange: refresh })),
      tabs(step, {
        Headers: { count: step.headers.length, body: () => rows('header', step.headers, () => ({ key: '', value: '' }), pairCells) },
        Body: { count: 0, body: () => bare(step, 'body', { label: 'Request body', placeholder: '{"item": 1}', area: true }) },
        Extract: { count: step.extract.length, body: () => [h('p', { className: 'muted' }, 'Saves part of the response as {{variable}} for later requests in the scenario.'),
          rows('extractor', step.extract, () => ({ name: '', from: 'json', path: '' }), (rule) => [
            bare(rule, 'name', { label: 'Variable', placeholder: 'token' }),
            bare(rule, 'from', { label: 'Source', options: [['json', 'JSON path'], ['header', 'Header'], ['regex', 'Regex']] }),
            bare(rule, 'path', { label: 'Expression', placeholder: 'data.token' })])] },
        Assertions: { count: assertions(), body: () => field(step, 'expectStatus', { label: 'Expected status codes, comma separated', placeholder: 'any below 400', onchange: () => { document.getElementById(`tab-${step.id}-Assertions`).textContent = tabLabel('Assertions', assertions()); } }) },
        'Think time': { count: 0, body: () => field(step, 'thinkMs', { label: 'Delay after this request (ms)', type: 'number', onchange: refresh }) },
      }),
      result?.preview && h('div', { className: 'group' }, h('p', { className: 'muted' }, 'Debug response'), h('pre', { tabIndex: 0 }, result.preview)),
      h('div', { className: 'row group' },
        index > 0 && button('Move up', move(-1), 'small'),
        index < journey.steps.length - 1 && button('Move down', move(1), 'small'),
        button('Duplicate', edit(() => journey.steps.splice(index + 1, 0, { ...structuredClone(step), id: newId(), name: `${step.name} (copy)` })), 'small'),
        button('Remove', edit(() => journey.steps.splice(index, 1)), 'small quiet danger'))));
  card.addEventListener('toggle', () => { state.open[card.open ? 'add' : 'delete'](step.id); });
  return h('li', {}, card, result?.error && h('p', { className: 'bad' }, `✕ ${result.error}`));
}

function scenarioCard(journey, index, plan, debug) {
  const several = plan.journeys.length > 1;
  const weighted = several || !(journey.weight > 0); // a lone scenario without a weight can't run, so show it
  return h('section', { className: 'card' },
    weighted ? h('div', { className: 'fields' },
      field(journey, 'name', { label: 'Scenario' }),
      field(journey, 'weight', { label: 'Weight', type: 'number' }))
      : h('div', { className: 'row between' }, h('h2', {}, `Scenario: ${journey.name}`, help('requests')), h('span', { className: 'muted' }, 'Weight ', h('code', {}, '100%'))),
    h('ol', { className: 'reqs' }, journey.steps.map((step, i) => requestCard(step, i, journey, debug?.get(step.id)))),
    h('div', { className: 'row' },
      button('+ Request', edit(() => {
        const step = newStep({ name: `Request ${journey.steps.length + 1}`, url: journey.steps.at(-1)?.url || '' });
        journey.steps.push(step);
        state.open.add(step.id);
      }), 'small'),
      index === plan.journeys.length - 1 && button('+ Scenario', edit(() => plan.journeys.push(newJourney(`Scenario ${plan.journeys.length + 1}`, [newStep()]))), 'small'),
      several && button('Remove scenario', edit(() => {
        plan.journeys.splice(index, 1);
        if (plan.journeys.length === 1) plan.journeys[0].weight = 1;
      }), 'small quiet danger')));
}

/** Active users over time: a ramp, then flat until the end. */
function profileSvg({ users, rampUpSec, durationSec }) {
  const total = Math.max(Number(durationSec) || 0, 0.001);
  const ramp = Math.min(Number(rampUpSec) || 0, total);
  const x = 40 + (ramp / total) * 290;
  const text = (at, y, value, anchor) => `<text class="tick" x="${at}" y="${y}" text-anchor="${anchor}">${Results.esc(value)}</text>`;
  const shape = `M40 90L${x.toFixed(1)} 16H330`;
  return `<svg viewBox="0 0 340 112" aria-hidden="true"><path class="area" d="${shape}V90z"/><path class="line" d="${shape}"/><path class="axis" d="M40 90H330"/>
    ${text(34, 20, Results.num(users ?? 0), 'end')}${text(34, 94, 0, 'end')}${text(40, 107, '0 s', 'middle')}${x > 85 && x < 275 ? text(x, 107, secs(ramp), 'middle') : ''}${text(330, 107, secs(durationSec ?? 0), 'end')}</svg>`;
}

function profileCard({ load }) {
  const picture = h('div', { className: 'chart' });
  const refresh = () => picture.replaceChildren(art(profileSvg(load)));
  refresh();
  const number = (key, label, max) => field(load, key, { label, type: 'number', max, onchange: refresh });
  return h('section', { className: 'card' }, h('h2', {}, 'Load profile', help('load')), picture,
    h('div', { className: 'fields' }, number('users', 'Virtual users (max 500)', 500), number('rampUpSec', 'Ramp-up (s)', 3600), number('durationSec', 'Duration (s, max 3600)', 3600), number('timeoutMs', 'Request timeout (ms)', 120000)),
    h('p', { className: 'muted group' }, 'Closed model: each VU waits for a response before its next request.'));
}

const thresholdsCard = ({ thresholds }) => h('section', { className: 'card' }, h('h2', {}, 'Thresholds', help('thresholds')),
  h('div', { className: 'thresholds' }, [['p95Ms', 'p95 latency', '≤', 'ms'], ['errorRatePct', 'Error rate', '≤', '%'], ['minRps', 'Throughput', '≥', 'req/s']].map(([key, name, sign, unit]) =>
    h('label', {}, h('span', {}, name), h('code', {}, sign), bare(thresholds, key, { label: `${name} threshold (${unit})`, type: 'number', placeholder: 'not set' }), h('span', { className: 'muted' }, unit)))));

function planView() {
  const plan = currentPlan();
  const title = bare(plan, 'name', { label: 'Plan name' });
  title.classList.add('title');
  const { debug } = state;
  const requests = plan.journeys.reduce((n, journey) => n + journey.steps.length, 0);
  return [
    h('div', { className: 'row between head' }, h('div', { className: 'title-box' }, title,
      h('p', { className: 'muted' }, h('span', { id: 'saved' }, 'Saved'), ` · ${plural(plan.journeys.length, 'scenario')} · ${plural(requests, 'request')}`)),
      h('div', { className: 'row' },
        button('Delete', guard(async () => {
          if (!await ask({ title: `Delete plan "${plan.name}"?`, text: 'Its past runs are kept.', action: 'Delete', danger: true })) return;
          await flush();
          await invoke('delete_plan', { id: plan.id });
          await loadPlans();
          goHome();
        }), 'quiet danger'),
        button('Duplicate', guard(async () => { await flush(); await addPlan({ ...structuredClone(plan), id: newId(), name: `${plan.name} (copy)` }); toast('Plan duplicated'); })),
        h('button', { type: 'button', id: 'debug', 'aria-disabled': String(state.debugging), title: 'Sends every request once with one user and shows the responses', onclick: debugRun }, state.debugging ? 'Sending…' : 'Debug run (1×)'),
        h('button', { type: 'button', id: 'start', className: 'primary', disabled: state.running, onclick: guard(start) }, runLabel()))),
    h('div', { className: 'editor' },
      h('div', {},
        plan.journeys.map((journey, i) => scenarioCard(journey, i, plan, debug)),
        plan.journeys.length === 0 && h('div', { className: 'card' }, button('+ Scenario', edit(() => plan.journeys.push(newJourney('Main', [newStep()]))), 'small')),
        h('section', { className: 'card' }, h('h2', {}, 'Variables', help('requests')),
          rows('variable', plan.variables, () => ({ key: '', value: '' }), pairCells),
          h('p', { className: 'muted group' }, 'Use as {{name}}. Built in: ', h('code', {}, '{{$user}} {{$iteration}} {{$uuid}} {{$timestamp}} {{$randomInt}}'), '. Stored in plain text, so use test credentials only.'))),
      h('div', { className: 'side' }, profileCard(plan), thresholdsCard(plan))),
  ];
}

const createPlan = once(async () => {
  const plan = newPlan();
  state.open.add(plan.journeys[0].steps[0].id);
  await addPlan(plan);
});

const debugRun = guard(async () => {
  if (state.debugging) return;
  const id = state.planId;
  const seen = currentPlan();
  await flush();
  if (currentPlan() !== seen) return; // an agent changed it, and a message says so
  // Results come back as one list. Scenarios without a weight are not sent.
  const sent = currentPlan().journeys.filter((journey) => journey.weight > 0).flatMap((journey) => journey.steps.map((step) => step.id));
  Object.assign(state, { debugging: true, debug: null, problems: null });
  render();
  try {
    const send = (confirmed) => invoke('try_plan', { id, version: seen.version, confirmed });
    let reply = await send([]);
    if (reply.status === 'confirm') {
      if (!await ask({ title: 'An agent changed this plan', lead: 'A debug run sends each request once, with its headers and variables, to:', items: reply.origins,
        text: 'Check the URLs and headers first. A saved secret goes wherever its request points.', action: `Send to ${plural(reply.origins.length, 'host')}` })) return;
      reply = await send(reply.origins);
    }
    if (reply.status === 'confirm' || currentPlan() !== seen) return; // changed meanwhile, so these results are not about it
    if (reply.status === 'problems') {
      state.problems = reply.items;
      main.scrollTop = 0;
    } else state.debug = new Map(reply.steps.map((result, i) => [sent[i], result]));
  } finally {
    state.debugging = false;
    render();
  }
});

// --- Running and results ---
async function start() {
  const plan = currentPlan();
  await flush();
  if (currentPlan() !== plan) return; // an agent changed it, and a message says so
  state.problems = null;
  const { id, version } = plan;
  const started = { name: plan.name, target: target(plan) };
  let reply = await invoke('start_run', { id, version, confirmed: [] });
  if (reply.status === 'confirm') {
    const { load, journeys } = plan;
    const hosts = plural(reply.origins.length, 'host');
    const yes = await ask({
      title: 'Confirm target hosts',
      lead: `This run sends load to ${reply.origins.length === 1 ? 'a host that isn\'t' : 'hosts that aren\'t'} this machine:`,
      items: reply.origins,
      facts: [['Load', `${plural(load.users, 'VU')} · ramp-up ${secs(load.rampUpSec ?? 0)} · duration ${secs(load.durationSec)}`],
        ['Scenarios', `${plural(journeys.length, 'scenario')} · ${plural(journeys.reduce((n, journey) => n + journey.steps.length, 0), 'request')}`]],
      text: 'It can degrade or take down the service. Only run it against systems you own or are authorised to test.',
      action: `Run against ${hosts}`,
    });
    if (!yes) return;
    reply = await invoke('start_run', { id, version, confirmed: reply.origins });
  }
  if (reply.status === 'problems') state.problems = reply.items;
  if (reply.status === 'started') Object.assign(state, { running: true, live: null, started, view: 'live' });
  render();
  main.scrollTop = 0;
}

let assets;
async function reportAssets() {
  assets ??= Object.fromEntries(await Promise.all(Report.ASSETS.map(async (name) => {
    const reply = await fetch(name);
    if (!reply.ok) throw new Error(`Could not read ${name}`);
    return [name, await reply.text()];
  })));
  return assets;
}

function exportMenu(run) {
  const menu = h('details', { className: 'menu' }, h('summary', {}, 'Export'));
  const save = (format) => guard(async () => {
    menu.open = false;
    const content = Report.exportRun(run, format, format === 'html' ? await reportAssets() : undefined);
    const plan = run.planName.replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '').slice(0, 80) || 'run';
    const file = await invoke('export_file', { name: `${plan}-${run.startedAt.slice(0, 19).replace(/[T:]/g, '-')}`, extension: format, content });
    if (file) toast(`Saved to ${file}`);
  });
  menu.append(h('div', {}, [['html', 'HTML report'], ['md', 'Markdown'], ['csv', 'CSV'], ['json', 'JSON']].map(([format, name]) => button(name, save(format)))));
  menu.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || !menu.open) return;
    menu.open = false;
    menu.firstElementChild.focus();
  });
  return menu;
}
addEventListener('click', (event) => { for (const menu of document.querySelectorAll('.menu[open]')) if (!menu.contains(event.target)) menu.open = false; });

/** Draws a result and adds the links into the guide, which the HTML report doesn't have. */
function drawResult(container, run) {
  const focused = container.contains(document.activeElement) && document.activeElement.classList.contains('help');
  Results.render(container, run);
  for (const title of container.querySelectorAll('[data-help]')) if (!title.querySelector('.help')) title.append(help(title.dataset.help));
  if (focused && !container.contains(document.activeElement)) container.querySelector('.help').focus({ preventScroll: true });
}

function resultView(run) {
  const body = h('div', { id: 'result' });
  if (run) drawResult(body, run);
  else {
    body.append(h('section', { className: 'card status' }, h('div', { className: 'face' }, art(Results.octopus('happy'))),
      h('div', {}, h('div', { className: 'title-line' }, h('h1', {}, state.started?.name || 'Run'), tag('RUNNING')), h('p', { className: 'muted' }, 'Starting virtual users…')), h('div', { className: 'actions' })));
  }
  const plan = run && state.plans.find((p) => p.id === run.planId);
  const live = state.view === 'live' && state.running;
  body.querySelector('.actions').append(...(live ? [h('span', { className: 'muted' }, 'Target ', h('code', {}, state.started?.target || '–')),
    h('button', { type: 'button', id: 'stop', onclick: guard(async (event) => {
      event.target.disabled = true;
      event.target.textContent = 'Stopping…';
      await invoke('stop_run');
    }) }, 'Stop run')]
    : [exportMenu(run), plan && button('Edit plan', () => openPlan(plan.id)),
      plan && h('button', { type: 'button', id: 'again', className: 'primary', disabled: state.running, onclick: guard(async () => { openPlan(plan.id); await start(); }) }, 'Run again')].filter(Boolean)));
  return [body];
}

function runsTable(runs, full) {
  const { num, ms, pct, label, stamp } = Results;
  const heads = [['Plan'], ['Started'], ['VUs', 1], ['Duration', 1], ['req/s', 1], ['p50', 1], ['p95', 1], ['p99', 1], ['Error rate', 1], ['Result'], ...(full ? [['']] : [])];
  const open = (run) => guard(async () => { state.run = await invoke('get_run', { id: run.id }); go('result'); });
  return grid('runs', heads, runs.map((run) => {
    const { summary: s } = run;
    return [h('div', { className: 'who' }, art(Results.octopus(Results.moodOf(run), 'still')), link(run.planName, open(run)), run.startedBy && h('span', { className: 'tag', title: `Started by ${run.startedBy}` }, 'AGENT')), h('code', {}, stamp(run.startedAt)),
      num(run.load.users), secs(run.elapsedSec), num(s.rps, 1), ms(s.p50), ms(s.p95), ms(s.p99), pct(s.errorRatePct), tag(label(run)),
      ...(full ? [h('div', { className: 'row' }, h('button', { type: 'button', className: 'small', 'aria-label': `Open ${run.planName}`, onclick: open(run) }, 'Open'),
        button('Delete', guard(async () => {
          if (!await ask({ title: `Delete this run of "${run.planName}"?`, text: `Started ${stamp(run.startedAt)}. This can't be undone.`, action: 'Delete', danger: true })) return;
          await invoke('delete_run', { id: run.id });
          await loadRuns();
          render();
        }), 'small quiet danger'))] : [])];
  }));
}

const historyView = () => [h('div', { className: 'row between head' }, h('h1', {}, 'Runs'), h('span', { className: 'muted' }, plural(state.runs.length, 'run'))),
  state.runs.length ? h('section', { className: 'card' }, runsTable(state.runs, true)) : h('section', { className: 'card empty' }, art(Results.octopus('happy')), h('h2', {}, 'No runs yet'),
    h('p', { className: 'muted' }, 'Every finished run is kept here.'), button('Go to plans', goHome, 'primary'))];

/** Shows whether a run is in progress, without redrawing a form or a result someone is busy with. */
function runChanged() {
  if (state.view === 'plan') {
    renderBar();
    const again = document.getElementById('start');
    if (!again) return render();
    again.disabled = state.running;
    again.replaceChildren(...runLabel());
  } else if (state.view === 'result') {
    renderBar();
    const again = document.getElementById('again');
    if (again) again.disabled = state.running;
  } else render();
}

listen('run', guard(async ({ payload }) => {
  if (payload.type === 'started') { // by an agent
    for (const page of [state, state.back]) if (page?.view === 'live') page.view = state.live ? 'result' : 'home'; // someone may be reading the last run
    if (state.live) state.run = state.live;
    Object.assign(state, { running: true, live: null, started: { name: payload.plan, target: payload.hosts.map((host) => host.replace(/^https?:\/\//, '')).join(', ') } });
    runChanged();
    toast(`${payload.by} started a run of "${payload.plan}". Follow it under Running.`);
    return;
  }
  if (payload.type === 'tick') {
    if (!state.running) { // it started before this window was listening
      Object.assign(state, { running: true, live: null, started: { name: payload.result.planName, target: '–' } });
      runChanged();
    }
    const first = !state.live;
    state.live = payload.result;
    if (state.view !== 'live') return;
    if (first) render();
    else drawResult(document.getElementById('result'), payload.result);
    return;
  }
  state.running = false;
  if (payload.type === 'done') {
    state.live = payload.result;
    if (payload.warning) toast(`The run was not saved: ${payload.warning}`);
  } else {
    toast(`Run failed: ${payload.message}`);
    if (state.view === 'live') state.view = 'plan';
    if (state.back?.view === 'live') state.back.view = 'plan';
  }
  await loadRuns();
  runChanged();
  if (state.view !== 'live' && payload.type === 'done') toast(`${payload.result.planName}: ${Results.label(payload.result)}. ${Results.headline(payload.result)}`);
}));

// --- Agents ---
async function loadAgents() {
  state.agents = await invoke('agent_state');
}
const showAgents = guard(async () => { await loadAgents(); go('agents'); });

const SETUP = {
  claude: ['Connect Claude Code', 'claude mcp add --scope user --transport http octopancake \\\n  http://127.0.0.1:PORT/mcp \\\n  --header "Authorization: Bearer ••••••••"', ['Paste it into a terminal. Copy includes the access key, so don\'t share it.']],
  codex: ['Connect Codex', '[mcp_servers.octopancake]\nurl = "http://127.0.0.1:PORT/mcp"\nhttp_headers = { Authorization = "Bearer ••••••••" }', ['Add it to ', h('code', {}, '~/.codex/config.toml'), '. Other agents: use the same address and header.']],
};

function agentsView() {
  const { access, hosts, activity } = state.agents;
  const { enabled, port, error } = access;
  const setup = ([client, [title, text, note]], i) => h('section', { className: 'card' },
    h('div', { className: 'row between' }, h('h2', {}, title), h('button', { type: 'button', className: `small ${i ? '' : 'primary'}`, disabled: !port, 'aria-label': `Copy: ${title}`,
      onclick: guard(async () => { await invoke('copy_agent_setup', { client }); toast('Copied, with the access key'); }) }, 'Copy')),
    h('pre', {}, text.replace('PORT', port || 4718)), h('p', { className: 'muted group' }, note));
  const outcome = (text) => (/^(PASS|FAIL|Running)$/.test(text) ? tag(text.toUpperCase()) : text);
  return [
    h('div', { className: 'head' }, h('h1', {}, 'Agents', help('agents')), h('p', { className: 'muted' }, 'Let AI agents such as Claude Code and Codex build plans, run load tests and read results in this app.')),
    h('section', { className: 'card row between' },
      h('div', { className: 'row' },
        h('button', { type: 'button', id: 'access', className: 'switch', role: 'switch', 'aria-checked': String(Boolean(enabled)), 'aria-label': 'Agent access', onclick: once(async () => { await invoke('set_agent_access', { on: !enabled }); await loadAgents(); render(); }) }, h('i', {})),
        h('strong', {}, `Agent access is ${enabled ? 'on' : 'off'}`),
        error ? h('span', { className: 'bad', role: 'alert' }, error)
          : h('span', { className: 'muted' }, port ? ['Listening on ', h('code', {}, `127.0.0.1:${port}`), ', this machine only, while the app is open'] : 'Agents can\'t connect')),
      enabled && button('New key', guard(async () => {
        if (!await ask({ title: 'Replace the access key?', text: 'Every connected agent stops working until you copy the setup to it again.', action: 'Replace key', danger: true })) return;
        await invoke('new_agent_key');
        toast('The access key was replaced');
      }), 'small')),
    h('div', { className: 'halves' },
      h('div', {}, Object.entries(SETUP).map(setup)),
      h('div', {},
        h('section', { className: 'card' }, h('h2', {}, 'Approved hosts'),
          hosts.length > 0 && h('table', { className: 'hosts' }, h('tbody', {}, hosts.map(({ origin, since }) => h('tr', {}, h('td', {}, h('code', {}, origin)), h('td', { className: 'muted' }, `since ${since}`),
            h('td', { className: 'n' }, h('button', { type: 'button', className: 'small quiet danger', 'aria-label': `Remove ${origin}`, onclick: guard(async () => { await invoke('forget_agent_host', { origin }); await loadAgents(); render(); }) }, 'Remove')))))),
          h('p', { className: 'muted group' }, `${hosts.length ? 'Agents can test these without asking.' : 'None yet.'} This machine is always allowed. Any other host brings up a question.`)),
        h('section', { className: 'card' }, h('h2', {}, 'What agents can see'),
          h('p', {}, 'Plans, results and debug responses. Headers and variables that look secret, such as tokens and passwords, are hidden. URLs, request bodies and debug responses are not, so use test credentials only.')))),
    h('section', { className: 'card' }, h('h2', {}, 'Recent activity'),
      activity.length ? grid('activity', [['Time'], ['Agent'], ['Action'], ['Plan'], ['Outcome']], activity.map((line) => [h('code', {}, new Date(line.at).toLocaleTimeString('en-GB')), line.agent, line.action, h('strong', {}, line.plan), outcome(line.outcome)]))
        : h('p', { className: 'muted' }, 'Nothing yet. What agents do shows up here until the app closes.')),
  ];
}
listen('agents', guard(async () => {
  if (state.view !== 'agents') return;
  await loadAgents();
  if (state.view === 'agents') render();
}));
listen('plan', ({ payload }) => takePlan(payload.plan, payload.by));

let countdown;
const READ_FIRST = 700; // ms. A click or key meant for something else must not answer.
/** Asks the person whether an agent may reach a new host. Waits its turn when another question is open. */
function showQuestion(question) {
  const dialog = document.getElementById('question');
  const other = document.getElementById('dialog');
  state.question = question;
  clearInterval(countdown);
  if (dialog.open) dialog.close();
  if (!question) return;
  const until = Date.now() + question.secondsLeft * 1000;
  if (other.open) {
    other.addEventListener('close', () => { if (state.question === question) showQuestion({ ...question, secondsLeft: Math.max(0, (until - Date.now()) / 1000) }); }, { once: true });
    return;
  }
  const { id, agent, kind, plan, hosts, known, load, scenarios, requests } = question;
  const shown = Date.now();
  const debug = kind === 'debug';
  const one = hosts.length === 1;
  const left = h('code', {});
  const tick = () => { const s = Math.max(0, Math.ceil((until - Date.now()) / 1000)); left.textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
  tick();
  countdown = setInterval(tick, 500);
  // The browser reports a closed dialog late, when the next question may be open. So each answer names its own question.
  const decide = guard(async (answer) => {
    if (state.question !== question || Date.now() - shown < READ_FIRST) return;
    state.question = null;
    clearInterval(countdown);
    dialog.close();
    if (!await invoke('answer_agent', { id, answer })) toast('The question had already ended, so nothing was sent.');
  });
  dialog.oncancel = (event) => { event.preventDefault(); decide('refused'); }; // Escape means no
  const choice = (text, answer, props) => h('button', { type: 'button', onclick: () => decide(answer), ...props }, text);
  dialog.replaceChildren(
    h('h2', { id: 'question-title' }, `An agent wants to ${debug ? 'send requests to' : 'load test'} ${one ? 'this host' : `these ${hosts.length} hosts`}`),
    h('p', {}, h('strong', {}, agent), ` asks to send traffic to ${one ? 'a host that isn\'t' : 'hosts that aren\'t'} this machine:`),
    h('ul', { tabIndex: hosts.length > 4 ? 0 : -1, 'aria-label': 'Hosts' }, hosts.map((host) => h('li', {}, host, known.includes(host) && h('span', { className: 'muted' }, ' (always allowed)')))),
    h('dl', {}, [['Plan', plan], ['Load', debug ? 'debug run, each request once' : `${plural(load.users, 'VU')} · ramp-up ${secs(load.rampUpSec ?? 0)} · duration ${secs(load.durationSec)}`],
      ['Requests', `${plural(scenarios, 'scenario')} · ${plural(requests, 'request')}`]].flatMap(([name, value]) => [h('dt', {}, name), h('dd', {}, value)])),
    h('p', { className: 'muted' }, `It can degrade or take down the service. Only allow systems you own or are authorised to test. "Always allow" also covers later agent runs against ${one ? 'this host' : 'these hosts'} at any load, up to 500 VUs for 1 hour.`),
    h('div', { className: 'row between' }, h('span', { className: 'muted' }, 'Not allowed in ', left),
      h('div', { className: 'row' }, choice('Don\'t allow', 'refused', { autofocus: true }), choice('Always allow', 'always'), choice('Allow once', 'once', { className: 'primary' }))));
  dialog.showModal();
}
listen('question', ({ payload }) => showQuestion(payload));

// --- Guide ---
const help = (topic) => h('button', { type: 'button', className: 'help', 'aria-label': `Guide: ${Guide.TOPICS.find((t) => t.id === topic).title}`, title: 'Open the guide', onclick: () => openGuide(topic) }, '?');

function guideView() {
  const at = Guide.TOPICS.findIndex((topic) => topic.id === state.topic);
  const { title, lead, html } = Guide.TOPICS[at];
  const next = Guide.TOPICS[at + 1];
  const text = art(`<div>${html(RUN_KEY)}</div>`);
  text.querySelector('[data-do="sample"]')?.addEventListener('click', addSample);
  return [h('div', { className: 'guide' },
    h('nav', { 'aria-label': 'Guide topics' }, Guide.TOPICS.map((topic) => h('button', { type: 'button', 'aria-current': current(topic.id === state.topic), onclick: () => openGuide(topic.id) }, topic.title))),
    h('article', { className: 'card' }, h('h1', { tabIndex: -1 }, title), h('p', { className: 'muted lead' }, lead), text,
      next && h('div', { className: 'row next' }, button(`Next: ${next.title} →`, () => openGuide(next.id)))))];
}
/** Opens over the current page. Unlike go(), it keeps that page's errors and debug results for the way back. */
function openGuide(topic) {
  if (state.view !== 'guide') state.back = { view: state.view, scroll: main.scrollTop };
  Object.assign(state, { view: 'guide', topic });
  render();
  main.scrollTop = 0;
  main.querySelector('h1').focus({ preventScroll: true });
}
function closeGuide() {
  const { view, scroll } = state.back;
  state.view = view;
  render();
  main.scrollTop = scroll;
}

// --- Page ---
const current = (on) => (on ? 'page' : 'false');
function liftBar() {
  const bar = document.getElementById('bar');
  bar.classList.toggle('lifted', main.scrollTop > 8);
}
function renderBar() {
  const page = { plan: 'home', result: 'history' }[state.view] || state.view;
  for (const view of ['home', 'history', 'agents', 'live']) document.getElementById(view).setAttribute('aria-current', current(page === view));
  document.getElementById('live').hidden = !state.running;
  document.getElementById('guide').textContent = state.view === 'guide' ? '✕ Close guide' : '? Guide';
  document.body.classList.toggle('calm', state.running);
  liftBar();
}
/** Finds the focused control again after a redraw, so typing and keyboard use are not interrupted. */
function keepFocus(sameView, redraw) {
  const old = document.activeElement;
  if (!sameView || !main.contains(old)) return redraw();
  const nameOf = (control) => control.id || control.getAttribute('aria-label') || control.textContent;
  const name = nameOf(old);
  const alike = () => [...main.querySelectorAll(old.tagName)].filter((control) => nameOf(control) === name);
  const place = alike().indexOf(old);
  const { selectionStart, selectionEnd } = old;
  redraw();
  const next = alike()[place];
  next?.focus({ preventScroll: true });
  if (next && Number.isInteger(selectionStart)) next.setSelectionRange(selectionStart, selectionEnd);
}
function render() {
  if (state.view === 'plan' && !currentPlan()) state.view = 'home';
  renderBar();
  const sameView = main.className === `view-${state.view}`;
  main.className = `view-${state.view}`;
  const scroll = main.scrollTop;
  const views = { home: homeView, plan: planView, live: () => resultView(state.live), result: () => resultView(state.run), history: historyView, agents: agentsView, guide: guideView };
  const alert = state.view === 'plan' && state.problems && h('section', { className: 'card alert', role: 'alert' },
    h('div', { className: 'row between' }, h('h2', {}, 'Plan has validation errors'), button('Dismiss', () => { state.problems = null; render(); }, 'small quiet')),
    h('ul', {}, state.problems.map((text) => h('li', {}, text))));
  keepFocus(sameView, () => main.replaceChildren(...[alert, ...views[state.view]().flat()].filter(Boolean)));
  main.scrollTop = scroll;
}
function go(view) {
  Object.assign(state, { view, problems: null, debug: null });
  render();
  main.scrollTop = 0;
}
const goHome = () => go('home');
const showHistory = guard(async () => { await loadRuns(); go('history'); });
function openPlan(id) {
  state.planId = id;
  go('plan');
}

if (/Mac/.test(navigator.platform)) document.documentElement.classList.add('mac');
document.getElementById('home').addEventListener('click', goHome);
document.getElementById('history').addEventListener('click', showHistory);
document.getElementById('agents').addEventListener('click', showAgents);
document.getElementById('live').addEventListener('click', () => go('live'));
document.getElementById('guide').addEventListener('click', () => (state.view === 'guide' ? closeGuide() : openGuide(state.topic)));
addEventListener('keydown', (event) => {
  if (event.key !== 'Enter' || !(event.metaKey || event.ctrlKey) || event.repeat) return;
  if (state.running || document.querySelector('dialog[open]')) return;
  event.preventDefault();
  if (state.view === 'home') document.getElementById('quick').requestSubmit();
  else if (state.view === 'plan') document.getElementById('start').click();
});
main.addEventListener('scroll', liftBar, { passive: true });
guard(async () => { await Promise.all([loadPlans(), loadRuns(), loadAgents()]); render(); if (state.agents.question) showQuestion(state.agents.question); })();
