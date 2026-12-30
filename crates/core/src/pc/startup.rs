//! "Launch at startup": one line in this user's own list of programs Windows starts. `--hidden` keeps it in the tray.

use super::is_real;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, w};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("Awesome Valorant");
pub const HIDDEN: &str = "--hidden";

fn command() -> Option<String> {
    Some(format!("\"{}\" {HIDDEN}", std::env::current_exe().ok()?.display()))
}

fn registered() -> Option<String> {
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, None, Some(&mut size)).ok().ok()?;
        let mut text = vec![0u16; size as usize / 2 + 1];
        size = (text.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
        Some(String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0).unwrap_or(text.len())]))
    }
}

/// Makes Windows' list match the setting. A moved program is put right too. Nothing in a run that may not change Windows.
pub fn sync(on: bool) {
    if !is_real() || registered() == command().filter(|_| on) {
        return;
    }
    let done = match command().filter(|_| on) {
        Some(c) => {
            let c = HSTRING::from(c);
            let bytes = (c.len() + 1) * 2;
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(c.as_ptr().cast()), bytes as u32) }
        }
        None => unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) },
    };
    if done.is_err() && done != ERROR_FILE_NOT_FOUND {
        log::warn!("launch at startup: {}", done.to_hresult().message());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trial_version_leaves_windows_list_alone() {
        let before = registered();
        sync(true);
        assert_eq!(registered(), before);
        assert!(command().unwrap().ends_with("\" --hidden"));
    }
}
