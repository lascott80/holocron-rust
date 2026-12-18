//! CLI launch argument & `holocron://` deep-link URI parser for Jump List actions,
//! file associations (`.md`), deep links (`holocron://open?vault=...&file=...`),
//! and sign-in (`--hidden`).

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LaunchArgs {
    pub hidden: bool,
    pub new_note: bool,
    pub today: bool,
    pub capture: bool,
    pub open: Option<String>,
    /// Optional vault name or path from a `holocron://open?vault=...&file=...` deep link.
    pub vault: Option<String>,
}

impl LaunchArgs {
    pub fn has_actions(&self) -> bool {
        self.new_note || self.today || self.capture || self.open.is_some() || self.vault.is_some()
    }
}

pub fn parse_launch_args<I, S>(argv: I) -> LaunchArgs
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = LaunchArgs::default();
    let mut args = argv.into_iter().skip(1);
    while let Some(raw) = args.next() {
        let arg = raw.as_ref();
        if let Some(rest) = arg
            .strip_prefix("holocron://")
            .or_else(|| arg.strip_prefix("HOLOCRON://"))
        {
            parse_deep_link(rest, &mut out);
            continue;
        }
        match arg {
            "--hidden" => out.hidden = true,
            "--new-note" => out.new_note = true,
            "--today" => out.today = true,
            "--capture" => out.capture = true,
            "--open" => {
                if let Some(next) = args.next() {
                    out.open = Some(next.as_ref().to_string());
                }
            }
            _ => {
                if let Some(val) = arg.strip_prefix("--open=") {
                    if !val.is_empty() {
                        out.open = Some(val.trim_matches('"').to_string());
                    }
                } else if !arg.starts_with('-')
                    && (arg.to_ascii_lowercase().ends_with(".md")
                        || arg.to_ascii_lowercase().ends_with(".markdown"))
                {
                    out.open = Some(arg.to_string());
                }
            }
        }
    }
    out
}

fn parse_deep_link(rest: &str, out: &mut LaunchArgs) {
    let (action_part, query_part) = match rest.split_once('?') {
        Some((a, q)) => (a.trim_matches('/'), Some(q)),
        None => (rest.trim_matches('/'), None),
    };
    match action_part.to_ascii_lowercase().as_str() {
        "new-note" | "new" => out.new_note = true,
        "today" | "daily" => out.today = true,
        "capture" => out.capture = true,
        "open" | "" => {
            if let Some(q) = query_part {
                for pair in q.split('&') {
                    let Some((k, v)) = pair.split_once('=') else { continue };
                    let decoded = urlencoding::decode(v)
                        .map(|s| s.into_owned())
                        .unwrap_or_else(|_| v.to_string());
                    if decoded.is_empty() {
                        continue;
                    }
                    match k.to_ascii_lowercase().as_str() {
                        "file" | "note" | "path" => out.open = Some(decoded),
                        "vault" => out.vault = Some(decoded),
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jump_list_file_association_and_deep_link_args() {
        let a = parse_launch_args(["Holocron.exe", "--hidden", "--capture"]);
        assert!(a.hidden && a.capture && a.has_actions());

        let b = parse_launch_args(["Holocron.exe", "--open=C:\\Vault\\Note.md"]);
        assert_eq!(b.open.as_deref(), Some("C:\\Vault\\Note.md"));

        let c = parse_launch_args(["Holocron.exe", "C:\\Vault\\Daily.md"]);
        assert_eq!(c.open.as_deref(), Some("C:\\Vault\\Daily.md"));

        let d = parse_launch_args([
            "Holocron.exe",
            "holocron://open?vault=Work&file=Projects%2FPlan.md",
        ]);
        assert_eq!(d.vault.as_deref(), Some("Work"));
        assert_eq!(d.open.as_deref(), Some("Projects/Plan.md"));

        let e = parse_launch_args(["Holocron.exe", "holocron://today"]);
        assert!(e.today);
    }
}
