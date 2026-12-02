// Проверка живого окна: выполнить выражение в странице плеера через отладку WebView2.
// Плеер запускать с `--cdp 9333`. Пример:
//   node tools/cdp.mjs 9333 "location.href"
//   node tools/cdp.mjs 9333 --shot shot.png
import { writeFileSync } from 'node:fs';

const [port = '9333', ...rest] = process.argv.slice(2);
const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
// CDP_FRAME=<часть адреса> — выполнить во iframe чужого домена, а не в странице
const want = process.env.CDP_FRAME;
const page = want
  ? list.find((t) => t.type === 'iframe' && t.url.includes(want))
  : list.find((t) => t.type === 'page' && !t.url.startsWith('devtools'));
if (!page) { console.error('нет страницы', list); process.exit(1); }

const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let id = 0;
const pending = new Map();
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); }
};
const send = (method, params = {}) => new Promise((r) => {
  const i = ++id;
  pending.set(i, r);
  ws.send(JSON.stringify({ id: i, method, params }));
});

if (rest[0] === '--click') {
  // «настоящий» щелчок мышью внутри страницы (координаты CSS)
  const [x, y] = [Number(rest[1]), Number(rest[2])];
  for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
    await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: type === 'mouseMoved' ? 0 : 1 });
  }
  console.log('clicked', x, y);
} else if (rest[0] === '--shot') {
  const d = await send('Page.captureScreenshot', { format: 'png' });
  writeFileSync(rest[1] || 'shot.png', Buffer.from(d.result.data, 'base64'));
  console.log('ok', rest[1]);
} else {
  const d = await send('Runtime.evaluate', { expression: rest.join(' '), awaitPromise: true, returnByValue: true });
  const v = d.result?.result;
  console.log(JSON.stringify(v?.value ?? v ?? d, null, 1));
}
ws.close();
