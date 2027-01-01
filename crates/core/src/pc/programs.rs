//! Windows' list of running programs, by name. Nothing is opened, the game least of all.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

fn find(mut is_it: impl FnMut(u32, &[u16]) -> bool) -> Option<String> {
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut e).is_ok();
        let mut found = None;
        while more && found.is_none() {
            let name = &e.szExeFile[..e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0)];
            if is_it(e.th32ProcessID, name) {
                found = Some(String::from_utf16_lossy(name));
            }
            more = Process32NextW(list, &mut e).is_ok();
        }
        _ = CloseHandle(list);
        found
    }
}

/// The program's file name, like "Discord.exe".
pub fn name_of(pid: u32) -> Option<String> {
    find(|id, _| id == pid)
}

pub fn is_running(name: &str) -> bool {
    id_of(name).is_some()
}

/// The number of a program that runs under this name.
pub fn id_of(name: &str) -> Option<u32> {
    let (want, mut found) = (name.to_lowercase(), None);
    find(|id, n| {
        let is_it = n.len() == want.len() && String::from_utf16_lossy(n).to_lowercase() == want;
        found = found.or(is_it.then_some(id));
        is_it
    });
    found
}

/// How many of them.
pub(super) fn count(name: &str) -> usize {
    let (want, mut n) = (name.to_lowercase(), 0);
    find(|_, p| {
        n += usize::from(String::from_utf16_lossy(p).to_lowercase() == want);
        false
    });
    n
}

/// The process whose window is in front.
pub fn foreground() -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_its_name() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name_of(std::process::id()).unwrap().to_lowercase(), me.to_lowercase());
        assert!(is_running(&me.to_uppercase()) && id_of(&me).is_some() && id_of("no-such-program.exe").is_none());
        assert!(name_of(u32::MAX).is_none() && !is_running("awesome-valorant-no-such-program.exe"));
    }
}
