import { build } from 'esbuild';
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';

const [dist, output] = process.argv.slice(2);
const { outputFiles } = await build({
  entryPoints: ['tests/progress.tsx'], bundle: true, write: false, jsx: 'automatic',
  define: { 'process.env.NODE_ENV': '"production"' },
});
const css = readFileSync(dist + '/' + readdirSync(dist).find(name => name.endsWith('.css')), 'utf8');
const js = outputFiles[0].text.replaceAll('</script', '<\\/script');
writeFileSync(output, `<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'">
<style>${css}</style><div id="root" class="flex h-screen"></div>
<script>window.onerror = message => window.webkit.messageHandlers.test.postMessage(String(message));</script>
<script>${js}</script>`);
