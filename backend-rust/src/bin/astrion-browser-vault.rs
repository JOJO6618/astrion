#[cfg(any(target_os = "linux", target_os = "windows"))]
mod browser_vault;

#[cfg(target_os = "linux")]
fn main() {
    if browser_vault::serve().is_err() {
        // Do not disclose request contents, credentials, or filesystem paths.
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    // Socket activation and credential directories are Linux-only.
}
