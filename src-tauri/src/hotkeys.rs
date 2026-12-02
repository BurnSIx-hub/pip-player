//! Глобальные горячие клавиши через RegisterHotKey: работают, даже когда
//! окно прозрачно для кликов, свёрнуто или спрятано.

use tauri::AppHandle;

#[derive(Clone, Copy, Debug)]
pub enum Hk {
    ClickThrough,
    Restore,
    Hide,
    OpacityUp,
    OpacityDown,
    PlayPause,
    CropToggle,
}

/// (действие, клавиша, имя для людей, без автоповтора)
pub const KEYS: &[(Hk, u32, &str, bool)] = &[
    (Hk::ClickThrough, 0x54, "Ctrl+Alt+T", true), // T
    (Hk::Restore, 0x52, "Ctrl+Alt+R", true),      // R
    (Hk::Hide, 0x48, "Ctrl+Alt+H", true),         // H
    (Hk::OpacityUp, 0x26, "Ctrl+Alt+↑", false),   // VK_UP
    (Hk::OpacityDown, 0x28, "Ctrl+Alt+↓", false), // VK_DOWN
    (Hk::PlayPause, 0x50, "Ctrl+Alt+P", true),    // P
    (Hk::CropToggle, 0x43, "Ctrl+Alt+C", true),   // C
];

/// Запускает поток с очередью сообщений; возвращает имена клавиш,
/// которые занять не удалось (их уже держит другая программа).
#[cfg(windows)]
pub fn start(app: AppHandle) -> Vec<String> {
    use std::sync::mpsc;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut failed = Vec::new();
        for (i, (_, vk, name, norepeat)) in KEYS.iter().enumerate() {
            let mut m = MOD_CONTROL | MOD_ALT;
            if *norepeat {
                m |= MOD_NOREPEAT;
            }
            if unsafe { RegisterHotKey(None, i as i32 + 1, m, *vk) }.is_err() {
                failed.push(name.to_string());
            }
        }
        let _ = tx.send(failed);
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            if msg.message == WM_HOTKEY {
                let idx = msg.wParam.0.wrapping_sub(1);
                if let Some((hk, ..)) = KEYS.get(idx) {
                    let hk = *hk;
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || crate::on_hotkey(&a, hk));
                }
            }
        }
    });
    rx.recv().unwrap_or_default()
}
