//! Блокировка рекламы — по спискам фильтров, движком Brave (`adblock`).
//!
//! WebView2 отдаёт нам каждый запрос страницы и её фреймов
//! (`WebResourceRequested`); рекламные получают ответ 403 и не загружаются.
//! На YouTube и Twitch не блокируем ничего (решение пользователя: там
//! реклама — доход авторов, а YouTube ломает видео при блокировщиках).
//!
//! Списки качаются при запуске раз в сутки в `<папка настроек>\filters`;
//! без сети берётся прошлая копия. Пока движок не собран, ничего не режем.

use adblock::lists::ParseOptions;
use adblock::request::Request;
use adblock::{Engine, FilterSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const LISTS: &[(&str, &str)] = &[
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("ruadlist.txt", "https://easylist-downloads.adblockplus.org/ruadlist.txt"),
    ("adguard-ru.txt", "https://filters.adtidy.org/extension/ublock/filters/1.txt"),
    ("ublock.txt", "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt"),
];

/// Сайты, где реклама не трогается: сама страница или её родитель на них.
const EXEMPT: &[&str] = &["youtube.com", "youtu.be", "youtube-nocookie.com", "twitch.tv"];

const FRESH: Duration = Duration::from_secs(24 * 3600);

struct Blocker {
    engine: RwLock<Option<Engine>>,
    on: AtomicBool,
    blocked: AtomicU64,
    /// Что с движком — для самопроверки и меню
    status: Mutex<String>,
    /// Адрес, на который сейчас переходит само окно (его не режем никогда)
    nav: Mutex<String>,
}

fn b() -> &'static Blocker {
    static B: OnceLock<Blocker> = OnceLock::new();
    B.get_or_init(|| Blocker {
        engine: RwLock::new(None),
        on: AtomicBool::new(true),
        blocked: AtomicU64::new(0),
        status: Mutex::new("списки ещё грузятся".into()),
        nav: Mutex::new(String::new()),
    })
}

pub fn set_on(on: bool) {
    b().on.store(on, Ordering::Relaxed);
}

pub fn stats() -> serde_json::Value {
    let x = b();
    serde_json::json!({
        "on": x.on.load(Ordering::Relaxed),
        "ready": x.engine.read().map(|e| e.is_some()).unwrap_or(false),
        "blocked": x.blocked.load(Ordering::Relaxed),
        "status": x.status.lock().map(|s| s.clone()).unwrap_or_default(),
    })
}

/// Поднять движок. Сразу — собранный в прошлый раз (`engine.dat`, десятки мс),
/// чтобы первая же страница шла с фильтрами; в своём потоке — скачать
/// устаревшие списки и пересобрать.
pub fn start(dir: PathBuf) {
    let dat = dir.join("engine.dat");
    let mut loaded = false;
    if let Ok(bytes) = std::fs::read(&dat) {
        let mut e = Engine::default();
        if e.deserialize(&bytes).is_ok() {
            *b().engine.write().unwrap() = Some(e);
            *b().status.lock().unwrap() = "фильтры с прошлого запуска".into();
            loaded = true;
        }
    }
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        if loaded && LISTS.iter().all(|(f, _)| is_fresh(&dir.join(f))) {
            return; // всё свежее, движок уже стоит
        }
        // reqwest собран без своего шифрования (как у плагина обновлений)
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("pip-player")
            .build()
            .ok();
        let mut set = FilterSet::new(false);
        let (mut have, mut fresh) = (0, 0);
        for (file, url) in LISTS {
            let path = dir.join(file);
            if !is_fresh(&path) {
                if let Some(c) = &client {
                    if let Some(text) = download(c, url) {
                        let _ = std::fs::write(&path, &text);
                        fresh += 1;
                    }
                }
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                set.add_filter_list(text, ParseOptions::default());
                have += 1;
            }
        }
        let t = std::time::Instant::now();
        let engine = Engine::new_with_filter_set(set);
        let msg = if have == 0 {
            "нет списков фильтров (нет сети?)".to_string()
        } else {
            format!("списков {have} (обновлено {fresh}), сборка {} мс", t.elapsed().as_millis())
        };
        if have > 0 {
            let _ = std::fs::write(&dat, engine.serialize());
            *b().engine.write().unwrap() = Some(engine);
        }
        *b().status.lock().unwrap() = msg;
    });
}

