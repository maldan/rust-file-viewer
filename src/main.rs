//! No console window when opened via double-click / Explorer.
#![windows_subsystem = "windows"]

mod app;
mod archive;
mod host;
mod preview;
mod ui;
mod win_assoc;

use std::path::PathBuf;

use app::App;
use host::Host;

fn main() {
    #[cfg(windows)]
    win_assoc::set_app_user_model_id();

    let mut args = std::env::args().skip(1);
    let mut open_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--register" => match win_assoc::register() {
                Ok(()) => {
                    win_assoc::report(
                        "MegaFile Viewer",
                        "Registered .mgfl association and icons.",
                    );
                    return;
                }
                Err(e) => {
                    win_assoc::report("MegaFile Viewer", &format!("Register failed: {e}"));
                    std::process::exit(1);
                }
            },
            "--unregister" => match win_assoc::unregister() {
                Ok(()) => {
                    win_assoc::report("MegaFile Viewer", "Unregistered .mgfl association.");
                    return;
                }
                Err(e) => {
                    win_assoc::report("MegaFile Viewer", &format!("Unregister failed: {e}"));
                    std::process::exit(1);
                }
            },
            "-h" | "--help" => {
                win_assoc::report(
                    "MegaFile Viewer",
                    "Usage: file-viewer [path.mgfl] | --register | --unregister",
                );
                return;
            }
            other if other.starts_with('-') => {
                win_assoc::report("MegaFile Viewer", &format!("Unknown flag: {other}"));
                std::process::exit(2);
            }
            other => {
                open_path = Some(PathBuf::from(other));
            }
        }
    }

    Host::run(App::new(open_path));
}
