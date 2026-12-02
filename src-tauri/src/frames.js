// Во всех кадрах страницы, включая iframe с плеерами чужих доменов.
// Пауза/продолжить по горячей клавише и перетаскивание окна с зажатым Alt.
(() => {
  if (window.__pipFrame) return;
  window.__pipFrame = true;

  let paused = [];
  function toggle() {
    window.__pipToggles = (window.__pipToggles || 0) + 1;
    // YouTube держит своё состояние и сам ставит паузу обратно,
    // если трогать <video> напрямую, — у него есть свой API
    const yt = document.getElementById('movie_player');
    const hasYt = yt && typeof yt.pauseVideo === 'function';
    const vids = Array.from(document.querySelectorAll('video'));
    const playing = vids.filter((v) => !v.paused && !v.ended);
    if (playing.length) {
      if (hasYt) yt.pauseVideo();
      playing.forEach((v) => v.pause());
      paused = playing;
    } else if (hasYt) {
      yt.playVideo();
    } else {
      // продолжить то, что сами поставили на паузу; иначе — начатое
      // видео побольше (рядом бывают пустые и рекламные <video>)
      const back = paused.filter((v) => v.isConnected);
      paused = [];
      if (back.length) back.forEach((v) => v.play().catch(() => {}));
      else {
        let best = null, score = 0;
        for (const v of vids) {
          const r = v.getBoundingClientRect();
          const s = r.width * r.height * (v.currentTime > 0 ? 10 : 1) * (v.readyState > 0 ? 2 : 1);
          if (s > score) { score = s; best = v; }
        }
        if (best && score > 0) best.play().catch(() => {});
      }
    }
    for (const f of document.querySelectorAll('iframe')) {
      try { f.contentWindow.postMessage({ __pip: 'toggle' }, '*'); } catch (_) {}
    }
  }
  window.__pipToggle = toggle;

  addEventListener('message', (e) => {
    const d = e.data;
    if (!d || typeof d !== 'object' || typeof d.__pip !== 'string') return;
    if (d.__pip === 'toggle' && e.source === window.parent && window !== window.top) toggle();
    if (d.__pip === 'drag' && window === window.top && window.__pip) window.__pip.drag();
  });

  addEventListener('mousedown', (e) => {
    if (!e.altKey || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    if (window === window.top) { if (window.__pip) window.__pip.drag(); }
    else window.top.postMessage({ __pip: 'drag' }, '*');
  }, true);
})();
