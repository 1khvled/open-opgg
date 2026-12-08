#!/usr/bin/env node
/**
 * Verify the imported OP.GG renderer tree before building.
 *
 *   node rust/tools/check-assets.mjs [repo-dir]
 *
 * Default repo-dir is two levels above this file. Checks are run against
 * rust/src-tauri/assets/renderer (tauri.conf.json frontendDist) and cover the
 * five files the shell needs plus the split-chunk count the router loads.
 * Exits 1 when anything required is missing, so build.ps1 can stop early
 * instead of producing an installer with a blank window.
 */
import { existsSync, readdirSync, statSync, readFileSync } from 'node:fs';
import { join, dirname, resolve, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = process.argv[2] ? resolve(process.argv[2]) : resolve(here, '..', '..');
const rendererDir = join(repo, 'rust', 'src-tauri', 'assets', 'renderer');

const MIN_BUNDLES = 100;
const rows = [];

function add(name, ok, detail) {
  rows.push({ name, ok: Boolean(ok), detail: String(detail ?? '') });
}

function statFile(abs) {
  if (!existsSync(abs)) return null;
  try {
    const st = statSync(abs);
    return st.isFile() ? st : null;
  } catch {
    return null;
  }
}

function fileCheck(rel, label = rel, minBytes = 1) {
  const st = statFile(join(rendererDir, rel));
  if (!st) return add(label, false, 'missing'), false;
  if (st.size < minBytes) return add(label, false, `too small (${st.size} B)`), false;
  add(label, true, fmt(st.size));
  return true;
}

function countBundles(dir) {
  let total = 0;
  let entries;
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch {
    return 0;
  }
  for (const ent of entries) {
    const full = join(dir, ent.name);
    if (ent.isDirectory()) total += countBundles(full);
    else if (ent.name.endsWith('.bundle.js')) total += 1;
  }
  return total;
}

function fmt(bytes) {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

console.log('Open OP.GG - renderer asset check');
console.log(`  renderer : ${rendererDir}`);
console.log(`  repo     : ${repo}`);
console.log('');

if (!existsSync(rendererDir)) {
  add('renderer tree', false, 'missing - run rust/tools/import-assets.mjs or build.ps1');
  for (const rel of ['index.html', 'shim.js', 'app.94a444a1.js', 'overlay/index.html', 'i18n/v3/en/app.json']) {
    add(rel, false, 'no renderer tree');
  }
  add(`*.bundle.js >= ${MIN_BUNDLES}`, false, 'no renderer tree');
} else {
  let totalFiles = 0;
  let totalBytes = 0;
  for (const ent of readdirSync(rendererDir, { withFileTypes: true })) {
    const full = join(rendererDir, ent.name);
    try {
      if (ent.isDirectory()) continue;
      const st = statSync(full);
      totalFiles += 1;
      totalBytes += st.size;
    } catch {
      /* ignore unreadable entry */
    }
  }
  add('renderer tree', true, `${totalFiles} top-level files, ${fmt(totalBytes)}`);

  fileCheck('index.html', 'index.html', 512);
  fileCheck('shim.js', 'shim.js', 512);
  fileCheck('app.94a444a1.js', 'app.94a444a1.js', 100 * 1024);
  fileCheck('overlay/index.html', 'overlay/index.html', 200);

  // index.html must be patched to bootstrap the bridge before the app bundle.
  const indexPath = join(rendererDir, 'index.html');
  if (existsSync(indexPath)) {
    const html = readFileSync(indexPath, 'utf8');
    const hasShim = html.includes('shim.js');
    const hasEntry = html.includes('app.94a444a1.js');
    const patched = hasShim && hasEntry;
    add('index.html bridge wiring', patched,
      patched ? 'shim.js + app.94a444a1.js' : `shim=${hasShim} entry=${hasEntry} (re-run import-assets.mjs)`);
  }

  const overlayPath = join(rendererDir, 'overlay', 'index.html');
  if (existsSync(overlayPath)) {
    const ohtml = readFileSync(overlayPath, 'utf8');
    add('overlay bridge wiring', ohtml.includes('shim.js'),
      ohtml.includes('shim.js') ? 'shim.js included' : 'shim.js not injected');
  }

  // i18n catalogue: the renderer loads /i18n/v3/<locale>/app.json at startup.
  const i18nPath = join(rendererDir, 'i18n', 'v3', 'en', 'app.json');
  if (!existsSync(i18nPath)) {
    add('i18n/v3/en/app.json', false, 'missing');
  } else {
    const st = statSync(i18nPath);
    try {
      const data = JSON.parse(readFileSync(i18nPath, 'utf8'));
      const keys = data && typeof data === 'object' ? Object.keys(data).length : 0;
      add('i18n/v3/en/app.json', keys > 0, `${keys} keys, ${fmt(st.size)}`);
    } catch (err) {
      add('i18n/v3/en/app.json', false, `invalid JSON: ${err.message}`);
    }
  }

  const bundles = countBundles(rendererDir);
  add(`*.bundle.js >= ${MIN_BUNDLES}`, bundles >= MIN_BUNDLES, `${bundles} files (need ${MIN_BUNDLES})`);
}

const headers = ['check', 'detail', 'result'];
const body = rows.map((r) => [r.name, r.detail, r.ok ? 'PASS' : 'FAIL']);
const widths = headers.map((h, i) => Math.max(h.length, ...body.map((row) => row[i].length), i === 2 ? 6 : 0));
const line = `+${widths.map((w) => '-'.repeat(w + 2)).join('+')}+`;
const format = (cells) => `| ${cells.map((c, i) => String(c).padEnd(widths[i])).join(' | ')} |`;

console.log(line);
console.log(format(headers));
console.log(line);
for (const row of body) console.log(format(row));
console.log(line);

const failed = rows.filter((r) => !r.ok);
const passed = rows.length - failed.length;
console.log('');
console.log(`${passed}/${rows.length} checks passed`);

if (failed.length > 0) {
  console.log('');
  for (const f of failed) console.log(`  MISSING: ${f.name} - ${f.detail}`);
  console.log('');
  console.log('Renderer tree is incomplete. Rebuild it with:');
  console.log('  node rust/tools/import-assets.mjs <asar-extract-dir> <repo-dir>');
  console.log(`  (or rust/tools/build.ps1, which does it)`);
  console.log(`  expected under: ${relative(process.cwd(), rendererDir) || rendererDir}`);
  process.exit(1);
}

console.log('Renderer tree looks complete.');
process.exit(0);