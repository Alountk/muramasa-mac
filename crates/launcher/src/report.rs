//! "Report a problem": a GitHub issue already filled in with what helps to find the cause, which the person reads and
//! sends from their own browser. Opening the address hands the scrubbed report to GitHub, but no issue is published
//! until the person submits it. Nothing about the game's files goes in.
use std::process::Command;

/// Where reports go.
const ISSUES: &str = "https://github.com/Alountk/muramasa-mac/issues/new";

/// The longest address that browsers and GitHub take without cutting it.
const LONGEST_URL: usize = 7000;

/// How many of the last lines of the log go into a report.
pub const LOG_LINES: usize = 40;

/// What kind of Mac this is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub macos: String,
    pub chip: String,
    pub memory: String,
}

impl Machine {
    /// Asks the system. What it cannot tell is "unknown".
    pub fn ask() -> Machine {
        let say = |program: &str, args: &[&str]| {
            Command::new(program)
                .args(args)
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
                .filter(|text| !text.is_empty())
        };
        Machine {
            macos: say("sw_vers", &["-productVersion"]).unwrap_or_else(|| "unknown".into()),
            chip: say("sysctl", &["-n", "machdep.cpu.brand_string"])
                .unwrap_or_else(|| "unknown".into()),
            memory: say("sysctl", &["-n", "hw.memsize"])
                .and_then(|bytes| bytes.parse::<u64>().ok())
                .map_or_else(|| "unknown".into(), |bytes| format!("{} GB", bytes >> 30)),
        }
    }
}

/// Takes out what says who the person is: their home folder, their name, and the names of their disks.
pub fn scrub(text: &str, home: Option<&str>) -> String {
    let mut text = text.to_string();
    if let Some(home) = home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| h.len() > 1)
    {
        text = text.replace(home, "~");
        if let Some(name) = home.rsplit('/').next().filter(|name| name.len() > 1) {
            text = text.replace(name, "<user>");
        }
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("/Volumes/") {
        let (before, after) = rest.split_at(at + "/Volumes/".len());
        out.push_str(before);
        out.push_str("<disk>");
        // The name ends at the next folder or at the end of the line, whichever comes first.
        rest = after.find(['/', '\n']).map_or("", |end| &after[end..]);
    }
    out.push_str(rest);
    out
}

/// The last `count` lines of `log`.
pub fn tail(log: &str, count: usize) -> Vec<&str> {
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(count)..].to_vec()
}

/// The text of the issue.
pub fn body(version: &str, machine: &Machine, log: &[&str]) -> String {
    let mut text = format!(
        "**What happened**\n\n_(Write here what you saw, and what you were doing.)_\n\n**This Mac**\n\n- Muramasa Mac: {version}\n- macOS: {}\n- Chip: {}\n- Memory: {}\n\n",
        machine.macos, machine.chip, machine.memory
    );
    text.push_str("**The end of the log**\n\n```\n");
    for line in log {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("```\n");
    text
}

/// Percent-encodes `text` for an address.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The address of the new issue. When the log is too long for an address, its oldest lines are the ones left out.
pub fn issue_url(version: &str, machine: &Machine, log: &[&str]) -> String {
    let url = |log: &[&str]| {
        format!(
            "{ISSUES}?title={}&body={}",
            encode("Problem report"),
            encode(&body(version, machine, log))
        )
    };
    let mut from = 0;
    while from < log.len() && url(&log[from..]).len() > LONGEST_URL {
        from += 1;
    }
    url(&log[from..])
}

/// Opens `url` in the person's browser.
pub fn open(url: &str) -> std::io::Result<()> {
    open_with("open", url)
}

/// Runs `program url` and waits for it, so that a failure is told and the process is reaped.
fn open_with(program: &str, url: &str) -> std::io::Result<()> {
    let status = Command::new(program).arg(url).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "{program} ended with {status}"
        )))
    }
}

/// Opens the report for the log at `log_file`.
pub fn send(log_file: &std::path::Path, home: Option<&str>) -> std::io::Result<()> {
    let log = std::fs::read_to_string(log_file).unwrap_or_default();
    let log = scrub(&log, home);
    let url = issue_url(
        env!("CARGO_PKG_VERSION"),
        &Machine::ask(),
        &tail(&log, LOG_LINES),
    );
    open(&url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> Machine {
        Machine {
            macos: "27.2".into(),
            chip: "Apple M4".into(),
            memory: "16 GB".into(),
        }
    }

    #[test]
    fn the_home_folder_the_name_and_the_disks_do_not_go_out() {
        let text = "game in /Users/alountk/Games and /Volumes/Mac_Nvme/dump/x, by alountk";
        let clean = scrub(text, Some("/Users/alountk"));
        assert_eq!(
            clean,
            "game in ~/Games and /Volumes/<disk>/dump/x, by <user>"
        );
        assert!(!clean.contains("alountk") && !clean.contains("Mac_Nvme"));
    }

    #[test]
    fn a_disk_name_stops_at_the_end_of_its_line() {
        let text = "save data in /Volumes/PrivateDisk\n-- newer line\nat /Volumes/A B/x";
        assert_eq!(
            scrub(text, None),
            "save data in /Volumes/<disk>\n-- newer line\nat /Volumes/<disk>/x"
        );
    }

    #[test]
    fn a_disk_at_the_end_of_the_text_is_scrubbed_too() {
        assert_eq!(scrub("at /Volumes/Secret", None), "at /Volumes/<disk>");
    }

    #[test]
    fn a_browser_helper_that_fails_is_an_error() {
        assert!(open_with("true", "https://example.org").is_ok());
        let failed = open_with("false", "https://example.org").unwrap_err();
        assert!(failed.to_string().contains("false"), "{failed}");
        assert!(open_with("/no/such/program", "https://example.org").is_err());
    }

    #[test]
    fn only_the_last_lines_of_the_log_are_taken() {
        assert_eq!(tail("a\nb\nc\nd", 2), vec!["c", "d"]);
        assert_eq!(tail("a\nb", 5), vec!["a", "b"]);
        assert!(tail("", 5).is_empty());
    }

    #[test]
    fn the_body_tells_the_machine_and_holds_the_log() {
        let text = body("0.0.1", &machine(), &["-- one", "-- two"]);
        for wanted in ["0.0.1", "27.2", "Apple M4", "16 GB", "-- one\n-- two\n"] {
            assert!(text.contains(wanted), "{wanted} missing from {text}");
        }
    }

    #[test]
    fn an_address_has_no_spaces_nor_line_breaks() {
        assert_eq!(encode("a b\n&é"), "a%20b%0A%26%C3%A9");
        let url = issue_url("0.0.1", &machine(), &["-- one"]);
        assert!(url.starts_with("https://github.com/Alountk/muramasa-mac/issues/new?title="));
        assert!(!url.contains(' ') && !url.contains('\n'));
    }

    #[test]
    fn a_long_log_loses_its_oldest_lines_to_fit_the_address() {
        let lines: Vec<String> = (0..2000).map(|i| format!("-- line number {i}")).collect();
        let log: Vec<&str> = lines.iter().map(String::as_str).collect();
        let url = issue_url("0.0.1", &machine(), &log);
        assert!(url.len() <= LONGEST_URL, "{} long", url.len());
        assert!(url.contains(&encode("-- line number 1999")));
        assert!(!url.contains(&encode("-- line number 0\n")));
    }
}
