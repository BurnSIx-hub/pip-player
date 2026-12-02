//! Прозрачность и сквозные клики — стилями окна Win32.
//!
//! Tauri (tao) умеет «игнорировать курсор» сам, но при каждой своей смене
//! флагов окна (поверх всех, показ, фокус) пересчитывает расширенный стиль
//! целиком и стёр бы нашу прозрачность. Поэтому оба бита держим сами и
//! накладываем заново после любых действий с окном (`apply` дёшев: если
//! стиль уже такой, он ничего не пишет).

#[cfg(windows)]
pub fn apply(raw: *mut core::ffi::c_void, opacity: f64, click_through: bool) {
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowLongPtrW, SetLayeredWindowAttributes,
        SetWindowLongPtrW, GWL_EXSTYLE, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    let hwnd = HWND(raw);
    let alpha = (opacity.clamp(0.1, 1.0) * 255.0).round() as u8;
    // Непрозрачное окно без сквозных кликов — без LAYERED вовсе:
    // так видео идёт обычным путём, без лишней композиции.
    let layered = alpha < 255 || click_through;
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let mut want = ex & !((WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize);
        if layered {
            want |= WS_EX_LAYERED.0 as isize;
        }
        if click_through {
            want |= WS_EX_TRANSPARENT.0 as isize;
        }
        if want != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
        }
        if layered {
            let mut cur: u8 = 0;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            let ok = GetLayeredWindowAttributes(hwnd, None, Some(&mut cur), Some(&mut flags)).is_ok();
            if want != ex || !ok || cur != alpha || (flags.0 & LWA_ALPHA.0) == 0 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            }
        }
    }
}

/// Тащить окно за курсором, пока зажата кнопка мыши.
///
/// Не системный «захват за заголовок» (WM_NCLBUTTONDOWN/HTCAPTION): у него
/// Windows прилипает окном к краю экрана и разворачивает его на полэкрана.
/// Здесь окно просто следует за курсором и может уйти за край.
#[cfg(windows)]
pub fn drag_follow(raw: *mut core::ffi::c_void) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, GetWindowRect, SetWindowPos, SM_SWAPBUTTON,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };
    let h = raw as isize;
    std::thread::spawn(move || unsafe {
        let hwnd = HWND(h as _);
        // GetAsyncKeyState смотрит физическую кнопку: у левшей основная — правая
        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        let mut start = POINT::default();
        let mut rc = RECT::default();
        if GetCursorPos(&mut start).is_err() || GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let mut last = start;
        loop {
            if (GetAsyncKeyState(vk.0 as i32) as u16) & 0x8000 == 0 {
                break;
            }
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() && (p.x != last.x || p.y != last.y) {
                last = p;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rc.left + p.x - start.x,
                    rc.top + p.y - start.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(7));
        }
    });
}

/// Что на самом деле стоит у окна — для самопроверки: (layered, transparent, alpha).
#[cfg(windows)]
pub fn probe(raw: *mut core::ffi::c_void) -> (bool, bool, u8) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindowLongPtrW, GWL_EXSTYLE,
        LAYERED_WINDOW_ATTRIBUTES_FLAGS, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    let hwnd = HWND(raw);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered = ex & WS_EX_LAYERED.0 as isize != 0;
        let transparent = ex & WS_EX_TRANSPARENT.0 as isize != 0;
        let mut a: u8 = 255;
        let mut f = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if layered {
            let _ = GetLayeredWindowAttributes(hwnd, None, Some(&mut a), Some(&mut f));
        }
        (layered, transparent, a)
    }
}
