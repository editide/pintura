const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');

const assets = path.join(__dirname, '..', '..', 'interface');

// A page's classic scripts share one global scope, where a later function of the same name silently replaces an
// earlier one.
function collisions(scripts) {
  const owners = new Map();
  for (const script of scripts) {
    const source = fs.readFileSync(path.join(assets, script), 'utf8');
    for (const [, name] of source.matchAll(/^(?:async\s+)?(?:function\*?|class|const|let|var)\s+([A-Za-z_$][\w$]*)/gm)) {
      owners.set(name, [...(owners.get(name) || []), script]);
    }
  }
  return [...owners].filter(([, files]) => files.length > 1).map(([name, files]) => `${name} in ${files.join(', ')}`);
}

function pageScripts(page) {
  const html = fs.readFileSync(path.join(assets, page), 'utf8');
  return [...html.matchAll(/<script src="([^"]+)"/g)].map(([, src]) => src);
}

function exportScripts() {
  const source = fs.readFileSync(path.join(__dirname, '..', '..', 'crates', 'pintura-export', 'src', 'html.rs'), 'utf8');
  const match = source.match(/SCRIPTS: \[&str; \d+\] =\s*\[([^\]]+)\]/);
  assert.ok(match, 'Could not find SCRIPTS in html.rs');
  return [...match[1].matchAll(/"([^"]+)"/g)].map(([, script]) => script);
}

test('no two scripts on the page define the same top-level name', () => {
  assert.deepEqual(collisions(pageScripts('index.html')), []);
});

test('no two scripts on the headless page define the same top-level name', () => {
  assert.deepEqual(collisions(pageScripts('headless.html')), []);
});

test('no two scripts in an exported page define the same top-level name', () => {
  assert.deepEqual(collisions(exportScripts()), []);
});
