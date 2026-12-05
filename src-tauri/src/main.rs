#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adblock;
mod hotkeys;
mod update;
mod win;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use hotkeys::Hk;

const INJECT: &str = include_str!("inject.js");
const FRAMES: &str = include_str!("frames.js");
const HOME: &str = "http://tauri.localhost/index.html";
const LABEL: &str = "main";

/// То, что переживает перезапуск.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Saved {
    url: String,
    x: Option<i32>,
    y: Option<i32>,
    w: u32,
    h: u32,
    opacity: f64,
    crop: bool,
    /// Резать рекламу (кроме YouTube и Twitch)
    adblock: bool,
    /// Жать «Пропустить» в рекламе YouTube
    skip_ads: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            url: String::new(),
            x: None,
            y: None,
            w: 0,
            h: 0,
            opacity: 1.0,
            crop: true,
            adblock: true,
            skip_ads: true,
        }
    }
}

struct State {
    saved: Saved,
    click_through: bool,
    hidden: bool,
    failed_keys: Vec<String>,
    path: PathBuf,
    /// Версия, до которой можно обновиться
    update: Option<String>,
    /// Подсказку о новой версии уже показали
    update_seen: bool,
    /// Сколько раз нажали «Пропустить» за запуск
    skipped: u32,
}

type Shared = Mutex<State>;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![pip])
        .setup(|app| {
            let path = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("settings.json");
            let saved: Saved = std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            app.manage(Mutex::new(State {
                saved: saved.clone(),
                click_through: false,
                hidden: false,
                failed_keys: vec![],
                path,
                update: None,
                update_seen: false,
                skipped: 0,
            }));
            app.manage(update::Pending::default());

            // --url <адрес> открывает сайт сразу (для ярлыков)
            let args: Vec<String> = std::env::args().collect();
            let arg_url = args
                .iter()
                .position(|a| a == "--url")
                .and_then(|i| args.get(i + 1))
                .and_then(|u| normalize(u));
            let start = arg_url
                .or_else(|| Url::parse(&saved.url).ok())
                .map(WebviewUrl::External)
                .unwrap_or_else(|| WebviewUrl::App("index.html".into()));

            // Для проверок: --mute глушит звук, --cdp <порт> открывает отладку WebView2
            let mut browser_args = String::from(
                // AudioServiceOutOfProcess: звук играет прямой потомок окна, а не «внук» —
                // иначе Discord при показе окна звук не берёт (как было у Lazy Music).
                // Второй --disable-features Chromium не читает — всё в одном.
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,AudioServiceOutOfProcess \
                 --autoplay-policy=no-user-gesture-required",
            );
            if args.iter().any(|a| a == "--mute") {
                browser_args.push_str(" --mute-audio");
            }
            if let Some(port) = args.iter().position(|a| a == "--cdp").and_then(|i| args.get(i + 1)) {
                browser_args.push_str(&format!(" --remote-debugging-port={}", port.parse::<u16>().unwrap_or(9333)));
            }

            let handle = app.handle().clone();
            let w = WebviewWindowBuilder::new(app, LABEL, start)
                .title("PiP Player")
                .decorations(false)
                .always_on_top(true)
                .resizable(true)
                // без кнопки «развернуть» Windows не разворачивает окно,
                // если край рамки дотянуть до верха экрана
                .maximizable(false)
                .inner_size(640.0, 360.0)
                .min_inner_size(200.0, 112.0)
                .visible(false)
                .initialization_script(INJECT)
                .initialization_script_for_all_frames(FRAMES)
                .additional_browser_args(&browser_args)
                // Всплывающие окна (реклама, «открыть в новом окне») — нет
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_page_load(move |w, p| {
                    if p.event() == PageLoadEvent::Finished {
                        remember_url(&handle, p.url());
                        push(&w);
                    }
                })
                .build()?;

            adblock::set_on(saved.adblock);
            adblock::install(&w);
            if let Some(dir) = with(app.handle(), |s| s.path.parent().map(|p| p.join("filters"))) {
                adblock::start(dir);
            }

            if saved.w >= 160 && saved.h >= 90 {
                let _ = w.set_size(PhysicalSize::new(saved.w, saved.h));
            }
            match (saved.x, saved.y) {
                (Some(x), Some(y)) => {
                    let _ = w.set_position(PhysicalPosition::new(x, y));
                }
                _ => place_corner(&w),
            }
            keep_on_screen(&w);
            let _ = w.show();
            apply(app.handle());

            let failed = hotkeys::start(app.handle().clone());
            app.state::<Shared>().lock().unwrap().failed_keys = failed;

            tray(app.handle())?;
            if !args.iter().any(|a| a == "--no-update") {
                update::start(app.handle().clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    remember_geometry(app);
                    apply_style(app);
                }
                WindowEvent::Focused(_) => apply_style(app),
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => save(app),
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("PiP Player");
}

// ---------- команда со страниц ----------

#[tauri::command]
fn pip(app: AppHandle, action: String, arg: Option<Value>) -> Result<Value, String> {
    let w = main_window(&app).ok_or("нет окна")?;
    let arg = arg.unwrap_or(Value::Null);
    match action.as_str() {
        "state" => return Ok(state_json(&app)),
        "drag" => {
            // своё перетаскивание: системное прилипает к краям экрана
            win::drag_follow(w.hwnd().map_err(|e| e.to_string())?.0 as _);
            return Ok(Value::Null);
        }
        "go" => {
            let raw = arg.get("url").and_then(Value::as_str).unwrap_or("");
            let url = normalize(raw).ok_or("не понял адрес")?;
            w.navigate(url).map_err(|e| e.to_string())?;
        }
        "home" => {
            w.navigate(Url::parse(HOME).unwrap()).map_err(|e| e.to_string())?;
        }
        "opacity" => {
            let v = arg.get("value").and_then(Value::as_f64).ok_or("нет value")?;
            set_opacity(&app, v);
        }
        "clickThrough" => {
            let on = arg.get("on").and_then(Value::as_bool).unwrap_or(true);
            set_click_through(&app, on);
        }
        "crop" => {
            let on = arg.get("on").and_then(Value::as_bool).unwrap_or(true);
            with(&app, |s| s.saved.crop = on);
            save(&app);
        }
        "adblock" => {
            let on = arg.get("on").and_then(Value::as_bool).unwrap_or(true);
            set_adblock(&app, on);
        }
        "skipAd" => {
            if !with(&app, |s| s.saved.skip_ads) {
                return Err("выключено".into());
            }
            let x = arg.get("x").and_then(Value::as_f64).ok_or("нет x")?;
            let y = arg.get("y").and_then(Value::as_f64).ok_or("нет y")?;
            adblock::click(&w, x, y)?;
            with(&app, |s| s.skipped += 1);
            return Ok(Value::Null);
        }
        "skipAds" => {
            let on = arg.get("on").and_then(Value::as_bool).unwrap_or(true);
            set_skip_ads(&app, on);
        }
        "updateInstall" => {
            update::install(app.clone());
            return Ok(state_json(&app));
        }
        "updateSeen" => {
            with(&app, |s| s.update_seen = true);
            return Ok(state_json(&app));
        }
        "updateCheck" => {
            update::check_and_tell(app.clone());
            return Ok(state_json(&app));
        }
        "minimize" => {
            w.minimize().map_err(|e| e.to_string())?;
        }
        "close" => {
            save(&app);
            app.exit(0);
        }
        "probe" => {
            // самопроверка: что реально стоит у окна
            let (layered, transparent, alpha) = win::probe(w.hwnd().map_err(|e| e.to_string())?.0 as _);
            return Ok(json!({ "layered": layered, "transparent": transparent, "alpha": alpha }));
        }
        _ => return Err(format!("неизвестное действие {action}")),
    }
    push(&w);
    Ok(state_json(&app))
}

// ---------- горячие клавиши ----------

pub fn on_hotkey(app: &AppHandle, hk: Hk) {
    let Some(w) = main_window(app) else { return };
    match hk {
        Hk::ClickThrough => {
            let on = !with(app, |s| s.click_through);
            set_click_through(app, on);
        }
        Hk::Restore => restore_control(app),
        Hk::Hide => {
            let hidden = with(app, |s| {
                s.hidden = !s.hidden;
                s.hidden
            });
            if hidden {
                let _ = w.hide();
            } else {
                let _ = w.show();
                let _ = w.set_always_on_top(true);
                apply(app);
            }
        }
        Hk::OpacityUp | Hk::OpacityDown => {
            let cur = with(app, |s| s.saved.opacity);
            let step = if matches!(hk, Hk::OpacityUp) { 0.1 } else { -0.1 };
            set_opacity(app, ((cur + step) * 10.0).round() / 10.0);
        }
        Hk::PlayPause => {
            let _ = w.eval("window.__pip && window.__pip.toggle()");
        }
        Hk::CropToggle => {
            with(app, |s| s.saved.crop = !s.saved.crop);
            save(app);
        }
    }
    push(&w);
}

/// «Вернуть управление»: клики снова ловятся, окно непрозрачное,
/// показано, на экране и спереди.
fn restore_control(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    with(app, |s| {
        s.click_through = false;
        s.hidden = false;
        s.saved.opacity = 1.0;
    });
    let _ = w.unminimize();
    let _ = w.show();
    if let Ok(sz) = w.inner_size() {
        if sz.width < 200 || sz.height < 112 {
            let _ = w.set_size(PhysicalSize::new(640u32, 360u32));
        }
    }
    keep_on_screen(&w);
    let _ = w.set_always_on_top(true);
    let _ = w.set_focus();
    apply(app);
    save(app);
    let _ = w.eval("window.__pip && window.__pip.flash()");
}

// ---------- состояние окна ----------

fn set_opacity(app: &AppHandle, v: f64) {
    with(app, |s| s.saved.opacity = v.clamp(0.1, 1.0));
    apply(app);
    save(app);
}

fn set_adblock(app: &AppHandle, on: bool) {
    with(app, |s| s.saved.adblock = on);
    adblock::set_on(on);
    save(app);
    if let Some(item) = app.try_state::<AdblockItem>() {
        let _ = item.0.set_checked(on);
    }
    // уже загруженная реклама уйдёт только с новой загрузкой страницы
    if let Some(w) = main_window(app) {
        let _ = w.eval("location.protocol.startsWith('http') && location.reload()");
    }
}

fn set_skip_ads(app: &AppHandle, on: bool) {
    with(app, |s| s.saved.skip_ads = on);
    save(app);
    if let Some(item) = app.try_state::<SkipItem>() {
        let _ = item.0.set_checked(on);
    }
    if let Some(w) = main_window(app) {
        push(&w);
    }
}

fn set_click_through(app: &AppHandle, on: bool) {
    with(app, |s| s.click_through = on);
    apply(app);
}

/// Наложить стиль и поверх-всех заново.
fn apply(app: &AppHandle) {
    if let Some(w) = main_window(app) {
        let _ = w.set_always_on_top(true);
    }
    apply_style(app);
    update_tray(app);
}

fn apply_style(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    let (op, ct) = with(app, |s| (s.saved.opacity, s.click_through));
    if let Ok(h) = w.hwnd() {
        win::apply(h.0 as _, op, ct);
    }
}

fn state_json(app: &AppHandle) -> Value {
    with(app, |s| {
        json!({
            "opacity": s.saved.opacity,
            "clickThrough": s.click_through,
            "crop": s.saved.crop,
            "failedKeys": s.failed_keys,
            "update": s.update,
            "updateSeen": s.update_seen,
            "adblock": adblock::stats(),
            "skipAds": s.saved.skip_ads,
            "skipped": s.skipped,
            "version": env!("CARGO_PKG_VERSION"),
            "keys": hotkeys::KEYS.iter().map(|k| k.2).collect::<Vec<_>>(),
        })
    })
}

/// Сообщить странице текущее состояние (панель, вырезка).
fn push(w: &WebviewWindow) {
    let st = state_json(w.app_handle());
    let _ = w.eval(format!("window.__pip && window.__pip.sync({st})"));
}

/// Нашлась (или пропала) новая версия — показать на панели и в трее.
pub fn set_update(app: &AppHandle, ver: Option<String>) {
    with(app, |s| {
        if s.update != ver {
            s.update_seen = false;
        }
        s.update = ver.clone();
    });
    if let Some(item) = app.try_state::<UpdateItem>() {
        let text = match &ver {
            Some(v) => format!("Обновить до версии {v}"),
            None => "Проверить обновления".to_string(),
        };
        let _ = item.0.set_text(text);
    }
    if let Some(w) = main_window(app) {
        push(&w);
    }
}

/// Короткое сообщение поверх окна.
pub fn say(app: &AppHandle, text: &str) {
    if let Some(w) = main_window(app) {
        let t = serde_json::to_string(text).unwrap_or_default();
        let _ = w.eval(format!("window.__pip && window.__pip.say({t})"));
    }
}

struct UpdateItem(MenuItem<tauri::Wry>);
struct AdblockItem(CheckMenuItem<tauri::Wry>);
struct SkipItem(CheckMenuItem<tauri::Wry>);

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

fn with<T>(app: &AppHandle, f: impl FnOnce(&mut State) -> T) -> T {
    let st = app.state::<Shared>();
    let mut g = st.lock().unwrap();
    f(&mut g)
}

// ---------- адреса ----------

fn normalize(raw: &str) -> Option<Url> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains("://") {
        return Url::parse(t).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
    }
    if t.contains('.') && !t.contains(' ') {
        return Url::parse(&format!("https://{t}")).ok();
    }
    // Не адрес — ищем на YouTube
    let mut u = Url::parse("https://www.youtube.com/results").unwrap();
    u.query_pairs_mut().append_pair("search_query", t);
    Some(u)
}

fn remember_url(app: &AppHandle, url: &Url) {
    let s = url.as_str();
    let keep = if url.host_str() == Some("tauri.localhost") { String::new() } else { s.to_string() };
    with(app, |st| st.saved.url = keep);
    save(app);
}

// ---------- место на экране ----------

fn remember_geometry(app: &AppHandle) {
    let Some(w) = main_window(app) else { return };
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    if let (Ok(p), Ok(sz)) = (w.outer_position(), w.inner_size()) {
        with(app, |s| {
            s.saved.x = Some(p.x);
            s.saved.y = Some(p.y);
            s.saved.w = sz.width;
            s.saved.h = sz.height;
        });
    }
}

/// Первый запуск: правый нижний угол основного экрана.
fn place_corner(w: &WebviewWindow) {
    if let (Ok(Some(m)), Ok(sz)) = (w.primary_monitor(), w.outer_size()) {
        let a = m.work_area();
        let x = a.position.x + a.size.width as i32 - sz.width as i32 - 24;
        let y = a.position.y + a.size.height as i32 - sz.height as i32 - 24;
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
}

/// Если окно ушло за экран (сменился монитор и т. п.) — вернуть в угол.
fn keep_on_screen(w: &WebviewWindow) {
    let (Ok(p), Ok(sz)) = (w.outer_position(), w.outer_size()) else { return };
    let monitors = w.available_monitors().unwrap_or_default();
    let visible = monitors.iter().any(|m| {
        let a = m.work_area();
        let ix = (p.x + sz.width as i32).min(a.position.x + a.size.width as i32) - p.x.max(a.position.x);
        let iy = (p.y + sz.height as i32).min(a.position.y + a.size.height as i32) - p.y.max(a.position.y);
        ix >= 120 && iy >= 60
    });
    if !visible {
        place_corner(w);
    }
}

fn save(app: &AppHandle) {
    let (saved, path) = with(app, |s| (s.saved.clone(), s.path.clone()));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(txt) = serde_json::to_string_pretty(&saved) {
        let _ = std::fs::write(path, txt);
    }
}

// ---------- значок в трее ----------

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let restore = MenuItem::with_id(app, "restore", "Вернуть управление\tCtrl+Alt+R", true, None::<&str>)?;
    let through = CheckMenuItem::with_id(app, "through", "Клики сквозь окно\tCtrl+Alt+T", true, false, None::<&str>)?;
    let home = MenuItem::with_id(app, "home", "Выбор сайта", true, None::<&str>)?;
    let ads_on = with(app, |s| s.saved.adblock);
    let ads = CheckMenuItem::with_id(app, "adblock", "Убирать рекламу (кроме YouTube и Twitch)", true, ads_on, None::<&str>)?;
    let skip_on = with(app, |s| s.saved.skip_ads);
    let skip = CheckMenuItem::with_id(app, "skipAds", "Пропускать рекламу YouTube", true, skip_on, None::<&str>)?;
    let upd = MenuItem::with_id(app, "update", "Проверить обновления", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&restore, &through, &home, &ads, &skip, &sep, &upd, &quit])?;
    let mut b = TrayIconBuilder::with_id("tray")
        .tooltip("PiP Player")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "restore" => restore_control(app),
            "through" => {
                let on = !with(app, |s| s.click_through);
                set_click_through(app, on);
                if let Some(w) = main_window(app) {
                    push(&w);
                }
            }
            "home" => {
                restore_control(app);
                if let Some(w) = main_window(app) {
                    let _ = w.navigate(Url::parse(HOME).unwrap());
                }
            }
            "adblock" => {
                let on = !with(app, |s| s.saved.adblock);
                set_adblock(app, on);
            }
            "skipAds" => {
                let on = !with(app, |s| s.saved.skip_ads);
                set_skip_ads(app, on);
            }
            "update" => {
                restore_control(app);
                if with(app, |s| s.update.is_some()) {
                    update::install(app.clone());
                } else {
                    update::check_and_tell(app.clone());
                }
            }
            "quit" => {
                save(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                restore_control(t.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app)?;
    app.manage(through);
    app.manage(UpdateItem(upd));
    app.manage(AdblockItem(ads));
    app.manage(SkipItem(skip));
    Ok(())
}

fn update_tray(app: &AppHandle) {
    if let Some(item) = app.try_state::<CheckMenuItem<tauri::Wry>>() {
        let _ = item.set_checked(with(app, |s| s.click_through));
    }
}
