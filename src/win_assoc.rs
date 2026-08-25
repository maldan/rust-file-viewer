//! Register / unregister `.mgfl` file association (per-user HKCU).

#[cfg(windows)]
pub fn register() -> Result<(), String> {
    use std::env;
    use winreg::enums::*;
    use winreg::RegKey;

    let exe_path = env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe_path.to_string_lossy();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (classes, _) = hkcu
        .create_subkey("Software\\Classes")
        .map_err(|e| e.to_string())?;

    let prog_id = "MegaFileViewer.mgfl";
    {
        let (key, _) = classes.create_subkey(prog_id).map_err(|e| e.to_string())?;
        key.set_value("", &"MegaFile Archive")
            .map_err(|e| e.to_string())?;

        let (icon, _) = key
            .create_subkey("DefaultIcon")
            .map_err(|e| e.to_string())?;
        // Index 0 = first icon embedded in the exe (via winresource).
        icon.set_value("", &format!("\"{exe}\",0"))
            .map_err(|e| e.to_string())?;

        let (cmd, _) = key
            .create_subkey("shell\\open\\command")
            .map_err(|e| e.to_string())?;
        cmd.set_value("", &format!("\"{exe}\" \"%1\""))
            .map_err(|e| e.to_string())?;
    }
    {
        let (ext, _) = classes.create_subkey(".mgfl").map_err(|e| e.to_string())?;
        ext.set_value("", &prog_id).map_err(|e| e.to_string())?;
        // Some shells also look at extension-level DefaultIcon.
        let (icon, _) = ext
            .create_subkey("DefaultIcon")
            .map_err(|e| e.to_string())?;
        icon.set_value("", &format!("\"{exe}\",0"))
            .map_err(|e| e.to_string())?;
    }

    notify_shell();
    Ok(())
}

#[cfg(windows)]
pub fn unregister() -> Result<(), String> {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu
        .open_subkey_with_flags("Software\\Classes", KEY_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = classes.delete_subkey_all("MegaFileViewer.mgfl");
    if let Ok(ext) = classes.open_subkey_with_flags(".mgfl", KEY_READ | KEY_WRITE) {
        let val: Result<String, _> = ext.get_value("");
        if matches!(val.as_deref(), Ok("MegaFileViewer.mgfl")) {
            let _ = classes.delete_subkey_all(".mgfl");
        }
    }
    notify_shell();
    Ok(())
}

#[cfg(windows)]
fn notify_shell() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // Tell Explorer to refresh file association icons.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

#[cfg(windows)]
pub fn report(title: &str, body: &str) {
    use std::io::Write;

    attach_parent_console();
    let wrote = std::fs::OpenOptions::new()
        .write(true)
        .open("CONOUT$")
        .and_then(|mut f| writeln!(f, "{title}: {body}"))
        .is_ok();
    if !wrote {
        show_message(title, body);
    }
}

#[cfg(windows)]
fn show_message(title: &str, body: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK};

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
    let title_w = wide(title);
    let body_w = wide(body);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK,
        );
    }
}

#[cfg(windows)]
pub fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
pub fn register() -> Result<(), String> {
    Err("file association only implemented on Windows".into())
}

#[cfg(not(windows))]
pub fn unregister() -> Result<(), String> {
    Err("file association only implemented on Windows".into())
}

#[cfg(not(windows))]
pub fn report(title: &str, body: &str) {
    eprintln!("{title}: {body}");
}

#[cfg(not(windows))]
pub fn attach_parent_console() {}
