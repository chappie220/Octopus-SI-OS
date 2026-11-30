#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::open()
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Build Octopus for Windows to launch the desktop client.");
}
