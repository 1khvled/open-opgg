import { readdirSync, readFileSync, writeFileSync, mkdirSync, rmSync, existsSync, copyFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { join, dirname, extname } from 'node:path';

const from = process.argv[2] || 'D:/Projects/opgg-asar';
const repo = process.argv[3] || 'D:/Projects/open-opgg';
const out = join(repo, 'rust/src-tauri/assets/renderer');
const shim = join(repo, 'rust/src/renderer-shim.js');

if (!existsSync(from)) { console.error('missing asar extract: ' + from); process.exit(1); }
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

function walk(dir, rel = '') {
  for (const ent of readdirSync(dir, { withFileTypes: true })) {
    const src = join(dir, ent.name);
    const relPath = rel ? rel + '/' + ent.name : ent.name;
    if (ent.isDirectory()) { walk(src, relPath); continue; }
    const dst = join(out, relPath);
    mkdirSync(dirname(dst), { recursive: true });
    if (ent.name.endsWith('.js')) {
      const buf = readFileSync(src);
      if (buf.length > 2 && buf[0] === 0x1f && buf[1] === 0x8b) writeFileSync(dst, gunzipSync(buf));
      else writeFileSync(dst, buf);
    } else {
      copyFileSync(src, dst);
    }
  }
}

walk(join(from, 'assets/react'));

// The renderer needs its own i18n catalogue; serve the v3 files under /i18n/v3.
const i18nSrc = join(from, 'assets/i18n/v3');
if (existsSync(i18nSrc)) {
  for (const loc of readdirSync(i18nSrc)) {
    const f = join(i18nSrc, loc, 'app.json');
    if (!existsSync(f)) continue;
    const dst = join(out, 'i18n/v3', loc);
    mkdirSync(dst, { recursive: true });
    copyFileSync(f, join(dst, 'app.json'));
  }
}
// Fonts / images that the desktop shell and overlays reference locally.
for (const dir of ['fonts', 'images']) {
  const src = join(from, 'assets', dir);
  if (!existsSync(src)) continue;
  walk(src, dir);
}

// Main entry: remove telemetry/ads bootstraps, run the bridge before the app.
const indexPath = join(out, 'index.html');
let html = readFileSync(indexPath, 'utf8');
html = html.replace(/<script>\(\(\)=>\{if\(!0===window\.app[\s\S]*?<\/script>/, '');
html = html.replace(/<script defer="defer">!function\(e\)\{[\s\S]*?<\/script>/, '');
html = html.replace('<script defer="defer" src="../app.94a444a1.js"></script>', '<script src="/shim.js"></script><script defer="defer" src="./app.94a444a1.js"></script>');
html = html.replace('<head>', '<head><base href="./">');
writeFileSync(indexPath, html);

// Overlay + stratum get the same bridge.
for (const entry of ['overlay/index.html', 'stratum/index.html']) {
  const p = join(out, entry);
  if (!existsSync(p)) continue;
  let h = readFileSync(p, 'utf8');
  h = h.replace(/(<script defer="defer" src="\.\.\/)/, '<script src="/shim.js"></script>$1');
  writeFileSync(p, h);
}

if (existsSync(shim)) copyFileSync(shim, join(out, 'shim.js'));
else console.warn('shim missing: ' + shim);
console.log('renderer assets imported to ' + out);
