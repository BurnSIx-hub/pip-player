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
