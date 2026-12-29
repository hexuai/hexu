//! What the agent is told, and how its results are read.

use super::github::MOST_BODY;
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use std::path::Path;

const MOST_JSON: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Bug,
    AlreadyFixed,
    Duplicate,
    Outside,
    /// Not a fault, such as a question or a wish.
    NoBug,
    #[default]
    Unclear,
}

impl Verdict {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bug => "A bug in TPUI",
            Self::AlreadyFixed => "Already fixed",
            Self::Duplicate => "Already known",
            Self::Outside => "Not caused by TPUI",
            Self::NoBug => "Not a bug",
            Self::Unclear => "Cause not clear",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    #[default]
    Low,
    Medium,
    High,
}

impl Confidence {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "A guess",
            Self::Medium => "Fairly sure",
            Self::High => "Sure",
        }
    }
}

/// `triage.json`. The fields without a default have to be there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Triage {
    pub verdict: Verdict,
    pub confidence: Confidence,
    pub title: String,
    pub cause: String,
    #[serde(default)]
    pub reproduced: bool,
    #[serde(default)]
    pub fixable: bool,
    #[serde(default)]
    pub related: String,
}

/// `fix.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fix {
    pub fixed: bool,
    #[serde(default)]
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub failed_before: bool,
    /// The agent found another cause than the one that was shown to the user.
    #[serde(default)]
    pub diagnosis_changed: bool,
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(default)]
    pub risks: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub command: String,
    pub passed: bool,
    #[serde(default)]
    pub note: String,
}

impl Fix {
    /// Why a person has to look at the fix before it goes on, if one has to.
    pub fn doubt(&self) -> Option<&'static str> {
        if self.diagnosis_changed {
            Some("The agent found another cause while it wrote the fix")
        } else if !self.failed_before {
            Some("No test shows that the bug was there before the fix")
        } else if self.checks.is_empty() {
            Some("The agent ran no checks")
        } else if self.checks.iter().any(|check| !check.passed) {
            Some("A check failed")
        } else {
            None
        }
    }
}

/// Reads a file that the agent wrote, but none that it links to.
fn read_file(folder: &Path, name: &str, most: u64) -> Result<String, String> {
    let path = folder.join(name);
    let is_plain = |path: &Path, is_folder: bool| {
        std::fs::symlink_metadata(path).is_ok_and(|data| if is_folder { data.is_dir() } else { data.is_file() })
    };
    if !is_plain(folder, true) || !is_plain(&path, false) {
        return Err(format!("{name} is missing"));
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(&path).map_err(|_| format!("{name} cannot be read"))?;
    file.take(most + 1).read_to_end(&mut bytes).map_err(|_| format!("{name} cannot be read"))?;
    if bytes.len() as u64 > most {
        return Err(format!("{name} is longer than {} KB", most / 1024));
    }
    String::from_utf8(bytes).map_err(|_| format!("{name} is not in UTF-8"))
}

fn read_json<T: serde::de::DeserializeOwned>(folder: &Path, name: &str) -> Result<T, String> {
    serde_json::from_str(&read_file(folder, name, MOST_JSON)?).map_err(|error| format!("{name} has a mistake: {error}"))
}

fn need(is_there: bool, what: &str) -> Result<(), String> {
    if is_there { Ok(()) } else { Err(what.to_owned()) }
}

pub fn read_triage(folder: &Path) -> Result<(Triage, String), String> {
    let mut triage: Triage = read_json(folder, "triage.json")?;
    triage.title = one_line(&triage.title, 120);
    need(!triage.title.is_empty(), "triage.json has no title")?;
    need(!triage.cause.trim().is_empty(), "triage.json has no cause")?;
    let issue = match read_file(folder, "issue.md", MOST_BODY as u64) {
        Ok(issue) => issue,
        // There is nothing to file.
        Err(_) if triage.verdict != Verdict::Bug => String::new(),
        Err(error) => return Err(error),
    };
    need(triage.verdict != Verdict::Bug || !issue.trim().is_empty(), "issue.md is empty")?;
    Ok((triage, issue))
}

pub fn read_fix(folder: &Path) -> Result<(Fix, String), String> {
    let mut fix: Fix = read_json(folder, "fix.json")?;
    fix.title = one_line(&fix.title, 120);
    if !fix.fixed {
        need(!fix.summary.trim().is_empty(), "fix.json does not say why there is no fix")?;
        return Ok((fix, String::new()));
    }
    need(!fix.title.is_empty(), "fix.json has no title")?;
    let pull = read_file(folder, "pull-request.md", MOST_BODY as u64)?;
    need(!pull.trim().is_empty(), "pull-request.md is empty")?;
    Ok((fix, pull))
}

pub fn one_line(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    super::tools::clip(&line, most).trim_end().to_owned()
}

/// What the first message says about the case.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub repository: String,
    pub branch: String,
    /// The commit of the checkout.
    pub base: String,
    /// The commit of the build that had the bug.
    pub revision: String,
    pub is_crash: bool,
    pub pictures: usize,
    pub has_wishes: bool,
    /// Nobody reads the chat.
    pub alone: bool,
    pub known: String,
    /// The number of the attempt, which names the folder for the results.
    pub attempt: u32,
}