fn is_fresh(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < FRESH)
}

fn download(c: &reqwest::blocking::Client, url: &str) -> Option<String> {
    let r = c.get(url).send().ok()?;
    if !r.status().is_success() {
        return None;
    }
    let text = r.text().ok()?;
    // страница-заглушка вместо списка — не сохранять
    (text.len() > 10_000 && !text.trim_start().starts_with('<')).then_some(text)
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map(|x| x.1).unwrap_or(url);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let h = &rest[..end];
    let h = h.rsplit_once('@').map(|x| x.1).unwrap_or(h);
    h.split(':').next().unwrap_or(h)
}

fn exempt(url: &str) -> bool {
    let h = host(url).to_ascii_lowercase();
    EXEMPT.iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

/// Решение по одному запросу. `page` — адрес страницы в окне.
fn should_block(url: &str, page: &str, kind: &str) -> bool {
    let x = b();
    if !x.on.load(Ordering::Relaxed) || exempt(page) || exempt(url) {
        return false;
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) || host(url) == "tauri.localhost" {
        return false;
    }
    if kind == "subdocument" && x.nav.lock().map(|n| *n == url).unwrap_or(false) {
        return false; // это переход самого окна, а не рамка на странице
    }
    let Ok(guard) = x.engine.read() else { return false };
    let Some(engine) = guard.as_ref() else { return false };
    let Ok(req) = Request::new(url, page, kind, "GET") else { return false };
    engine.check_network_request(&req).should_block()
}

/// Щелчок левой кнопкой в точке страницы (CSS-пиксели окна) через
/// DevTools-протокол WebView2: для страницы он настоящий (`isTrusted`),
/// системный курсор не двигается. Нужен для «Пропустить» на YouTube —
/// щелчок из скрипта страницы YouTube может не принять.
#[cfg(windows)]
pub fn click(w: &tauri::WebviewWindow, x: f64, y: f64) -> Result<(), String> {
    // Команды Tauri идут в главном потоке, а with_webview исполняется там же
    // позже — ждать результата здесь нельзя (взаимная блокировка).
    w.with_webview(move |pw| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CallDevToolsProtocolMethodCompletedHandler as Done;
        use windows::core::HSTRING;
        let Ok(core) = pw.controller().CoreWebView2() else { return };
        let m = HSTRING::from("Input.dispatchMouseEvent");
        for (kind, extra) in [
            ("mouseMoved", ""),
            ("mousePressed", r#","button":"left","buttons":1,"clickCount":1"#),
            ("mouseReleased", r#","button":"left","buttons":0,"clickCount":1"#),
        ] {
            let p = format!(r#"{{"type":"{kind}","x":{x},"y":{y}{extra}}}"#);
            let _ = core.CallDevToolsProtocolMethod(&m, &HSTRING::from(p), None::<&Done>);
        }
    })
    .map_err(|e| e.to_string())
}

/// Повесить перехват запросов на окно.
#[cfg(windows)]
pub fn install(w: &tauri::WebviewWindow) {
    let _ = w.with_webview(|pw| unsafe {
        if let Err(e) = attach(&pw.controller()) {
            *b().status.lock().unwrap() = format!("перехват не встал: {e}");
        }
    });
}

#[cfg(windows)]
unsafe fn attach(
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{take_pwstr, NavigationStartingEventHandler, WebResourceRequestedEventHandler};
    use windows::core::{Interface, HSTRING, PWSTR};

    let core = controller.CoreWebView2()?;
    let env = core.cast::<ICoreWebView2_2>()?.Environment()?;
    let all = HSTRING::from("*");
    // с новым API — и запросы из рамок чужих сайтов, и из воркеров
    match core.cast::<ICoreWebView2_22>() {
        Ok(c22) => c22.AddWebResourceRequestedFilterWithRequestSourceKinds(
            &all,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?,
        Err(_) => core.AddWebResourceRequestedFilter(&all, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
    }

    let mut token = 0i64;
    core.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                *b().nav.lock().unwrap() = take_pwstr(uri);
            }
            Ok(())
        })),
        &mut token,
    )?;

    core.add_WebResourceRequested(
        &WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
            let req = args.Request()?;
            let mut uri = PWSTR::null();
            req.Uri(&mut uri)?;
            let url = take_pwstr(uri);
            let mut src = PWSTR::null();
            sender.Source(&mut src)?;
            let page = take_pwstr(src);
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER;
            args.ResourceContext(&mut ctx)?;
            let kind = match ctx {
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "subdocument",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xhr",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
                _ => "other",
            };
            let block = should_block(&url, &page, kind);
            if !block && std::env::var("PIP_ADBLOCK_LOG").is_ok_and(|v| v == "all") {
                eprintln!("[pass] {kind} {url}");
            }
            if block {
                b().blocked.fetch_add(1, Ordering::Relaxed);
                if std::env::var_os("PIP_ADBLOCK_LOG").is_some() {
                    eprintln!("[adblock] {kind} {url}");
                }
                let resp = env.CreateWebResourceResponse(
                    None,
                    403,
                    &HSTRING::from("Blocked"),
                    &HSTRING::new(),
                )?;
                args.SetResponse(&resp)?;
            }
            Ok(())
        })),
        &mut token,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Проверка на собранном движке из папки настроек (после запуска программы).
    #[test]
    fn known_ads_blocked_players_kept() {
        let dat = std::env::var("APPDATA").map(PathBuf::from).unwrap().join("com.burnsix.pipplayer\\filters\\engine.dat");
        let Ok(bytes) = std::fs::read(&dat) else {
            eprintln!("нет {}, пропуск", dat.display());
            return;
        };
        let mut e = Engine::default();
        e.deserialize(&bytes).unwrap();
        *b().engine.write().unwrap() = Some(e);
        let page = "https://old.yummyani.me/catalog/item/x";
        let ads = [
            ("https://cdn.adfinity.pro/code/1617/adfinity.js?5", "script"),
            ("https://yandex.ru/ads/system/context.js", "script"),
            ("https://an.yandex.ru/meta/1234?imp-id=1", "xhr"),
            ("https://ads.adfox.ru/123/getCode?p1=a", "script"),
            ("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "script"),
            ("https://securepubads.g.doubleclick.net/tag/js/gpt.js", "script"),
            ("https://ad.mail.ru/adq/?q=1", "script"),
        ];
        let keep = [
            ("https://kodikplayer.com/assets/js/app.player_single.6c65.js", "script"),
            ("https://kodikplayer.com/season/123089/abc/720p", "subdocument"),
            ("https://cloud2.solodcdn.com/useruploads/x/720.mp4:hls:seg-1-v1-a1.ts", "xhr"),
            ("https://old.yummyani.me/api/anime/1", "xhr"),
            ("https://aniliberty.top/api/v1/anime/releases/latest", "xhr"),
        ];
        let mut bad = vec![];
        for (u, k) in ads {
            if !should_block(u, page, k) { bad.push(format!("не срезано: {u}")); }
        }
        for (u, k) in keep {
            if should_block(u, page, k) { bad.push(format!("срезано лишнее: {u}")); }
        }
        // YouTube и Twitch — никогда
        if should_block("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "https://www.youtube.com/watch?v=1", "script") {
            bad.push("на YouTube срезано".into());
        }
        if should_block("https://www.youtube.com/api/stats/ads?x=1", page, "xhr") {
            bad.push("адрес YouTube срезан".into());
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}