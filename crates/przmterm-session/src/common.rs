//! What the importers of other terminals share: buttons that send text,
//! log file names, colours.

use crate::buttons::MacroButton;
use crate::securecrt::{PASSWORD_PROMPT, Report, looks_like_password};

/// A button that sends `send` (in PrzmTerm's escapes). One whose label
/// says it types a password sends only at a password prompt, and is
/// counted: the password is better kept in the vault.
pub(crate) fn send_button(
    group: &str,
    label: &str,
    send: String,
    description: &str,
    report: &mut Report,
) -> MacroButton {
    let mut button = MacroButton {
        label: label.trim().to_string(),
        send,
        description: description.trim().to_string(),
        ..MacroButton::default()
    };
    if looks_like_password(label) {
        button.only_when = PASSWORD_PROMPT.to_string();
        report
            .plain_passwords
            .push(format!("{group}/{}", label.trim()));
    }
    button
}

/// A log file name in PrzmTerm's codes (`%S`, `%H`, `%Y`, `%M`, `%D`,
/// `%h`, `%m`, `%s`), from another program's: `escape` starts its codes,
/// `codes` says what each becomes, a doubled `escape` is the character
/// itself. A code PrzmTerm has no match for is left out and counted.
pub(crate) fn log_template(
    text: &str,
    escape: char,
    codes: &[(char, &str)],
    report: &mut Report,
) -> String {
    let mut out = String::new();
    let mut lost = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == escape {
            match chars.next() {
                Some(next) if next == escape => out.push(escape),
                Some(next) => match codes.iter().find(|(k, _)| *k == next) {
                    Some((_, code)) => out.push_str(code),
                    None => lost = true,
                },
                None => out.push(escape),
            }
        } else if c == '%' {
            out.push_str("%%");
        } else {
            out.push(c);
        }
    }
    if lost {
        report.log_codes += 1;
    }
    out
}

/// `#rrggbb` from red, green and blue.
pub(crate) fn rgb(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `#rrggbb` from `r,g,b` (decimal).
pub(crate) fn rgb_triple(text: &str) -> Option<String> {
    let parts: Vec<u8> = text
        .split(',')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [r, g, b] = parts.as_slice() else {
        return None;
    };
    Some(rgb(*r, *g, *b))
}

/// `#rrggbb` from `rrggbb` (hexadecimal).
pub(crate) fn rgb_hex(text: &str) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("#{}", hex.to_ascii_lowercase()))
}

/// `#rrggbb` from a Windows COLORREF (`0x00bbggrr`, decimal).
pub(crate) fn rgb_colorref(value: u32) -> String {
    let [r, g, b, _] = value.to_le_bytes();
    rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_names_and_colours() {
        let mut report = Report::default();
        let zoc = [('3', "%Y"), ('2', "%M"), ('1', "%D"), ('+', "%H")];
        assert_eq!(
            log_template("^+_^3^2^1_^7 100%.log", '^', &zoc, &mut report),
            "%H_%Y%M%D_ 100%%.log"
        );
        assert_eq!(report.log_codes, 1, "^7 has no match");
        assert_eq!(log_template("a^^b", '^', &zoc, &mut report), "a^b");
        assert_eq!(report.log_codes, 1);
        assert_eq!(rgb_triple("187, 187,187").as_deref(), Some("#bbbbbb"));
        assert_eq!(rgb_triple("1,2"), None);
        assert_eq!(rgb_hex("FF0000").as_deref(), Some("#ff0000"));
        assert_eq!(rgb_hex("FF00"), None);
        assert_eq!(rgb_colorref(65280), "#00ff00");
        assert_eq!(rgb_colorref(0x0000_00ff), "#ff0000", "COLORREF is BGR");
    }

    #[test]
    fn a_password_button_waits_for_the_prompt() {
        let mut report = Report::default();
        let b = send_button("Bar", "Senha root", "x\\r".into(), "", &mut report);
        assert!(!b.only_when.is_empty());
        assert_eq!(report.plain_passwords, ["Bar/Senha root"]);
        let b = send_button(
            "Bar",
            "show version",
            "show version\\r".into(),
            "",
            &mut report,
        );
        assert!(b.only_when.is_empty());
    }
}
