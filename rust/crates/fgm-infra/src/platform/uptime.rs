use std::time::{SystemTime, UNIX_EPOCH};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
}

/// Wall-clock time when the current Windows session booted, in UNIX ms.
pub fn boot_time_unix_ms() -> Option<u64> {
    let uptime = unsafe { GetTickCount64() };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some(now.saturating_sub(uptime))
}
