//! What Hammer remembers: the bans and what it stopped. `bans` and `stops` hold the rules, `store` keeps the file.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{
    alerts::Alerts,
    bans::{Ban, PastBan},
    net::Source,
    stops::{PastStop, Stopped},
};

/// Goes up with every change of the format. An older version of Hammer then refuses the file instead of writing it
/// back without what it does not know. Since 2 a ban can name an IPv6 network; since 3 the file holds whom Hammer
/// tells by SMS and what it told them.
const VERSION: u32 = 3;
/// What a file is written as that holds nothing about SMS: a Hammer that tells nobody leaves the file as the version
/// before it wrote it, and that one can still take over.
const VERSION_WITHOUT_ALERTS: u32 = 2;
/// A file of this version or a later one can still be read: nothing it holds has changed its meaning since.
const OLDEST_VERSION: u32 = 1;
/// So many ended bans and so many ended shutdowns stay in the file, the latest ones.
pub const MAX_PAST: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallerKind {
    Person,
    Application,
}

/// Who did something, as the verified token says. No rule depends on the kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    /// The object ID of the account or of the application.
    pub id: String,
    pub name: String,
    pub kind: CallerKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    version: u32,
    #[serde(default)]
    pub bans: BTreeMap<Source, Ban>,
    /// Bans that ended or were taken back, the oldest first.
    #[serde(default)]
    pub past_bans: VecDeque<PastBan>,
    /// What Hammer stopped or is about to, by the ID of the resource in lower case.
    #[serde(default)]
    pub stopped: BTreeMap<String, Stopped>,
    /// What runs again or is gone, the oldest first.
    #[serde(default)]
    pub past_stops: VecDeque<PastStop>,
    /// Whom Hammer tells by SMS, the alerts, and what was told.
    #[serde(default, skip_serializing_if = "Alerts::is_untouched")]
    pub alerts: Alerts,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: VERSION_WITHOUT_ALERTS,
            bans: BTreeMap::new(),
            past_bans: VecDeque::new(),
            stopped: BTreeMap::new(),
            past_stops: VecDeque::new(),
            alerts: Alerts::default(),
        }
    }
}

impl State {
    /// Whether this version of Hammer can read the state.
    pub const fn is_known(&self) -> bool {
        OLDEST_VERSION <= self.version && self.version <= VERSION
    }

    /// The state as this version of Hammer writes it: as the oldest version that knows everything in it. An older
    /// version of Hammer cannot read it any more from then on.
    #[must_use]
    pub fn upgraded(mut self) -> Self {
        self.version = if self.alerts.is_untouched() {
            VERSION_WITHOUT_ALERTS
        } else {
            VERSION
        };
        self
    }
}

/// Adds to what is past and drops the oldest when there is too much.
pub fn keep<T>(past: &mut VecDeque<T>, entry: T) {
    past.push_back(entry);
    while past.len() > MAX_PAST {
        past.pop_front();
    }
}

/// Whether a character only steers how text is shown (the class "Format" of Unicode): marks that turn the
/// direction of writing, invisible joiners and tags. With them a text can look like another one.
const fn is_format(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{600}'..='\u{605}'
            | '\u{61c}'
            | '\u{6dd}'
            | '\u{70f}'
            | '\u{890}'..='\u{891}'
            | '\u{8e2}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{110bd}'
            | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
    )
}

/// A text of a caller on one line, without characters nobody sees, and of a bounded length: it ends up in tables,
/// logs and answers to agents.
pub fn one_line(text: &str, max: usize) -> Option<String> {
    let visible: String = text.chars().filter(|c| !is_format(*c)).collect();
    let words: Vec<&str> = visible
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let text = words.join(" ");
    (text.chars().count() <= max).then_some(text)
}

/// A text that was refused, as it is shown and logged: cleaned like every text of a caller, and cut, since what is
/// refused can be of any length.
pub fn refused_text(text: &str, max: usize) -> String {
    let cleaned = one_line(text, usize::MAX).unwrap_or_default();
    cleaned.chars().take(max).collect()
}

