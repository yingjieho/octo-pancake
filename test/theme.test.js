'use strict';
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const file = (name) => fs.readFileSync(path.join(__dirname, '../ui', name));
const css = file('theme.css').toString();

/** Colours set for a mode. Dark starts from the light values, as in the browser. */
function colours(mode) {
  const vars = {};
  for (const [, selector, body] of css.matchAll(/^(:root[^{]*)\{([^}]*)\}/gm)) {
    if (selector.includes('dark') && mode !== 'dark') continue;
    for (const [, name, value] of body.matchAll(/(--[\w-]+):\s*([^;]+);/g)) vars[name] = value;
  }
  return vars;
}
function light(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

const PAIRS = [
  ...['--ink', '--muted', '--good', '--bad'].flatMap((ink) => ['--page', '--surface', '--raised', '--field'].map((on) => [ink, on])),
  ['--ink', '--sky-top'],
  ...['--aqua', '--butter', '--coral', '--mint'].map((on) => ['--navy', on]),
];

for (const mode of ['light', 'dark']) {
  test(`text is easy to read in ${mode} mode`, () => {
    const vars = colours(mode);
    const weak = PAIRS.flatMap(([ink, on]) => {
      const stops = (vars[on] || '').match(/#[0-9a-f]{6}/gi) || [];
      if (!vars[ink] || !stops.length) return [`${ink} on ${on} is not set`];
      return stops.filter((stop) => contrast(vars[ink], stop) < 4.5).map((stop) => `${ink} on ${on} ${stop}: ${contrast(vars[ink], stop).toFixed(2)}`);
    });
    assert.deepEqual(weak, []);
  });
}

/** Table numbers in a WOFF2 file, following the format's own numbering. */
function fontTables(font) {
  let at = 48;
  const skipNumber = () => { while (font[at++] & 128); };
  return Array.from({ length: font.readUInt16BE(12) }, () => {
    const flags = font[at++];
    const table = flags & 63;
    if (table === 63) at += 4;
    skipNumber();
    const shapes = table === 10 || table === 11; // glyf and loca store their size the other way round
    if ((flags >> 6 === 0) === shapes) skipNumber();
    return table;
  });
}
test('the heading font can change weight', () => {
  const font = file('fredoka.woff2');
  assert.equal(font.subarray(0, 4).toString(), 'wOF2');
  const FVAR = 47; // the table that makes a font variable
  assert.ok(fontTables(font).includes(FVAR));
});
