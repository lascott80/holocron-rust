//! Native Windows installed font family enumeration via the Registry (`winreg`),
//! replacing Electron's `reg.exe` subprocess.

use std::collections::BTreeMap;

pub fn list_installed_fonts() -> Vec<String> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        let subkey = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(key) = RegKey::predef(root).open_subkey(subkey) {
                for (name, _) in key.enum_values().flatten() {
                    let stripped = strip_paren_suffix(name.trim());
                    for part in stripped.split(" & ") {
                        let family = clean_family_name(part);
                        if !family.is_empty() && !family.starts_with('@') {
                            let lower = family.to_ascii_lowercase();
                            seen.entry(lower).or_insert(family);
                        }
                    }
                }
            }
        }
        let mut out: Vec<String> = seen.into_values().collect();
        out.sort_by(|a, b| holocron_core::paths::natural_cmp(a, b));
        out
    }

    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn strip_paren_suffix(s: &str) -> &str {
    if let Some(idx) = s.rfind('(') {
        if s.ends_with(')') {
            return s[..idx].trim();
        }
    }
    s
}

#[cfg(windows)]
fn clean_family_name(face: &str) -> String {
    let mut words: Vec<&str> = face.split_whitespace().collect();
    while words.len() > 1 {
        let last = words.last().unwrap().to_ascii_lowercase().replace('-', "");
        if matches!(last.as_str(), "regular" | "bold" | "italic" | "oblique") {
            words.pop();
        } else {
            break;
        }
    }
    words.join(" ")
}
