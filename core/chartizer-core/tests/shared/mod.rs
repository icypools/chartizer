//! Helpers for the tests of every crate here that touch what the whole process or the disk shares.
#![allow(dead_code)]

/// Tests that change what the whole process shares (a hub, a folder, a history) take turns.
pub fn serial() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// A fresh temp folder for one test, removed when the test ends (also when it fails).
pub struct Temp(std::path::PathBuf);
impl std::ops::Deref for Temp {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn temp(tag: &str) -> Temp {
    let d = std::env::temp_dir().join(format!("chartizer-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Temp(d)
}
