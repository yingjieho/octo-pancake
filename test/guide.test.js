'use strict';
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const path = require('node:path');
const read = (file) => fs.readFileSync(path.join(__dirname, '..', file), 'utf8');
const Guide = require('../ui/guide.js');

const page = (id) => Guide.TOPICS.find((topic) => topic.id === id).html('Ctrl+↵');

test('every link into the guide opens a real topic', () => {
  const ids = Guide.TOPICS.map((topic) => topic.id);
  assert.strictEqual(new Set(ids).size, ids.length);
  const links = [...read('ui/app.js').matchAll(/help\('(\w+)'\)/g), ...read('ui/results.js').matchAll(/data-help="(\w+)"/g)].map((m) => m[1]);
  assert.ok(links.length >= 4);
  for (const link of links) assert.ok(ids.includes(link), link);
});

test('the guide states the limits the engine enforces', () => {
  const plan = read('src/src/engine/plan.rs');
  const users = Number(plan.match(/MAX_USERS: f64 = ([\d.]+)/)[1]);
  const seconds = Number(plan.match(/MAX_SECONDS: f64 = ([\d.]+)/)[1]);
  const timeout = Number(plan.match(/"Request timeout \(ms\)", plan\.load\.timeout_ms, [\d.]+, ([\d_.]+)/)[1].replaceAll('_', ''));
  for (const limit of [String(users), `${seconds} s`, `${timeout.toLocaleString('en')} ms`]) assert.ok(page('safety').includes(`>${limit}<`), limit);
  assert.ok(page('load').includes(`up to ${users}`) && page('load').includes(`up to ${seconds} s`));
});

test('error messages in the guide are ones the engine writes', () => {
  const engine = read('src/src/engine/runner.rs') + read('src/src/engine/template.rs');
  const messages = [...page('errors').matchAll(/<tr><td><code>(.*?)<\/code>/g)].map((m) => m[1]);
  assert.ok(messages.length >= 8);
  for (const message of messages) {
    for (const part of message.replace(/ \d+$/, '').split(' … ')) assert.ok(engine.includes(part), part);
  }
});

test('built-in variables in the guide exist', () => {
  const engine = read('src/src/engine/runner.rs') + read('src/src/engine/template.rs');
  const names = [...page('requests').matchAll(/<tr><td><code>\{\{(\$\w+)\}\}/g)].map((m) => m[1]);
  assert.strictEqual(names.length, 5);
  for (const name of names) assert.ok(engine.includes(`"${name}"`), name);
});

test('the guide lists the tools agents really have', () => {
  const agents = read('src/src/agents.rs');
  const tools = [...agents.matchAll(/#\[tool\([\s\S]*?async fn (\w+)/g)].map((m) => m[1]).sort();
  const told = [...page('agents').matchAll(/<code>([a-z]+_[a-z]+)<\/code>/g)].map((m) => m[1]).sort();
  assert.deepStrictEqual(told, tools);
  const seconds = Number(read('src/src/service.rs').match(/ANSWER_WITHIN: Duration = Duration::from_secs\((\d+)\)/)[1]);
  assert.ok(page('agents').includes(`within ${seconds / 60} minutes`));
});

test('the guide works offline and under the security policy', () => {
  for (const topic of Guide.TOPICS) assert.doesNotMatch(topic.html('x'), /style=|<script|https?:|\son\w+=/, topic.id);
});
