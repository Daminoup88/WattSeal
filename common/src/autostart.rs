//! Registers/unregisters WattSeal to launch automatically when the user logs in.
//!
//! Windows is backed by the per-user `Run` registry key (no admin rights required).
//! Linux follows the XDG autostart spec: a `wattseal.desktop` file is written to the
//! `autostart` folder of the XDG config dir. Other platforms are not yet supported and
//! report the feature as unavailable.

#[cfg(target_os = "windows")]
mod platform {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "WattSeal";

    /// Returns `true` if a startup entry for WattSeal exists in the registry.
    pub fn is_enabled() -> bool {
        let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY_PATH) else {
            return false;
        };
        hkcu.get_value::<String, _>(VALUE_NAME).is_ok()
    }

    /// Adds or removes the WattSeal startup registry entry.
    ///
    /// When enabling, the entry launches the current executable in background
    /// mode (tray icon only), matching how the app behaves when auto-started.
    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu.create_subkey(RUN_KEY_PATH).map_err(|e| e.to_string())?;

        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let command = format!("\"{}\" --background", exe.display());
            key.set_value(VALUE_NAME, &command).map_err(|e| e.to_string())?;
            crate::clog!("\u{2713} Registered launch-on-startup entry {RUN_KEY_PATH}\\{VALUE_NAME} = {command}");
            Ok(())
        } else {
            match key.delete_value(VALUE_NAME) {
                Ok(()) => {
                    crate::clog!("\u{2713} Removed launch-on-startup entry {RUN_KEY_PATH}\\{VALUE_NAME}");
                    Ok(())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    crate::clog!("\u{2713} Launch-on-startup entry {RUN_KEY_PATH}\\{VALUE_NAME} already absent");
                    Ok(())
                }
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

/// File name of the XDG autostart entry, inside the `autostart` config subfolder.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const DESKTOP_FILE_NAME: &str = "wattseal.desktop";

/// Quotes `arg` for the `Exec` key of a Desktop Entry, per the Desktop Entry spec:
/// the argument is wrapped in double quotes, reserved characters are escaped with a backslash,
/// and literal `%` characters are doubled.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn quote_exec_arg(arg: &str) -> String {
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    for c in arg.chars() {
        if c == '%' {
            quoted.push('%');
        }
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// Escapes a value for a Desktop Entry string key. Backslashes are doubled because the
/// `Exec` quoting above is itself a backslash escape layer inside the string value.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn escape_desktop_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// Builds the content of the `wattseal.desktop` autostart entry for `exec_path`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_entry_content(exec_path: &str) -> String {
    let exec = format!("{} --background", quote_exec_arg(exec_path));
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=WattSeal\n\
         Comment=Monitor the power consumption of your system\n\
         Exec={}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        escape_desktop_value(&exec)
    )
}

/// Returns `true` if a Desktop Entry marks itself as `Hidden=true`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_entry_is_hidden(content: &str) -> bool {
    content.lines().any(|line| line.trim() == "Hidden=true")
}

#[cfg(target_os = "linux")]
mod platform {
    use std::{fs, io, path::PathBuf};

    use super::{DESKTOP_FILE_NAME, desktop_entry_content, desktop_entry_is_hidden};

    /// Path of the autostart entry: `$XDG_CONFIG_HOME/autostart/wattseal.desktop`
    /// (falls back to `~/.config/autostart/wattseal.desktop`).
    fn autostart_file() -> Result<PathBuf, String> {
        let config = dirs::config_dir().ok_or("Could not determine the user config directory")?;
        Ok(config.join("autostart").join(DESKTOP_FILE_NAME))
    }