pub fn out_folder(attempt: u32) -> String {
    format!("out-{attempt}")
}

pub fn triage_prompt(facts: &Facts) -> String {
    let Facts { repository, branch, base, .. } = facts;
    let out = out_folder(facts.attempt);
    let what = if facts.is_crash { "a crash" } else { "a bug that a user reported" };
    let mut text = format!(
        "Find the cause of {what} in TPUI. Read `skills/tpui-bug-triage/SKILL.md` first and follow it.\n\n\
         - `report.md` has the evidence. Personal data and secrets were taken out of it.\n"
    );
    if facts.pictures > 0 {
        text.push_str("- `pictures/` has the pictures of the user. They are private, so describe only what the bug needs.\n");
    }
    if facts.has_wishes {
        text.push_str("- `instructions.md` has the wishes of the user for all bug reports.\n");
    }
    text.push_str(&format!("- `source/` is a checkout of {repository} at the newest `{branch}`, commit {base}.\n"));
    let revision = facts.revision.trim_end_matches("-dirty");
    text.push_str(&if super::github::is_commit(revision) {
        let changed = if revision == facts.revision { "" } else { ", with changes that were not committed" };
        format!("- The build with the bug was made from commit {revision}{changed}.\n")
    } else {
        "- The commit of the build with the bug is not known. The report has its version and build time.\n".to_owned()
    });
    text.push_str(&format!("- GitHub: {}\n", facts.known));
    text.push_str(&format!("- Write the results to `{out}/triage.json` and `{out}/issue.md`.\n"));
    text.push_str(if facts.alone {
        "- Nobody reads this chat, so do not ask questions. If the evidence is not enough, say so in the results.\n"
    } else if facts.is_crash {
        "- The user can read along. Ask only if the answer changes the diagnosis.\n"
    } else {
        "- The user is in this chat. Ask what you need to know, one question at a time.\n"
    });
    text
}

pub fn fix_prompt(diagnosis: u32, attempt: u32, alone: bool, wish: &str) -> String {
    let (from, out) = (out_folder(diagnosis), out_folder(attempt));
    let mut text = format!(
        "Now fix it. Read `skills/tpui-bug-fix/SKILL.md` first and follow it.\n\n\
         - The diagnosis is in `{from}/triage.json` and `{from}/issue.md`.\n\
         - Make the change in `source/` and leave it uncommitted. The app commits and publishes it.\n\
         - Write the results to `{out}/fix.json` and `{out}/pull-request.md`.\n"
    );
    if alone {
        text.push_str("- Nobody reads this chat, so do not ask questions.\n");
    }
    add_wish(&mut text, wish);
    text
}

pub fn follow_up_prompt(what: FollowUp, attempt: u32, wish: &str) -> String {
    let out = out_folder(attempt);
    let what = match what {
        FollowUp::Checks => "Checks of the pull request failed. `follow-up.md` has the ends of their logs.",
        FollowUp::Review => "Maintainers commented on the pull request. `follow-up.md` has what they wrote.",
        FollowUp::Wish => "The user wants something changed before the pull request goes on.",
    };
    let mut text = format!(
        "{what} Go through it as the section “Follow-up” of `skills/tpui-bug-fix/SKILL.md` says.\n\n\
         - `source/` still has the change. Add to it and leave it uncommitted.\n\
         - Write the results to `{out}/fix.json` and `{out}/pull-request.md`.\n"
    );
    add_wish(&mut text, wish);
    text
}

fn add_wish(text: &mut String, wish: &str) {
    if !wish.trim().is_empty() {
        text.push_str(&format!("\nThe user adds:\n\n{}\n", wish.trim()));
    }
}

