'use strict';
// Light/dark switch, shared with the HTML report. Until someone chooses, it follows the computer.
(() => {
  const root = document.documentElement;
  const system = matchMedia('(prefers-color-scheme: dark)');
  const saved = () => { try { return localStorage.getItem('theme'); } catch { return null; } };
  const wanted = () => (['light', 'dark'].includes(saved()) ? saved() : system.matches ? 'dark' : 'light');
  root.dataset.theme = wanted();

  addEventListener('DOMContentLoaded', () => {
    const button = document.getElementById('theme');
    const label = () => { button.textContent = root.dataset.theme === 'dark' ? '☀ Light' : '☾ Dark'; };
    button.addEventListener('click', () => {
      root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark';
      try { localStorage.setItem('theme', root.dataset.theme); } catch { /* the choice lasts until the page closes */ }
      label();
    });
    system.addEventListener('change', () => { root.dataset.theme = wanted(); label(); });
    label();
  });
})();
