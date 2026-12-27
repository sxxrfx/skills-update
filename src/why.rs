//! Turns what a tool said about a failure into one plain sentence, and says who has to act.
use crate::ask::{Answer, End};
use serde_json::{Value, json};

pub const STOPPED: &str = "You stopped it before it was done.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    /// One sentence.
    pub text: String,
    /// Waiting does not repair it.
    pub needs_you: bool,
    /// The command that repairs it, when there is one.
    pub fix: Option<String>,
    /// It failed because this computer has no internet.
    pub offline: bool,
}

impl Why {
    pub fn later(text: impl Into<String>) -> Why {
        Why { text: text.into(), needs_you: false, fix: None, offline: false }
    }

    pub fn yours(text: impl Into<String>, fix: Option<&str>) -> Why {
        Why { needs_you: true, fix: fix.map(str::to_string), ..Why::later(text) }
    }

    pub fn to_json(&self) -> Value {
        json!({"text": self.text, "needsYou": self.needs_you, "fix": self.fix, "offline": self.offline})
    }

    pub fn from_json(v: &Value) -> Why {
        Why {
            text: v["text"].as_str().unwrap_or("It is not known why.").into(),
            needs_you: v["needsYou"] == true,
            fix: v["fix"].as_str().map(str::to_string),
            offline: v["offline"] == true,
        }
    }
}

/// Why a command failed. `words` is what it said about this one skill, when it said more than one thing.
pub fn why(answer: &Answer, words: Option<&str>) -> Why {
    let tool = answer.line.split(' ').next().unwrap_or_default();
    match answer.end {
        End::TooLong => return Why::later("It did not answer in time and was given up."),
        End::Killed => return Why::later(format!("{tool} was ended before it was done.")),
        End::Stopped => return Why::later(STOPPED),
        End::Missing => return Why::yours(format!("{tool} is not on this computer."), None),
        End::Stuck => return Why::later(format!("{tool} could not run: {}.", answer.err.trim_end_matches('.'))),
        End::Exit(_) => {}
    }
    let all = answer.all();
    explain(words.unwrap_or(&all))
}

pub fn explain(text: &str) -> Why {
    let low = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let who = if low.contains("github") { "GitHub" } else { "Its server" };
    let sign_in = (who == "GitHub").then_some("gh auth login");
    if has(&[
        "could not resolve host",
        "enotfound",
        "eai_again",
        "getaddrinfo",
        "network is unreachable",
        "enetunreach",
        "no such host",
        "error connecting to",
    ]) {
        return Why { offline: true, ..Why::later("Its server could not be found.") };
    }
    if has(&[
        "could not read username",
        "could not read password",
        "authentication failed",
        "terminal prompts disabled",
        "gh auth login",
        "bad credentials",
        "http 401",
    ]) {
        return Why::yours(format!("{who} asked for a password."), sign_in);
    }
    if has(&["permission denied (publickey", "host key verification failed", "ssh authentication failed"]) {
        return Why::yours(format!("{who} did not accept your SSH key."), None);
    }
    if has(&[
        "repository not found",
        "does not appear to be a git repository",
        "http 404",
        "not found (http 404",
        "is not the repository it was installed from",
    ]) {
        return Why::yours("Its source is gone, or you may no longer see it.", None);
    }
    if has(&["rate limit", "http 429", "too many requests"]) {
        return Why::later(format!("{who} asked to slow down."));
    }
    if has(&["no space left"]) {
        return Why::yours("The disk is full.", None);
    }
    if has(&[
        "etimedout",
        "timed out",
        "timeout",
        "econnrefused",
        "connection refused",
        "econnreset",
        "connection reset",
        "could not connect",
        "couldn't connect",
        "failed to connect",
        "http 50",
        "the remote end hung up",
    ]) {
        return Why::later("Its server did not answer.");
    }
    if has(&["not possible to fast-forward", "diverging branches", "diverged"]) {
        return Why::yours("You and its source both changed it.", None);
    }
    Why::later(sentence(text))
}

/// The line that names the error, since the very last one is often a progress bar.
fn sentence(text: &str) -> String {
    // What pnpm says while it fetches a program is no reason.
    let fetching = |l: &str| ["Progress: ", "Packages: "].iter().any(|w| l.starts_with(w)) || l.chars().all(|c| "+-".contains(c));
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !fetching(l)).collect();
    let bad = |l: &&&str| {
        let l = l.to_lowercase();
        ["error", "fail", "fatal", "denied", "invalid", "cannot", "✘"].iter().any(|w| l.contains(w))
    };
    let Some(line) = lines.iter().rfind(bad).or(lines.last()) else { return "It failed without saying why.".into() };
    let line = line.trim_start_matches(|c: char| !c.is_alphanumeric()).trim_end_matches(':');
    let line = ["Error: ", "error: ", "fatal: "].iter().find_map(|w| line.strip_prefix(w)).unwrap_or(line);
    let mut short: String = line.chars().take(90).collect();
    if short.len() < line.len() {
        short.push('…');
    } else if !short.ends_with(['.', '!', '?']) {
        short.push('.');
    }
    let mut chars = short.chars();
    chars.next().map_or(short.clone(), |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_one_plain_sentence_with_its_repair() {
        let ask = explain("fatal: could not read Username for 'https://github.com': terminal prompts disabled");
        assert_eq!((ask.text.as_str(), ask.fix.as_deref(), ask.needs_you), ("GitHub asked for a password.", Some("gh auth login"), true));
        assert_eq!(explain("Error: connect ETIMEDOUT 203.0.113.7:443").text, "Its server did not answer.");
        assert!(explain("fatal: unable to access 'https://x/': Could not resolve host: x").offline);
        assert!(!explain("connect ECONNREFUSED").needs_you);
    }

    #[test]
    fn an_unknown_reason_is_the_line_that_names_the_error() {
        assert_eq!(explain("Error: the moon is in the way\nProgress: 1\n").text, "The moon is in the way.");
        assert_eq!(explain("error: these would be overwritten:\n\ta.md\nAborting").text, "These would be overwritten.");
        assert_eq!(explain("").text, "It failed without saying why.");
        assert_eq!(
            explain("Packages: +1\n+\nProgress: resolved 1, reused 1, downloaded 0, added 1, done\n").text,
            "It failed without saying why."
        );
        assert_eq!(explain(&format!("error {}", "x".repeat(300))).text.chars().count(), 91);
    }
}