pub fn reminder(error: &str) -> String {
    format!(
        "Your turn ended, but the results cannot be used: {error}. Finish the steps of the skill and write the files. \
         If you cannot get further, write them with what you know and say so."
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowUp {
    Checks,
    Review,
    Wish,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("tpui-bug-{}", crate::browser::new_uuid_v4()));
        std::fs::create_dir_all(&folder).expect("a folder");
        for (name, text) in files {
            std::fs::write(folder.join(name), text).expect("a file");
        }
        folder
    }

    /// The JSON example in the text of a skill.
    fn example(skill: &str) -> &str {
        skill.split("```json\n").nth(1).and_then(|rest| rest.split("```").next()).expect("an example")
    }

    #[test]
    fn the_examples_in_the_skills_can_be_read() {
        let triage = folder(&[("triage.json", example(super::super::TRIAGE_SKILL)), ("issue.md", "text")]);
        let (triage, _) = read_triage(&triage).expect("a diagnosis");
        assert_eq!((triage.verdict, triage.confidence, triage.fixable), (Verdict::Bug, Confidence::High, true));
        let fix = folder(&[("fix.json", example(super::super::FIX_SKILL)), ("pull-request.md", "text")]);
        let (fix, _) = read_fix(&fix).expect("a fix");
        assert_eq!((fix.fixed, fix.doubt()), (true, None));
    }

    #[test]
    fn the_skills_name_every_verdict() {
        for verdict in ["bug", "already_fixed", "duplicate", "outside", "no_bug", "unclear"] {
            assert!(super::super::TRIAGE_SKILL.contains(&format!("`{verdict}`")), "{verdict}");
            assert!(serde_json::from_str::<Verdict>(&format!("\"{verdict}\"")).is_ok());
        }
    }

    #[test]
    fn results_with_mistakes_are_refused() {
        let good = r#"{"verdict":"bug","confidence":"low","title":"a  b\nc","cause":"d"}"#;
        assert_eq!(read_triage(&folder(&[])), Err("triage.json is missing".into()));
        assert_eq!(read_triage(&folder(&[("triage.json", good)])), Err("issue.md is missing".into()));
        assert_eq!(read_triage(&folder(&[("triage.json", good), ("issue.md", " ")])), Err("issue.md is empty".into()));
        assert_eq!(read_triage(&folder(&[("triage.json", good), ("issue.md", "x")])).expect("a diagnosis").0.title, "a b c");
        let no_bug = good.replace("bug", "outside");
        assert!(read_triage(&folder(&[("triage.json", &no_bug)])).is_ok());
        for bad in ["", "[]", r#"{"verdict":"maybe","confidence":"low","title":"a","cause":"d"}"#, r#"{"verdict":"bug"}"#] {
            assert!(read_triage(&folder(&[("triage.json", bad), ("issue.md", "x")])).is_err(), "{bad}");
        }
        let long = "x".repeat(MOST_BODY + 1);
        assert_eq!(read_triage(&folder(&[("triage.json", good), ("issue.md", &long)])), Err("issue.md is longer than 58 KB".into()));
        assert!(!read_fix(&folder(&[("fix.json", r#"{"fixed":false,"summary":"no"}"#)])).expect("an answer").0.fixed);
        assert!(read_fix(&folder(&[("fix.json", r#"{"fixed":true,"summary":"","title":"t"}"#)])).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let real = folder(&[("triage.json", "{}")]);
        let linked = folder(&[]);
        std::os::unix::fs::symlink(real.join("triage.json"), linked.join("triage.json")).expect("a link");
        assert_eq!(read_triage(&linked), Err("triage.json is missing".into()));
        std::os::unix::fs::symlink(&real, linked.join("out")).expect("a link");
        assert_eq!(read_triage(&linked.join("out")), Err("triage.json is missing".into()));
    }

    #[test]
    fn a_fix_without_proof_needs_a_look() {
        let check = |passed| Check { command: "cargo test".into(), passed, note: String::new() };
        let good = Fix { fixed: true, failed_before: true, checks: vec![check(true)], ..Fix::default() };
        assert_eq!(good.doubt(), None);
        assert!(Fix { failed_before: false, ..good.clone() }.doubt().is_some());
        assert!(Fix { diagnosis_changed: true, ..good.clone() }.doubt().is_some());
        assert!(Fix { checks: vec![check(true), check(false)], ..good.clone() }.doubt().is_some());
        assert!(Fix { checks: Vec::new(), ..good }.doubt().is_some());
    }

    #[test]
    fn the_first_message_names_what_is_there() {
        let facts = Facts { repository: "o/n".into(), branch: "main".into(), base: "b".repeat(40), attempt: 2, ..Facts::default() };
        let text = triage_prompt(&facts);
        for part in ["`skills/tpui-bug-triage/SKILL.md`", "`out-2/triage.json`", "o/n at the newest `main`", "is not known"] {
            assert!(text.contains(part), "{part} in {text}");
        }
        assert!(!text.contains("pictures/") && !text.contains("instructions.md"));
        let all = Facts { pictures: 1, has_wishes: true, alone: true, revision: "a".repeat(40), ..facts };
        let text = triage_prompt(&all);
        for part in ["`pictures/`", "`instructions.md`", "do not ask questions", &format!("commit {}", "a".repeat(40))] {
            assert!(text.contains(part), "{part} in {text}");
        }
    }
}
