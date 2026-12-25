'use strict';
// The guide's text. Everything here is written in this app: never add text from a person or a site.
// test/guide.test.js checks its limits, messages and variables against the engine.
const Guide = (() => {
  const code = (text) => `<code>${text}</code>`;
  const table = (heads, rows) => `<div class="scroll"><table><thead><tr>${heads.map((head) => `<th>${head}</th>`).join('')}</tr></thead><tbody>${rows.map((row) => `<tr>${row.map((cell) => `<td>${cell}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
  const list = (items) => `<ul>${items.map((item) => `<li>${item}</li>`).join('')}</ul>`;

  const PROFILE = `<svg viewBox="0 0 340 112" role="img" aria-label="VUs rise from 0 to 20 in the first 5 seconds, then stay at 20 until 20 seconds">
    <path class="area" d="M40 90L112 16H330V90z"/><path class="line" d="M40 90L112 16H330"/><path class="axis" d="M40 90H330"/>
    <text class="tick" x="34" y="20" text-anchor="end">20</text><text class="tick" x="34" y="94" text-anchor="end">0</text><text class="tick" x="40" y="107" text-anchor="middle">0 s</text><text class="tick" x="112" y="107" text-anchor="middle">5 s</text><text class="tick" x="330" y="107" text-anchor="end">20 s</text></svg>`;

  /** An example spread of response times: most are fast, with a long slow tail. The marks sit at its real percentiles. */
  function spread() {
    const height = (v) => (v < 20 ? 0 : ((v - 20) / 26) ** 1.6 * Math.exp(-(v - 20) / 21) * 270);
    const x = (v) => (20 + v * 3.6).toFixed(1);
    const curve = Array.from({ length: 221 }, (_, v) => `${x(v)} ${(118 - height(v)).toFixed(1)}`).join('L');
    const mark = (v, name) => `<path class="mark" d="M${x(v)} 14V118"/><text class="tick strong" x="${Number(x(v)) + 6}" y="22">${name}</text><text class="tick" x="${Number(x(v)) + 6}" y="36">${v} ms</text>`;
    return `<svg viewBox="0 0 830 138" role="img" aria-label="Example: p50 is 68 ms, p95 is 136 ms and p99 is 174 ms"><path class="area" d="M${curve}V118H20z"/><path class="line" d="M${curve}"/><path class="axis" d="M20 118H812"/>
      ${mark(68, 'p50')}${mark(136, 'p95')}${mark(174, 'p99')}<text class="tick" x="20" y="133">fast</text><text class="tick" x="812" y="133" text-anchor="end">slow</text></svg>`;
  }

  const TOPICS = [
    { id: 'start', title: 'Quick start', lead: 'Run your first load test in about a minute. The sample plan targets a small server inside the app, so nothing leaves this machine.',
      html: (runKey) => `<ol class="steps">
        <li><b>Add the sample plan.</b> It signs in, reads an account, lists products and checks out.<br><button type="button" class="small primary" data-do="sample">Add sample plan</button></li>
        <li><b>Press Debug run (1×).</b> Each request is sent once. Check that every row shows a 2xx status, and open a row to see its response.</li>
        <li><b>Press Run,</b> or <kbd>${runKey}</kbd>. 20 VUs ramp up over 5 s and keep going until 20 s.</li>
        <li><b>Read the result.</b> PASS means every threshold was met. About 3% of checkouts return 503 on purpose, so you can see what errors look like.</li>
        <li><b>Test your own service.</b> Change ${code('base_url')} under Variables, or paste a URL into Quick run on the Plans page.</li></ol>
        <p class="hint">Start with the Smoke preset (5 VUs) and raise the load in steps. Jumping straight to 500 VUs shows that something broke, not where it started.</p>` },
    { id: 'load', title: 'Load profile', lead: 'How many virtual users (VUs) run, how fast they arrive, and for how long.',
      html: () => `<div class="two"><div class="chart">${PROFILE}</div>${table(['Setting', 'What it does'], [
        ['Virtual users', 'Users running at the same time, up to 500'], ['Ramp-up', 'Time until all VUs have started'], ['Duration', 'Whole run, ramp-up included, up to 3600 s'], ['Request timeout', `Slower requests count as failed: ${code('Timed out')}`]])}</div>
        <h2>VUs are not requests per second</h2><p>Each VU sends a request, waits for the response, then sends the next (a closed model). When the server slows down, throughput drops too.</p>
        <p class="hint">${code('throughput ≈ VUs ÷ (average latency + average think time)')}<br>20 VUs at 100 ms each give about 200 req/s. With 900 ms of think time, about 20 req/s.</p>` },
    { id: 'requests', title: 'Requests and variables', lead: 'A scenario is a list of requests that one VU sends in order. One pass through the list is an iteration.',
      html: () => `${table(['Tab', 'Use it to'], [
        ['Headers, Body', `Set what is sent. Both can contain ${code('{{variables}}')}`], ['Extract', 'Save part of a response for later requests'], ['Assertions', 'List the status codes that count as success. Empty means any below 400'], ['Think time', 'Wait after the request, like a real user reading a page']])}
        <h2>Example: sign in, then use the token</h2>
        <div class="flow"><div><span class="tag POST">POST</span> ${code('{{base_url}}/login')}<p>Response</p><pre>{"data": {"token": "abc"}}</pre><p>Extract: variable, source, expression</p><pre>token · JSON path · data.token</pre></div>
        <span aria-hidden="true">→</span><div><span class="tag GET">GET</span> ${code('{{base_url}}/account')}<p>Header</p><pre>Authorization: Bearer {{token}}</pre></div></div>
        ${list(['Each iteration starts fresh: no cookies and no extracted values from the last one.', 'A failed request ends its iteration. The VU then starts a new one.', 'With several scenarios, weight sets how often each is picked: 3 and 1 means 75% and 25%.', 'The host must be known before the run, so it can come from a variable but not from Extract.'])}
        <h2>Built-in variables</h2>${table(['Variable', 'Value'], [[code('{{$user}}'), 'Number of the VU, from 1'], [code('{{$iteration}}'), 'Iteration number'], [code('{{$uuid}}'), 'New random UUID each time'], [code('{{$timestamp}}'), 'Current time in milliseconds'], [code('{{$randomInt}}'), 'Random whole number below 1,000,000']])}` },
    { id: 'thresholds', title: 'Thresholds', lead: 'The limits that turn a run into PASS or FAIL. All of them must be met.',
      html: () => `${table(['Threshold', 'Passes when', 'A starting point'], [['p95 latency', code('p95 ≤ limit'), 'Your latency target, such as 500 ms'], ['Error rate', code('errors ≤ limit'), '1%'], ['Throughput', code('req/s ≥ limit'), 'Your expected peak traffic']])}
        ${list(['They cover the whole run and all requests together, ramp-up included.', 'During a run they show how things stand. The verdict comes only when the run completes.', 'A run you stop is <span class="tag">STOPPED</span>, never PASS or FAIL. With no thresholds it is <span class="tag">NO THRESHOLDS</span>.'])}` },
    { id: 'results', title: 'Reading results', lead: 'Look at errors first, then p95, then how both change over time.',
      html: () => `<h2>Why percentiles, not the average</h2><div class="chart">${spread()}</div><p class="muted">Example. Most requests are fast, but the slow tail pulls the average away from what users feel.</p>
        ${table(['Number', 'Meaning'], [['p50', 'Half of the requests were faster. The typical request'], ['p95', '95% were faster. 1 in 20 was slower'], ['p99', '99% were faster. The slow tail'], ['Throughput', 'Requests finished per second'], ['Error rate', 'Share of requests that failed']])}
        <h2>What the charts tell you</h2>${table(['You see', 'It usually means'], [['Throughput flat while VUs rise, latency climbing', 'The service is at its limit'], ['Latency climbing with steady VUs', 'Something builds up: a queue, connections or memory'], ['Errors starting at a certain load', 'A limit was hit: pool, rate limit or timeout'], ['One request much slower than the rest', 'Start there. See the Requests table']])}` },
    { id: 'errors', title: 'Fixing errors', lead: 'What the messages mean and what to check first.',
      html: () => table(['Message', 'Check'], [
        [code('ECONNREFUSED'), 'Is the service running, and is the port right?'], [code('ECONNRESET'), 'The server closed the connection. Check its limits and logs'], [code('DNS lookup failed'), 'The host name is wrong, or needs a VPN'], [code('Timed out'), 'Slower than the request timeout. Lower the load or raise the timeout'],
        [code('TLS certificate verification failed'), 'The certificate is self-signed, expired or for another host'], [code('EMFILE'), 'This machine ran out of open files. Use fewer VUs'], [code('Unexpected status 401'), 'The token is missing or wrong. Check Extract with a debug run'], [code('Unexpected status 429'), 'The service is rate limiting you'],
        [code('Undefined variable'), `A name in ${code('{{ }}')} is misspelled or was never extracted`], [code('Could not find … in the response'), 'The Extract expression does not match the response']]) },
    { id: 'agents', title: 'AI agents', lead: 'Let Claude Code, Codex and other agents that support MCP build plans, run load tests and read results here.',
      html: () => `<ol class="steps">
        <li><b>Open Agents and switch on access.</b> It stays on until you switch it off. Agents can connect only while the app is open, and only from this machine.</li>
        <li><b>Copy the setup</b> for Claude Code or Codex and paste it where the page says. Restart the agent if it was already running.</li>
        <li><b>Ask for a test,</b> for example: ${code('Load test the orders API on staging with OctoPancake. Start with 5 VUs and stop if errors go above 1%.')}</li>
        <li><b>Answer the question.</b> For each new host the app asks you first. No answer within 2 minutes means no.</li></ol>
        <h2>What agents can do</h2>${table(['Tool', 'What it does'], [[`${code('list_plans')} ${code('get_plan')} ${code('save_plan')}`, 'Read, create and change plans'], [`${code('debug_plan')} ${code('get_debug')}`, 'Send each request once and read the responses'], [`${code('start_run')} ${code('get_run')} ${code('stop_run')}`, 'Start a run, follow it, and stop a run an agent started'], [code('list_runs'), 'Read past results']])}
        ${list(['Agents can\'t delete plans or runs, export files, approve hosts or start plans that set a Host header.', 'An agent may refuse to send a sign-in request, because of its own or your organisation\'s rules. It can still write the plan for you to run.', 'Switching access off also stops what agents are running.', 'Once an agent has changed a plan, your own debug run asks before it reaches another host, because a saved secret would go wherever its request points.', 'Allow once covers one run or debug run, exactly as shown. Always allow covers every later one against that host, at any load within the limits. Remove hosts on the Agents page.', 'Agent runs appear under Running and Runs with an <span class="tag">AGENT</span> label. You can stop them at any time.', 'If you and an agent change the same plan, the newer version is loaded and a message tells you.', 'Headers and variables with secret-looking names are hidden from agents. URLs, request bodies and debug responses are not, so use test credentials only.'])}` },
    { id: 'safety', title: 'Limits and safety', lead: 'Only test systems you own or are authorised to test.',
      html: () => `${list(['The app asks before sending load to any host that isn\'t this machine, and only contacts the hosts you confirmed.', 'A debug run sends each request once, and asks only when an agent has changed the plan. Take care with requests that change data.', 'All load comes from this machine, so its CPU and network can be the limit. Close heavy apps before a big run.', 'Redirects are not followed, and system proxy settings are not used.', 'Plans are stored unencrypted, including headers and variables. Use test credentials.', `Runs and exports leave out headers, bodies, variable values and anything after ${code('?')} in URLs.`])}
        <h2>Limits</h2>${table(['What', 'Limit'], [['Virtual users', '500'], ['Duration', '3600 s'], ['Request timeout', '120,000 ms'], ['Runs at the same time', '1']])}` },
  ];
  return { TOPICS };
})();
if (typeof module !== 'undefined') module.exports = Guide;
