//! File names that come from the other side (an SFTP listing, an SCP record,
//! a Zmodem header) before a file of that name is made here. A server can
//! send any name; only a plain name stays in the folder it is received into.

/// Windows device names, refused whatever their extension (`NUL.txt` is the
/// device too).
const DEVICES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// `name` when it is one plain file name on this system: not empty, not
/// `.` or `..`, no `/` or `\`, no NUL; on Windows also no drive or stream
/// (`:`), none of `<>"|?*` or control characters, not a device name and not
/// ending in a dot or a space. Otherwise why not.
pub fn check_name(name: &str) -> Result<&str, String> {
    check_name_for(name, cfg!(windows))
}

/// [`check_name`] with Windows' rules or without them.
pub fn check_name_for(name: &str, windows: bool) -> Result<&str, String> {
    let bad = |why: &str| {
        Err(format!(
            "the other side sent an unsafe name {name:?} ({why})"
        ))
    };
    if name.is_empty() || name == "." || name == ".." {
        return bad("not a file name");
    }
    if name.contains(['/', '\\']) {
        return bad("it has a folder in it");
    }
    if name.contains('\0') {
        return bad("it has a NUL character");
    }
    if windows {
        if name.contains(':') {
            return bad("a drive or a stream");
        }
        if name
            .chars()
            .any(|c| "<>\"|?*".contains(c) || (c as u32) < 0x20)
        {
            return bad("a character Windows does not allow");
        }
        if name.ends_with(['.', ' ']) {
            return bad("it ends in a dot or a space");
        }
        let stem = name.split('.').next().unwrap_or(name).trim_end();
        if DEVICES.iter().any(|d| d.eq_ignore_ascii_case(stem)) {
            return bad("a device name");
        }
    }
    // Whatever the rules above missed: one plain component, nothing else.
    let mut parts = std::path::Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(std::path::Component::Normal(_)), None) => Ok(name),
        _ => bad("not a plain file name"),
    }
}

/// A usable name made from `name` (the last part of a path a sender gave):
/// characters this system does not allow become `_`; what still is not a
/// plain name becomes `received`.
pub fn sanitize(name: &str) -> String {
    sanitize_for(name, cfg!(windows))
}

/// [`sanitize`] with Windows' rules or without them.
pub fn sanitize_for(name: &str, windows: bool) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut clean: String = last
        .chars()
        .map(|c| {
            let refused =
                c == '\0' || (windows && (c == ':' || "<>\"|?*".contains(c) || (c as u32) < 0x20));
            if refused { '_' } else { c }
        })
        .collect();
    if windows {
        while clean.ends_with(['.', ' ']) {
            clean.pop();
        }
    }
    match check_name_for(&clean, windows) {
        Ok(_) => clean,
        Err(_) if windows && !clean.is_empty() && clean != "." && clean != ".." => {
            // A device name: kept readable, no longer the device.
            format!("_{clean}")
        }
        Err(_) => "received".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_pass() {
        for name in [
            "report.txt",
            "a b.log",
            "2026-12-19 10:00.log",
            ".bashrc",
            "…ção",
        ] {
            assert_eq!(check_name_for(name, false), Ok(name), "{name}");
        }
        for name in ["report.txt", "a b.log", ".bashrc", "CONSOLE.txt", "nul2"] {
            assert_eq!(check_name_for(name, true), Ok(name), "{name}");
        }
    }

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        for windows in [false, true] {
            for name in [
                "",
                ".",
                "..",
                "../x",
                "../../Library/LaunchAgents/x.plist",
                "/Users/me/.zshrc",
                "a/b",
                "a\\b",
                "..\\..\\x",
                "C:\\x",
                "x\0y",
            ] {
                assert!(check_name_for(name, windows).is_err(), "{name:?} {windows}");
            }
        }
        for name in [
            "C:x.exe",
            "file.txt:stream",
            "NUL",
            "nul.txt",
            "com1",
            "LPT9.log",
            "a?b",
            "end.",
            "end ",
        ] {
            assert!(check_name_for(name, true).is_err(), "{name:?}");
        }
        // Fine on a Mac or Linux (on Windows the path itself has a drive).
        if !cfg!(windows) {
            assert!(check_name_for("C:x.exe", false).is_ok());
        }
    }

    #[test]
    fn sanitized_names_stay_in_the_folder() {
        assert_eq!(sanitize_for("../../etc/passwd", false), "passwd");
        assert_eq!(sanitize_for("C:\\Windows\\evil.exe", true), "evil.exe");
        assert_eq!(sanitize_for("C:evil.exe", true), "C_evil.exe");
        assert_eq!(sanitize_for("NUL", true), "_NUL");
        assert_eq!(sanitize_for("..", false), "received");
        assert_eq!(sanitize_for("dir/", false), "received");
        assert_eq!(sanitize_for("trailing. ", true), "trailing");
        for (name, windows) in [("a:b", true), ("x\0y", false), ("ok.bin", true)] {
            let s = sanitize_for(name, windows);
            assert!(check_name_for(&s, windows).is_ok(), "{name:?} → {s:?}");
        }
    }
}
