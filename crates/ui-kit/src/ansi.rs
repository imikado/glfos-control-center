//! Nettoyage des lignes de journal relayées par le helper (spec §5.3) :
//! séquences ANSI retirées, retours chariot interprétés.

/// Retire les séquences d'échappement ANSI (couleurs, déplacements du
/// curseur, titres OSC) et ne garde que le dernier segment après un `\r`
/// (barres de progression de `nix`), comme `rebuild_dialog.py` de nix-samba.
///
/// Les autres caractères de contrôle (sauf la tabulation) sont supprimés.
pub fn clean_log_line(line: &str) -> String {
    let stripped = strip_ansi(line);
    let last = stripped
        .split('\r')
        .rev()
        .find(|segment| !segment.is_empty())
        .unwrap_or("");
    last.chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .collect()
}

/// Retire les séquences ANSI : CSI (`ESC [ … lettre`), OSC (`ESC ] … BEL` ou
/// `ESC ] … ESC \`) et les échappements à deux caractères (`ESC x`).
pub fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' && c != '\u{9b}' {
            out.push(c);
            continue;
        }
        let csi = c == '\u{9b}' || chars.peek() == Some(&'[');
        if csi {
            if c == '\u{1b}' {
                chars.next();
            }
            // Paramètres et intermédiaires, puis un octet final 0x40..=0x7e.
            for next in chars.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&next) {
                    break;
                }
            }
        } else if chars.peek() == Some(&']') {
            chars.next();
            while let Some(next) = chars.next() {
                if next == '\u{7}' {
                    break;
                }
                if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                    chars.next();
                    break;
                }
            }
        } else {
            // ESC suivi d'un seul caractère (ESC 7, ESC c…).
            chars.next();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_removed() {
        assert_eq!(
            strip_ansi("\u{1b}[1;32mbuilding\u{1b}[0m done"),
            "building done"
        );
        assert_eq!(strip_ansi("\u{1b}[?25lhidden cursor"), "hidden cursor");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn osc_titles_are_removed() {
        assert_eq!(strip_ansi("\u{1b}]0;title\u{7}text"), "text");
        assert_eq!(strip_ansi("\u{1b}]8;;http://x\u{1b}\\link"), "link");
    }

    #[test]
    fn carriage_returns_keep_the_last_segment() {
        assert_eq!(
            clean_log_line("[1/3 built] copying\r[2/3 built] copying\r"),
            "[2/3 built] copying"
        );
        assert_eq!(clean_log_line("a\u{1b}[K\rb"), "b");
    }

    #[test]
    fn control_characters_are_dropped() {
        assert_eq!(clean_log_line("a\u{7}b\tc"), "ab\tc");
        assert_eq!(clean_log_line(""), "");
        // Séquence tronquée en fin de ligne : pas de panique.
        assert_eq!(strip_ansi("x\u{1b}["), "x");
        assert_eq!(strip_ansi("x\u{1b}"), "x");
    }

    #[test]
    fn unicode_is_preserved() {
        assert_eq!(clean_log_line("é → \u{1b}[31mñ\u{1b}[0m"), "é → ñ");
    }
}
