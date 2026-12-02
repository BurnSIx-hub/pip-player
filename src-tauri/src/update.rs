//! Обновления с GitHub: latest.json из последнего выпуска, подпись — ключом
//! вне репозитория (tools/release.ps1). Проверка при запуске и раз в 6 часов,
//! ставится только по нажатию «Обновить».

use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub struct Pending(pub Mutex<Option<Update>>);

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        loop {
            let _ = tauri::async_runtime::block_on(check(&app));
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

/// Есть ли новая версия; запоминает её для установки.
pub async fn check(app: &AppHandle) -> Result<Option<String>, String> {
    // --update-url <адрес latest.json> — для проверки обновления без выпуска
    // (в release-сборке Tauri пускает только https)
    let args: Vec<String> = std::env::args().collect();
    let custom = args
        .iter()
        .position(|a| a == "--update-url")
        .and_then(|i| args.get(i + 1))
        .and_then(|u| tauri::Url::parse(u).ok());
    let mut b = app.updater_builder();
    if let Some(u) = custom {
        b = b.endpoints(vec![u]).map_err(|e| e.to_string())?;
    }
    let upd = b
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let ver = upd.as_ref().map(|u| u.version.clone());
    *app.state::<Pending>().0.lock().unwrap() = upd;
    crate::set_update(app, ver.clone());
    Ok(ver)
}

/// Проверить по просьбе (трей): сказать результат словами.
pub fn check_and_tell(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        crate::say(&app, "Проверяю обновления…");
        match check(&app).await {
            Ok(Some(v)) => crate::say(&app, &format!("Вышла версия {v} — кнопка ⬆ на панели")),
            Ok(None) => crate::say(&app, "Установлена последняя версия"),
            Err(e) => crate::say(&app, &format!("Не удалось проверить: {e}")),
        }
    });
}

/// Скачать и поставить; установщик сам закроет и снова откроет программу.
pub fn install(app: AppHandle) {
    let upd = app.state::<Pending>().0.lock().unwrap().take();
    let Some(u) = upd else {
        check_and_tell(app);
        return;
    };
    tauri::async_runtime::spawn(async move {
        crate::say(&app, &format!("Скачиваю версию {}…", u.version));
        let mut got: u64 = 0;
        let mut shown = 0u64;
        let a = app.clone();
        let r = u
            .download_and_install(
                move |chunk, total| {
                    got += chunk as u64;
                    if let Some(t) = total.filter(|t| *t > 0) {
                        let pct = got * 100 / t;
                        if pct >= shown + 10 {
                            shown = pct - pct % 10;
                            crate::say(&a, &format!("Скачиваю обновление: {pct}%"));
                        }
                    }
                },
                || {},
            )
            .await;
        match r {
            Ok(()) => app.restart(),
            Err(e) => crate::say(&app, &format!("Не вышло обновиться: {e}")),
        }
    });
}
