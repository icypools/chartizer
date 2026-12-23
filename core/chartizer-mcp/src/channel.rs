//! Where Chartizer listens and its bridge connects (the app includes this file too: chartizer-ffi's serve.rs).
//! `CHARTIZER_SOCKET`, else
//! - Mac: `control.sock` in `~/Library/Application Support/Chartizer`, or in `$CHARTIZER_DATA_DIR` for a test copy
//!   (scripts/test-copy.sh);
//! - Linux: `$XDG_RUNTIME_DIR/chartizer/control.sock`, else `<config dir>/chartizer/control.sock`;
//! - Windows: the named pipe `\\.\pipe\chartizer-control-<user name>`.

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

pub fn path() -> String {
    env("CHARTIZER_SOCKET").unwrap_or_else(shipped)
}

#[cfg(windows)]
fn shipped() -> String {
    format!(r"\\.\pipe\chartizer-control-{}", env("USERNAME").unwrap_or_default())
}

#[cfg(not(windows))]
fn shipped() -> String {
    use std::path::PathBuf;
    let dir = |k: &str| env(k).map(PathBuf::from);
    let folder = if cfg!(target_os = "macos") {
        dir("CHARTIZER_DATA_DIR").unwrap_or_else(|| dir("HOME").unwrap_or_else(std::env::temp_dir).join("Library/Application Support/Chartizer"))
    } else {
        dir("XDG_RUNTIME_DIR").or_else(|| dir("XDG_CONFIG_HOME")).or_else(|| dir("HOME").map(|h| h.join(".config"))).unwrap_or_else(std::env::temp_dir).join("chartizer")
    };
    folder.join("control.sock").to_string_lossy().into_owned()
}