#[cfg(test)]
pub mod testing {
    use super::*;

    pub fn person() -> Caller {
        Caller {
            id: "p".into(),
            name: "Ada".into(),
            kind: CallerKind::Person,
        }
    }

    pub fn application() -> Caller {
        Caller {
            id: "a".into(),
            name: "Orchestrator".into(),
            kind: CallerKind::Application,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_past_has_a_limit() {
        let mut past = VecDeque::new();
        for number in 0..MAX_PAST + 5 {
            keep(&mut past, number);
        }
        assert_eq!(past.len(), MAX_PAST);
        assert_eq!(past.front(), Some(&5));
    }

    #[test]
    fn what_was_refused_is_cleaned_and_cut() {
        assert_eq!(refused_text("a\u{202e}b\r\nc\u{7}", 10), "ab c");
        assert_eq!(refused_text("abc def", 5), "abc d");
        assert_eq!(refused_text("\u{200b}", 5), "");
    }

    #[test]
    fn a_text_becomes_one_line() {
        assert_eq!(one_line("a\n b\u{7}c", 10).as_deref(), Some("a b c"));
        assert_eq!(one_line("  ", 10).as_deref(), Some(""));
        assert_eq!(one_line("abc", 2), None);
    }

    #[test]
    fn what_nobody_sees_is_left_out() {
        // the name reads "exe.cod" turned around, the reason hides a word, a tag says something to a model only
        assert_eq!(
            one_line("a\u{202e}doc.exe", 20).as_deref(),
            Some("adoc.exe")
        );
        assert_eq!(
            one_line("at\u{200b}tack\u{feff}", 20).as_deref(),
            Some("attack")
        );
        assert_eq!(one_line("ok\u{e0041}\u{e0042}", 20).as_deref(), Some("ok"));
        assert_eq!(one_line("\u{2066}\u{2069}", 20).as_deref(), Some(""));
        // letters with marks and other scripts stay
        assert_eq!(
            one_line("Zoë \u{645}\u{631}", 20).as_deref(),
            Some("Zoë \u{645}\u{631}")
        );
    }

    #[test]
    fn a_file_of_a_later_version_is_not_known() {
        let later: State = serde_json::from_str(r#"{"version": 4}"#).expect("a state");
        assert!(!later.is_known());
        assert!(State::default().is_known());
        let unknown: State = serde_json::from_str(r#"{"version": 0}"#).expect("a state");
        assert!(!unknown.is_known());
    }

    #[test]
    fn a_file_of_the_version_before_is_read_and_written_as_the_current_one() {
        let file = r#"{"version": 1, "bans": {"198.18.0.1": {
            "reason": "scans", "by": {"id": "p", "name": "Ada", "kind": "person"},
            "banned_at": "2026-01-01T00:00:00Z", "until": "2026-01-02T00:00:00Z"}}}"#;
        let before: State = serde_json::from_str(file).expect("a state");
        assert!(before.is_known());
        let mut state = before.upgraded();
        let written = serde_json::to_value(&state).expect("JSON");
        assert_eq!(written["bans"]["198.18.0.1"]["reason"], "scans");
        // A Hammer that tells nobody writes the file as the version before it did: nothing about SMS is in it, and
        // that version can take over again.
        assert_eq!(written["version"], 2);
        assert_eq!(written.get("alerts"), None);
        // with the first thing about SMS it is a file only this version reads
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let added =
            state
                .alerts
                .add_recipient("Somebody", "+447700900001", &testing::person(), now);
        assert!(added.is_ok());
        let written = serde_json::to_value(state.upgraded()).expect("JSON");
        assert_eq!(written["version"], 3);
        assert_eq!(
            written["alerts"]["recipients"]["1"]["number"],
            "+447700900001"
        );
    }
}
