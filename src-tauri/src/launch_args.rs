//! CLI launch argument parser for Jump List actions, file associations, and sign-in (`--hidden`).

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LaunchArgs {
    pub hidden: bool,
    pub new_note: bool,
    pub today: bool,
    pub capture: bool,
    pub open: Option<String>,
}

impl LaunchArgs {
    pub fn has_actions(&self) -> bool {
        self.new_note || self.today || self.capture || self.open.is_some()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jump_list_and_file_association_args() {
        let a = parse_launch_args(["Holocron.exe", "--hidden", "--capture"]);
        assert!(a.hidden && a.capture && a.has_actions());

        let b = parse_launch_args(["Holocron.exe", "--open=C:\\Vault\\Note.md"]);
        assert_eq!(b.open.as_deref(), Some("C:\\Vault\\Note.md"));

        let c = parse_launch_args(["Holocron.exe", "C:\\Vault\\Daily.md"]);
        assert_eq!(c.open.as_deref(), Some("C:\\Vault\\Daily.md"));
    }
}
