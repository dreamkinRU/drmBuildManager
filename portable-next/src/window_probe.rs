//! Наблюдаем видимое верхнеуровневое окно только дочернего процесса Builder.
#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowTextLengthW(hwnd: isize) -> i32;
}

#[cfg(windows)]
extern "system" fn check(hwnd: isize, data: isize) -> i32 {
    // EnumWindows вызывает callback синхронно, пока search находится в стеке.
    let search = unsafe { &mut *(data as *mut (u32, bool)) };
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == search.0 && IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            search.1 = true;
            return 0;
        }
    }
    1
}

#[tauri::command]
pub(crate) fn launched_window_visible() -> Result<Option<bool>, String> {
    let mut slot = super::LAUNCHED_APP.lock().map_err(|e| e.to_string())?;
    let Some(child) = slot.as_mut() else { return Ok(None) };
    if child.try_wait().map_err(|e| e.to_string())?.is_some() { return Ok(None) }
    #[cfg(windows)]
    {
        let mut search = (child.id(), false);
        unsafe { EnumWindows(check, &mut search as *mut _ as isize); }
        Ok(Some(search.1))
    }
    #[cfg(not(windows))]
    Ok(None)
}
