// Верхний кадр любой открытой страницы: панель управления окном
// и режим «только плеер» (плеер сайта растягивается на всё окно,
// остальная страница прячется; родные кнопки плеера остаются).
(() => {
  if (window !== window.top || window.__pip) return;

  const isHome = location.origin === 'http://tauri.localhost' || location.protocol === 'tauri:';
  const st = { crop: true, opacity: 1, clickThrough: false, failedKeys: [], keys: [] };

  const HOME = 'http://tauri.localhost/index.html';
  const call = (action, arg) => {
    const t = window.__TAURI_INTERNALS__;
    if (!t) return Promise.reject(new Error('нет IPC'));
    return t.invoke('pip', { action, arg: arg === undefined ? null : arg });
  };
  // На странице ошибки Chromium (chrome-error://) у страницы нет origin
  // и Tauri отклоняет вызов — переходы тогда делаем сами.
  const inv = (action, arg) => call(action, arg).catch((e) => {
    if (action === 'home') { location.href = HOME; return null; }
    if (action === 'go' && arg && arg.url) {
      let u = String(arg.url).trim();
      if (!/^https?:\/\//i.test(u)) u = /\.\S/.test(u) && !/\s/.test(u)
        ? 'https://' + u
        : 'https://www.youtube.com/results?search_query=' + encodeURIComponent(u);
      location.href = u;
      return null;
    }
    throw e;
  });

  const pip = (window.__pip = {
    st,
    inv,
    sync(s) {
      const was = { ...st };
      Object.assign(st, s || {});
      render();
      if (was.clickThrough !== st.clickThrough) {
        toast(st.clickThrough
          ? 'Клики сквозь окно: ВКЛ. Выключить — Ctrl+Alt+T'
          : 'Клики сквозь окно: выкл.');
      }
      if (was.opacity !== st.opacity) toast('Непрозрачность ' + Math.round(st.opacity * 100) + '%');
      if (was.crop !== st.crop) toast(st.crop ? 'Только плеер' : 'Вся страница');
      // о новой версии — один раз за запуск, а не на каждой странице
      if (st.update && !st.updateSeen && root) {
        st.updateSeen = true;
        show(5000);
        toast('Вышла версия ' + st.update + ' — кнопка ⬆ на панели');
        inv('updateSeen').catch(() => {});
      }
      tick();
      if (typeof window.onPipSync === 'function') window.onPipSync(st);
    },
    drag() { inv('drag').catch(() => {}); },
    toggle() { if (window.__pipToggle) window.__pipToggle(); },
    flash() { show(2500); toast('Управление возвращено'); },
    say(text) {
      if (root) { show(3000); toast(text); }
      if (typeof window.onPipSay === 'function') window.onPipSay(text);
    },
    target: () => target,
  });

  // ---------------- вырезка плеера ----------------

  // Свои правила для сайтов: где плеер и на каких страницах он есть.
  // only: на этом сайте не вырезать ничего, кроме подходящих страниц.
  const RULES = [
    { host: /(^|\.)youtube\.com$/, path: /^\/(watch|live\/|embed\/|shorts\/)/, only: true,
      sel: ['#movie_player', '.html5-video-player'] },
    { host: /(^|\.)twitch\.tv$/, only: true,
      path: /^\/(?!(directory|search|settings|downloads|subscriptions|inventory|wallet|drops|following|p|turbo|prime|store)(\/|$))[^/]+\/?($|videos\/|clip\/)|^\/videos\/\d+/,
      sel: ['.video-player__container', '[data-a-target="video-player"]', '.video-player'] },
    { host: /(^|\.)jut\.su$/, sel: ['#my-player', '.video-js'] },
  ];

  const rule = () => RULES.find((r) => r.host.test(location.hostname));

  const PLAYER_FRAME = /kodik|aniboom|alloha|sibnet|videoframe|cvh|ashdi|vk\.com\/video_ext|rutube\.ru\/play|ok\.ru\/videoembed|youtube(-nocookie)?\.com\/embed|player\.twitch\.tv|dailymotion\.com\/embed|vimeo\.com\/video|plvideo|anilib|libria|yani\.tv\/player|\/player|\/embed/i;
  const BAD_FRAME = /(^|[/.?=_-])ads?([/.?=_-]|$)|adserver|banner|doubleclick|googlesyndication|slider|carousel|chat|comment|widget|recaptcha|captcha|disqus|vk\.com\/widget/i;

  let target = null;

  function rectOk(el, minW) {
    const r = el.getBoundingClientRect();
    return r.width >= minW && r.height >= 90 && getComputedStyle(el).visibility !== 'hidden';
  }

  // Контейнер плеера вокруг <video>: поднимаемся, пока родитель
  // почти того же размера (кнопки плеера живут в нём).
  function containerOf(v) {
    const r0 = v.getBoundingClientRect();
    const a0 = Math.max(1, r0.width * r0.height);
    let el = v;
    for (let cur = v.parentElement; cur && cur !== document.body && cur !== document.documentElement; cur = cur.parentElement) {
      const r = cur.getBoundingClientRect();
      if (r.width * r.height > a0 * 1.4 || r.width > r0.width * 1.15 + 8) break;
      el = cur;
    }
    return el;
  }

  function pick() {
    const r = rule();
    if (r) {
      if (r.path && !r.path.test(location.pathname)) return null;
      for (const s of r.sel) {
        const el = document.querySelector(s);
        if (el && rectOk(el, 160)) return el;
      }
      if (r.only) return null;
    }
    // Общий случай: самое большое видео или iframe на странице;
    // известные плееры (аниме-сайты держат их во iframe) — в приоритете
    const minW = Math.min(320, innerWidth * 0.45);
    let best = null, area = 0;
    for (const el of document.querySelectorAll('video, iframe')) {
      if (!rectOk(el, minW)) continue;
      let w = el.tagName === 'VIDEO' ? 1.05 : 1;
      if (el.tagName === 'IFRAME') {
        const src = el.getAttribute('src') || el.src || '';
        if (!src || src.startsWith('about:') || BAD_FRAME.test(src)) continue;
        if (PLAYER_FRAME.test(src)) w = 4;
      }
      const b = el.getBoundingClientRect();
      const a = b.width * b.height * w;
      if (a > area) { area = a; best = el; }
    }
    if (!best) return null;
    return best.tagName === 'VIDEO' ? containerOf(best) : best;
  }

  function mark(el) {
    target = el;
    el.setAttribute('data-pip-target', '');
    for (let a = el.parentElement; a; a = a.parentElement) a.setAttribute('data-pip-anc', '');
    document.documentElement.classList.add('pip-crop');
    kick();
  }

  function unmark() {
    for (const e of document.querySelectorAll('[data-pip-target],[data-pip-anc]')) {
      e.removeAttribute('data-pip-target');
      e.removeAttribute('data-pip-anc');
    }
    if (document.documentElement) document.documentElement.classList.remove('pip-crop');
    if (target) kick();
    target = null;
  }

  // Плееры пересчитывают размер по resize
  function kick() {
    for (const t of [30, 300, 1000]) setTimeout(() => dispatchEvent(new Event('resize')), t);
  }

  // Окно поверх страницы (согласие на cookie, проверка возраста, вход):
  // пока оно открыто, вырезку снимаем, иначе его не видно, а видео стоит.
  const MODALS = 'dialog[open], [aria-modal="true"], ytd-consent-bump-v2-lightbox, tp-yt-paper-dialog, ' +
    '#qc-cmp2-container, #onetrust-banner-sdk, .fc-consent-root, [class*="consent-modal"], [class*="age-gate"]';
  function blocking() {
    const min = innerWidth * innerHeight * 0.12;
    for (const el of document.querySelectorAll(MODALS)) {
      if (el.closest('[data-pip-target]') || el.id === '__pip_bar') continue;
      if (!el.getClientRects().length) continue;
      const cs = getComputedStyle(el);
      if (cs.display === 'none' || cs.opacity === '0') continue;
      const r = el.getBoundingClientRect();
      if (r.width * r.height >= min) return el;
    }
    return null;
  }

  let lastPath = location.pathname, wasBlocked = false;
  function tick() {
    if (isHome || !document.documentElement) return;
    try { ensureUi(); } catch (e) { console.error('pip ui', e); }
    if (location.pathname !== lastPath) { lastPath = location.pathname; unmark(); }
    if (!st.crop) { if (target) unmark(); return; }
    const modal = blocking();
    if (modal) {
      if (target) unmark();
      if (!wasBlocked) { wasBlocked = true; show(4000); toast('Сайт что-то спрашивает — плеер покажется после ответа'); }
      return;
    }
    wasBlocked = false;
    if (target && target.isConnected && target.hasAttribute('data-pip-target')) {
      // правило сайта могло перестать подходить (перешли на другую страницу)
      const r = rule();
      if (!r || !r.path || r.path.test(location.pathname)) return;
    }
    if (target) unmark();
    const el = pick();
    if (el) mark(el);
  }

  const CSS = `
html.pip-crop, html.pip-crop body { overflow: hidden !important; background: #000 !important; }
html.pip-crop body *:not([data-pip-target]):not([data-pip-target] *):not([data-pip-anc]) { visibility: hidden !important; }
html.pip-crop [data-pip-anc] {
  transform: none !important; filter: none !important; backdrop-filter: none !important;
  perspective: none !important; contain: none !important; will-change: auto !important;
  container-type: normal !important; content-visibility: visible !important;
  clip-path: none !important; mask: none !important; animation: none !important;
}
html.pip-crop [data-pip-target] {
  position: fixed !important; inset: 0 !important; top: 0 !important; left: 0 !important;
  right: auto !important; bottom: auto !important;
  width: 100vw !important; height: 100vh !important;
  max-width: none !important; max-height: none !important; min-width: 0 !important; min-height: 0 !important;
  margin: 0 !important; padding: 0 !important; border: 0 !important; border-radius: 0 !important;
  transform: none !important; aspect-ratio: auto !important; z-index: 2147483646 !important;
  visibility: visible !important; background: #000 !important;
}
html.pip-crop [data-pip-target] video { object-fit: contain !important; }
html.pip-crop video[data-pip-target] { object-fit: contain !important; }
html.pip-crop ::-webkit-scrollbar { display: none !important; }
`;

  // ---------------- панель ----------------

  let host = null, root = null, hideTimer = 0, toastTimer = 0;

  function ensureUi() {
    const de = document.documentElement;
    if (!de) return;
    if (!document.getElementById('__pip_css')) {
      const s = document.createElement('style');
      s.id = '__pip_css';
      s.textContent = CSS;
      (document.head || de).appendChild(s);
    }
    if (host && host.isConnected) return;
    host = document.createElement('pip-bar');
    host.id = '__pip_bar';
    host.setAttribute('style', 'all: initial; position: fixed; top: 0; left: 0; right: 0; height: 0; z-index: 2147483647; visibility: visible;');
    root = host.attachShadow({ mode: 'closed' });
    // innerHTML нельзя: YouTube и др. требуют Trusted Types — собираем узлами
    const style = document.createElement('style');
    style.textContent = `
  :host { all: initial; }
  * { box-sizing: border-box; font: 12px/1 "Segoe UI", system-ui, sans-serif; }
  .hot { position: fixed; top: 0; left: 0; right: 0; height: 16px; cursor: grab; }
  .bar { position: fixed; top: 0; left: 0; right: 0; height: 32px; display: flex; align-items: center; gap: 2px;
         padding: 0 4px; background: rgba(18, 20, 26, .92); color: #e8e8ee; cursor: grab;
         transform: translateY(-100%); transition: transform .15s ease; user-select: none; }
  .bar.on { transform: none; }
  button { all: unset; height: 26px; min-width: 26px; padding: 0 5px; border-radius: 5px; text-align: center;
           color: #e8e8ee; cursor: pointer; font-size: 14px; line-height: 26px; flex: none; }
  button:hover { background: rgba(255,255,255,.14); }
  button.act { background: #c9463d; color: #fff; }
  button.upd { background: #2e7d4f; color: #fff; font-size: 12px; }
  button.upd:hover { background: #379960; }
  .grip { flex: none; padding: 0 4px; color: #9aa; font-size: 15px; }
  .url { flex: 1 1 60px; min-width: 30px; height: 22px; border: 1px solid #3a3f4c; border-radius: 5px; background: #0d0f14;
         color: #cfd3dc; padding: 0 6px; font-size: 12px; outline: none; cursor: text; }
  .url:focus { border-color: #6c8cff; }
  .op { display: flex; align-items: center; gap: 4px; flex: none; color: #aab; cursor: default; }
  .op input { width: 70px; accent-color: #c9463d; cursor: pointer; }
  .op span { width: 30px; text-align: right; }
  .toast { position: fixed; top: 40px; left: 50%; transform: translateX(-50%); padding: 7px 12px; border-radius: 7px;
           background: rgba(18, 20, 26, .9); color: #fff; font-size: 13px; opacity: 0; transition: opacity .2s; pointer-events: none;
           white-space: nowrap; max-width: 96vw; overflow: hidden; text-overflow: ellipsis; }
  .toast.on { opacity: 1; }
  @media (max-width: 420px) { .url, .op span { display: none; } .op input { width: 50px; } }
`;
    const h = (tag, attrs, ...kids) => {
      const e = document.createElement(tag);
      for (const [k, v] of Object.entries(attrs || {})) {
        if (k === 'data') for (const [dk, dv] of Object.entries(v)) e.dataset[dk] = dv;
        else e.setAttribute(k, v);
      }
      for (const k of kids) e.append(k);
      return e;
    };
    const btn = (a, title, text) => h('button', { data: { a }, title }, text);
    root.append(
      style,
      h('div', { class: 'hot' }),
      h('div', { class: 'bar' },
        h('span', { class: 'grip', title: 'Тащить окно (или Alt + мышь где угодно)' }, '⠿'),
        btn('home', 'Выбор сайта', '⌂'),
        btn('back', 'Назад', '←'),
        btn('reload', 'Обновить', '↻'),
        h('input', { class: 'url', spellcheck: 'false', title: 'Адрес или поиск на YouTube, Enter — перейти' }),
        btn('crop', 'Только плеер (Ctrl+Alt+C)', '▣'),
        h('label', { class: 'op', title: 'Непрозрачность окна (Ctrl+Alt+↑ / ↓)' }, '◐',
          h('input', { type: 'range', min: '10', max: '100', step: '5' }), h('span')),
        btn('through', 'Клики сквозь окно (Ctrl+Alt+T)', '⇵'),
        btn('upd', 'Обновить программу', '⬆'),
        btn('min', 'Свернуть', '–'),
        btn('close', 'Закрыть', '✕')),
      h('div', { class: 'toast' }));
    de.appendChild(host);

    const bar = root.querySelector('.bar');
    const hot = root.querySelector('.hot');
    const url = root.querySelector('.url');
    const range = root.querySelector('.op input');

    hot.addEventListener('mouseenter', () => show());
    hot.addEventListener('mousedown', (e) => { if (e.button === 0) { e.preventDefault(); pip.drag(); } });
    bar.addEventListener('mouseenter', () => show());
    bar.addEventListener('mouseleave', () => hideSoon(700));
    bar.addEventListener('mousedown', (e) => {
      const t = e.composedPath()[0];
      if (e.button !== 0 || t.closest('button, input, label')) return;
      e.preventDefault();
      pip.drag();
    });
    bar.addEventListener('click', (e) => {
      const b = e.composedPath()[0].closest && e.composedPath()[0].closest('button');
      if (!b) return;
      const a = b.dataset.a;
      if (a === 'home') inv('home');
      else if (a === 'back') history.back();
      else if (a === 'reload') location.reload();
      else if (a === 'crop') inv('crop', { on: !st.crop });
      else if (a === 'through') inv('clickThrough', { on: true });
      else if (a === 'upd') inv('updateInstall');
      else if (a === 'min') inv('minimize');
      else if (a === 'close') inv('close');
    });
    let opT = 0;
    range.addEventListener('input', () => {
      root.querySelector('.op span').textContent = range.value + '%';
      clearTimeout(opT);
      opT = setTimeout(() => inv('opacity', { value: range.value / 100 }), 40);
    });
    url.addEventListener('focus', () => { url.select(); show(); });
    url.addEventListener('blur', () => { url.value = location.href; hideSoon(700); });
    render();
    show(1800);
  }

  // Клавиши из поля адреса не должны уходить в горячие клавиши сайта
  // (YouTube ловит их на document): ловим раньше всех на window.
  addEventListener('keydown', (e) => {
    if (!root) return;
    const t = e.composedPath()[0];
    if (!t || !t.classList || !t.classList.contains('url') || t.getRootNode() !== root) return;
    e.stopPropagation();
    if (e.key === 'Enter') { inv('go', { url: t.value }).catch((err) => toast(String(err))); t.blur(); }
    if (e.key === 'Escape') t.blur();
  }, true);
  for (const type of ['keyup', 'keypress']) {
    addEventListener(type, (e) => {
      const t = root && e.composedPath()[0];
      if (t && t.classList && t.classList.contains('url') && t.getRootNode() === root) e.stopPropagation();
    }, true);
  }

  function render() {
    if (!root) return;
    const q = (s) => root.querySelector(s);
    q('[data-a="crop"]').classList.toggle('act', !!st.crop);
    q('[data-a="through"]').classList.toggle('act', !!st.clickThrough);
    const upd = q('[data-a="upd"]');
    upd.classList.add('upd');
    upd.style.display = st.update ? '' : 'none';
    upd.textContent = st.update ? '⬆ ' + st.update : '⬆';
    upd.title = st.update ? 'Обновить до версии ' + st.update + ' (окно перезапустится)' : '';
    const pct = Math.round(st.opacity * 100);
    q('.op input').value = pct;
    q('.op span').textContent = pct + '%';
    const url = q('.url');
    if (root.activeElement !== url) url.value = location.href;
  }

  function show(ms) {
    if (!root) return;
    clearTimeout(hideTimer);
    root.querySelector('.bar').classList.add('on');
    if (ms) hideSoon(ms);
  }

  function hideSoon(ms) {
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      if (!root) return;
      const bar = root.querySelector('.bar');
      if (root.activeElement && root.activeElement.classList.contains('url')) return;
      if (bar.matches(':hover')) return;
      bar.classList.remove('on');
    }, ms);
  }

  function toast(text) {
    if (!root) return;
    const t = root.querySelector('.toast');
    t.textContent = text;
    t.classList.add('on');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => t.classList.remove('on'), 2600);
  }

  // ---------------- пропуск рекламы YouTube ----------------
  // Рекламу YouTube не режем (решение пользователя), а жмём «Пропустить»,
  // как только кнопка появится. Нажимает программа через DevTools-протокол
  // WebView2: для страницы это настоящий щелчок, а системный курсор стоит.

  const SKIP = '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, [id^="skip-button"] button, button[class*="skip-ad" i]';
  let skipAt = 0;
  const shown = (el) => {
    // visibility наследуется — смотрим только у самой кнопки: вырезка
    // плеера прячет страницу visibility:hidden, а плеер возвращает visible
    if (getComputedStyle(el).visibility !== 'visible') return false;
    for (let e = el; e && e.nodeType === 1; e = e.parentElement) {
      const cs = getComputedStyle(e);
      if (cs.display === 'none' || +cs.opacity < 0.05) return false;
    }
    const r = el.getBoundingClientRect();
    return r.width > 4 && r.height > 4 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight;
  };
  const skipAd = () => {
    if (st.skipAds === false || Date.now() - skipAt < 1500) return;
    const player = document.querySelector('#movie_player');
    if (!player || !player.classList.contains('ad-showing')) return;
    const btn = [...document.querySelectorAll(SKIP)].find(shown);
    if (!btn) return;
    skipAt = Date.now();
    const r = btn.getBoundingClientRect();
    const x = Math.round(r.left + r.width / 2), y = Math.round(r.top + r.height / 2);
    inv('skipAd', { x, y })
      .then(() => {
        st.skipped = (st.skipped || 0) + 1;
        toast('Реклама пропущена');
      })
      .catch(() => btn.click());
  };

  // ---------------- запуск ----------------

  if (isHome) return;
  if (/(^|\.)youtube\.com$/.test(location.hostname)) setInterval(skipAd, 300);
  const boot = () => {
    tick();
    inv('state').then((s) => pip.sync(s)).catch(() => {});
  };
  if (document.readyState === 'loading') addEventListener('DOMContentLoaded', boot, { once: true });
  else boot();
  setInterval(tick, 800);
})();