    /// The executable to launch on login. Inside an AppImage `current_exe()` points into a
    /// temporary mount, so the real AppImage path from `$APPIMAGE` is preferred.
    fn launch_path() -> Result<String, String> {
        let path = match std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) {
            Some(appimage) => PathBuf::from(appimage),
            None => std::env::current_exe().map_err(|e| e.to_string())?,
        };
        Ok(path.display().to_string())
    }

    /// Returns `true` if the autostart entry exists and is not marked `Hidden=true`.
    pub fn is_enabled() -> bool {
        let Ok(path) = autostart_file() else {
            return false;
        };
        match fs::read_to_string(&path) {
            Ok(content) => !desktop_entry_is_hidden(&content),
            Err(_) => false,
        }
    }

    /// Writes or removes the XDG autostart entry for WattSeal.
    ///
    /// When enabling, the entry launches the executable in background mode (tray icon only).
    /// Runs entirely as the current user; never attempts to elevate privileges.
    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let path = autostart_file()?;

        if enabled {
            let exec_path = launch_path()?;
            let content = desktop_entry_content(&exec_path);
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            fs::write(&path, content).map_err(|e| e.to_string())?;
            crate::clog!("\u{2713} Registered launch-on-startup entry {}", path.display());
            Ok(())
        } else {
            match fs::remove_file(&path) {
                Ok(()) => {
                    crate::clog!("\u{2713} Removed launch-on-startup entry {}", path.display());
                    Ok(())
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    crate::clog!("\u{2713} Launch-on-startup entry {} already absent", path.display());
                    Ok(())
                }
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod platform {
    pub fn is_enabled() -> bool {
        false
    }

    pub fn set_enabled(_enabled: bool) -> Result<(), String> {
        Err("Launch on startup is currently only supported on Windows".to_string())
    }
}

pub use platform::{is_enabled, set_enabled};

/// Returns `true` if launch-on-startup is supported on this platform.
pub const fn is_supported() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_exec_arg_plain_path() {
        assert_eq!(quote_exec_arg("/opt/WattSeal.AppImage"), "\"/opt/WattSeal.AppImage\"");
    }

    #[test]
    fn quote_exec_arg_escapes_spaces_untouched() {
        assert_eq!(
            quote_exec_arg("/home/user/My Apps/WattSeal"),
            "\"/home/user/My Apps/WattSeal\""
        );
    }

    #[test]
    fn quote_exec_arg_escapes_reserved_characters() {
        assert_eq!(quote_exec_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_exec_arg("a`b"), "\"a\\`b\"");
        assert_eq!(quote_exec_arg("a$b"), "\"a\\$b\"");
        assert_eq!(quote_exec_arg("a\\b"), "\"a\\\\b\"");
    }

    #[test]
    fn quote_exec_arg_escapes_percent() {
        assert_eq!(quote_exec_arg("/opt/100% WattSeal"), "\"/opt/100%% WattSeal\"");
    }

    #[test]
    fn escape_desktop_value_doubles_backslashes() {
        assert_eq!(escape_desktop_value("a\\b"), "a\\\\b");
        assert_eq!(escape_desktop_value("plain"), "plain");
    }

    #[test]
    fn desktop_entry_content_has_expected_keys() {
        let content = desktop_entry_content("/opt/WattSeal.AppImage");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines[0], "[Desktop Entry]");
        assert!(lines.contains(&"Type=Application"));
        assert!(lines.contains(&"Name=WattSeal"));
        assert!(lines.contains(&"Exec=\"/opt/WattSeal.AppImage\" --background"));
        assert!(lines.contains(&"Terminal=false"));
        assert!(lines.contains(&"X-GNOME-Autostart-enabled=true"));
        assert!(lines.iter().any(|l| l.starts_with("Comment=")));
        assert!(content.ends_with('\n'));
    }

    #[test]
    fn desktop_entry_content_quotes_exec_path_with_spaces_and_specials() {
        let content = desktop_entry_content("/opt/my $app/Watt \"Seal\"");
        // Exec quoting yields `"/opt/my \$app/Watt \"Seal\""`; the string-value layer then doubles each backslash.
        assert!(content.contains("Exec=\"/opt/my \\\\$app/Watt \\\\\"Seal\\\\\"\" --background\n"));
    }

    #[test]
    fn desktop_entry_is_hidden_detects_hidden_true() {
        assert!(desktop_entry_is_hidden("[Desktop Entry]\nHidden=true\n"));
        assert!(!desktop_entry_is_hidden("[Desktop Entry]\nHidden=false\n"));
        assert!(!desktop_entry_is_hidden(&desktop_entry_content("/x")));
    }

    /// Exercises the real file lifecycle under a temporary `XDG_CONFIG_HOME`. Kept as a single
    /// test because it mutates process-wide environment variables.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_autostart_file_lifecycle() {
        let base = std::env::temp_dir().join(format!("wattseal-autostart-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // SAFETY: this is the only test that touches these variables, and no other test in this
        // crate reads them, so there is no concurrent access to the environment.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", &base);
            std::env::set_var("APPIMAGE", "/tmp/Watt Seal.AppImage");
        }

        let file = base.join("autostart").join("wattseal.desktop");
        assert!(!is_enabled());

        set_enabled(true).unwrap();
        assert!(file.exists());
        let content = std::fs::read_to_string(&file).unwrap();
        assert!(content.contains("Exec=\"/tmp/Watt Seal.AppImage\" --background\n"));
        assert!(is_enabled());

        // Hidden=true disables the entry without removing it.
        std::fs::write(&file, "[Desktop Entry]\nHidden=true\n").unwrap();
        assert!(!is_enabled());

        set_enabled(true).unwrap();
        set_enabled(false).unwrap();
        assert!(!file.exists());
        assert!(!is_enabled());
        // Disabling when already absent is still Ok.
        set_enabled(false).unwrap();

        // SAFETY: see above; restoring the variables before the test ends.
        unsafe {
            std::env::remove_var("APPIMAGE");
            std::env::remove_var("XDG_CONFIG_HOME");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
