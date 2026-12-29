//! What PinPane keeps in memory right now, in the same numbers Task Manager shows.

use serde::Serialize;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Bytes, by who holds them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MemoryNow {
    pub app: u64,
    /// The WebView2 processes that draw the window.
    pub display: u64,
    /// Every other program PinPane started.
    pub addons: u64,
}

struct Process {
    id: u32,
    parent: u32,
    name: String,
}

#[must_use]
pub fn memory_now() -> MemoryNow {
    // SAFETY: takes nothing and only returns a number.
    let own = unsafe { GetCurrentProcessId() };
    sum(own, &running(), started, private_memory)
}

fn sum(own: u32, all: &[Process], started: impl Fn(u32) -> u64, size: impl Fn(u32) -> u64) -> MemoryNow {
    let mut now = MemoryNow { app: size(own), ..Default::default() };
    let mut family = vec![own];
    let mut at = 0;
    while let Some(&parent) = family.get(at) {
        at += 1;
        for child in all.iter().filter(|p| p.parent == parent) {
            // Windows gives old numbers to new programs, so the named parent may be another one.
            if family.contains(&child.id) || started(child.id) < started(parent) {
                continue;
            }
            family.push(child.id);
            if child.name.eq_ignore_ascii_case("msedgewebview2.exe") {
                now.display += size(child.id);
            } else {
                now.addons += size(child.id);
            }
        }
    }
    now
}

fn running() -> Vec<Process> {
    let mut found = Vec::new();
    // SAFETY: the snapshot is closed once below, and `entry` says its own size as Windows asks.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &raw mut entry);
        while next.is_ok() {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            found.push(Process {
                id: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&entry.szExeFile[..end]),
            });
            next = Process32NextW(snapshot, &raw mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    found
}

/// When the process began, in Windows' own clock. Zero when it cannot be asked.
fn started(id: u32) -> u64 {
    let mut began = FILETIME::default();
    let (mut ended, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the handle is closed once here, and all four times are ours to write.
    let read = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return 0;
        };
        let read = GetProcessTimes(process, &raw mut began, &raw mut ended, &raw mut kernel, &raw mut user);
        let _ = CloseHandle(process);
        read
    };
    read.map_or(0, |()| u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime))
}

/// Zero when the process has just ended.
fn private_memory(id: u32) -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
    // SAFETY: the larger struct begins with the smaller one, and its true size is passed.
    let bytes = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return 0;
        };
        let into = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
        let read = GetProcessMemoryInfo(process, into, size_of_val(&counters) as u32).map_or_else(
            // Windows 10 before 22H2 knows only the older struct, which ends at `PrivateUsage`.
            |_| {
                let old = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
                GetProcessMemoryInfo(process, into, old).map(|()| counters.PrivateUsage)
            },
            |()| Ok(counters.PrivateWorkingSetSize),
        );
        let _ = CloseHandle(process);
        read.unwrap_or(0)
    };
    bytes as u64
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, name: &str) -> Process {
        Process { id, parent, name: name.to_owned() }
    }

    #[test]
    fn memory_is_split_by_who_holds_it() {
        let all = [
            process(9, 1, "someone-else.exe"),
            process(12, 11, "msedgewebview2.exe"),
            process(11, 10, "msedgewebview2.exe"),
            process(10, 1, "pinpane.exe"),
            process(13, 10, "pack-office.exe"),
            process(0, 0, "[System Process]"),
        ];
        let now = sum(10, &all, |_| 5, |id| u64::from(id) * 100);
        assert_eq!(now, MemoryNow { app: 1000, display: 2300, addons: 1300 });
    }

    #[test]
    fn a_program_older_than_its_parent_is_a_stranger() {
        // Windows gave the number of a long gone parent to one of our own processes.
        let all = [process(11, 10, "msedgewebview2.exe"), process(7, 11, "notes.exe")];
        let now = sum(10, &all, u64::from, |_| 100);
        assert_eq!(now, MemoryNow { app: 100, display: 100, addons: 0 });
    }

    #[test]
    fn this_program_and_what_it_started_are_counted() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "20", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let now = memory_now();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(now.app > 100_000, "{now:?}");
        assert!(now.addons > 10_000, "{now:?}");
    }
}
