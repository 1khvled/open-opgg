/**
 * Copies the maintained renderer shim into the imported renderer.
 *
 * `src-tauri/assets/renderer/` is gitignored proprietary code recreated by
 * `import-assets.mjs`. That importer copies the shim once, so a later edit to
 * `rust/src/renderer-shim.js` would silently be ignored by the next build.
 * Run this before dev/build to keep the served shim identical to the source.
 */
import { copyFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const source = fileURLToPath(new URL('../src/renderer-shim.js', import.meta.url));
const target = fileURLToPath(new URL('../src-tauri/assets/renderer/shim.js', import.meta.url));

if (!existsSync(target)) {
  console.error('[shim] assets/renderer/shim.js is missing: run npm run import-assets first');
  process.exit(1);
}

copyFileSync(source, target);
console.log('[shim] synced src/renderer-shim.js -> assets/renderer/shim.js');
