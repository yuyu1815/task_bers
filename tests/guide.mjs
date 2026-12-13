// Check the local guide data and its next/previous navigation, without a browser
// or any third-party package. The production app does not require Node.js.
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import assert from 'node:assert/strict';

const html = readFileSync(new URL('../docs/guide.html', import.meta.url), 'utf8');
const script = html.match(/<script>([\s\S]*?)<\/script>/)[1];
const elements = new Map();
function element() {
  return {
    style: {}, classList: { toggle() {} }, children: [], dataset: {},
    append(child) { this.children.push(child); },
    scrollIntoView() {}, setAttribute() {}
  };
}
const document = {
  querySelector(key) {
    if (!elements.has(key)) elements.set(key, element());
    return elements.get(key);
  },
  querySelectorAll(key) {return this.querySelector(key.split(' ')[0]).children;},
  createElement: element, addEventListener() {}
};
runInNewContext(script + '\nglobalThis.steps = pages;', { document });
const nav = document.querySelector('nav').children;
const slots = document.querySelector('.bar').children;
assert.equal(nav.length, 10);
assert.equal(slots.length, 12);
for (const [i, tab] of nav.entries()) {
  tab.onclick();
  assert.ok(document.querySelector('#page').textContent.includes(String(i + 1).padStart(2,'0')));
  const image = readFileSync(new URL('../docs/' + document.querySelector('#picture').src, import.meta.url));
  assert.equal(image.toString('ascii', 1, 4), 'PNG');
  assert.ok(image.readUInt32BE(16) > 0 && image.readUInt32BE(20) > 0);
  const title = document.querySelector('h2').textContent;
  document.querySelector('#next').onclick();
  assert.notEqual(title,document.querySelector('h2').textContent);
  document.querySelector('#back').onclick();
  assert.equal(title,document.querySelector('h2').textContent);
}
for (const slot of slots) {
  slot.onclick();
  assert.ok(document.querySelector('#page').textContent.includes(String(slot.dataset.page+1).padStart(2,'0')));
}
console.log('Verified all 10 guide pages, PNG assets, navigation and 12 taskbar targets.');
