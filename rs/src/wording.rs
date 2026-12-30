//! What Hammer writes into an SMS itself. The text of an alert is the caller's; Hammer only puts its name in front.
//!
//! The fixed words use the alphabet of an SMS (GSM 7-bit), so that they do not shorten what fits into one. Names and
//! reasons come from callers and may hold anything.

use crate::{alerts::NoticeKind, state::Caller};

/// What Hammer composes itself is at most so long: two parts of an SMS in its alphabet.
const MAX_SMS: usize = 300;
const MAX_WHO: usize = 40;
const MAX_REASON: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    German,
}

/// How this Hammer speaks in an SMS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wording {
    /// What the Hammer is called, so that people know which tenant a message is about.
    pub name: String,
    pub language: Language,
}

fn count(text: &str) -> usize {
    text.chars().count()
}

/// The text with three dots in place of what does not fit.
fn cut(text: &str, most: usize) -> String {
    if count(text) <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().take(most.saturating_sub(3)).collect();
    format!("{kept}...")
}

/// As many of the names as fit, and how many more there are. The first one is always named.
fn listed(names: &[&str], room: usize) -> String {
    let mut text = String::new();
    let mut shown = 0;
    for name in names {
        let rest = names.len() - shown - 1;
        let more = if rest > 0 {
            format!(", +{rest}")
        } else {
            String::new()
        };
        let separator = if shown > 0 { ", " } else { "" };
        let fits = count(&text) + count(separator) + count(name) + count(&more) <= room;
        if shown > 0 && !fits {
            break;
        }
        text.push_str(separator);
        text.push_str(name);
        shown += 1;
    }
    if shown < names.len() {
        text.push_str(&format!(", +{}", names.len() - shown));
    }
    text
}

impl Wording {
    /// One text of the two.
    const fn say<'a>(&self, english: &'a str, german: &'a str) -> &'a str {
        match self.language {
            Language::English => english,
            Language::German => german,
        }
    }

    /// `{name}: {head}{names}{tail}`, with as many names as fit.
    fn compose(&self, head: &str, names: &[&str], tail: &str) -> String {
        let head = format!("{}: {head}", self.name);
        let room = MAX_SMS.saturating_sub(count(&head) + count(tail));
        cut(&format!("{head}{}{tail}", listed(names, room)), MAX_SMS)
    }

    /// A call to stop or to start was accepted for these resources.
    fn order(&self, verb: &str, caller: &Caller, names: &[&str], reason: &str) -> String {
        let who = cut(&caller.name, MAX_WHO);
        let count = names.len();
        let head = match self.language {
            Language::English => format!("{verb} ordered by {who} for {count}: "),
            Language::German => format!("{verb} angeordnet von {who} für {count}: "),
        };
        let reason = cut(reason, MAX_REASON);
        let tail = format!(". {}: {reason}", self.say("Reason", "Grund"));
        self.compose(&head, names, &tail)
    }

    pub fn stop(&self, caller: &Caller, names: &[&str], reason: &str) -> String {
        self.order(self.say("STOP", "STOPP"), caller, names, reason)
    }

    pub fn start(&self, caller: &Caller, names: &[&str], reason: &str) -> String {
        self.order("START", caller, names, reason)
    }

    /// The text of an alert as it is sent: the caller wrote it, and nothing of it is left out.
    pub fn alert(&self, text: &str) -> String {
        format!("{}: {text}", self.name)
    }

    pub fn alert_ended(&self, key: &str, caller: &Caller, reason: &str) -> String {
        let who = cut(&caller.name, MAX_WHO);
        let text = match self.language {
            Language::English => format!("Alert {key} ended by {who}: {reason}"),
            Language::German => format!("Alarm {key} beendet von {who}: {reason}"),
        };
        cut(&format!("{}: {text}", self.name), MAX_SMS)
    }

    /// What Hammer noticed itself about these resources. Only the three kinds of trouble have words here.
    pub fn trouble(&self, kind: NoticeKind, names: &[&str]) -> String {
        let head = match kind {
            NoticeKind::Stuck => self.say(
                "STUCK, does not stop or start: ",
                "HÄNGT, stoppt oder startet nicht: ",
            ),
            NoticeKind::Unseen => self.say(
                "NOT STOPPED AGAIN, nobody could see whether it runs: ",
                "NICHT ERNEUT GESTOPPT, niemand sah, ob es läuft: ",
            ),
            _ => self.say(
                "RUNS AGAIN, somebody started what Hammer stopped: ",
                "LÄUFT WIEDER, jemand hat Gestopptes gestartet: ",
            ),
        };
        self.compose(head, names, "")
    }

    pub fn test(&self) -> String {
        let text = self.say(
            "Test. The alerts of this Hammer reach this number.",
            "Test. Die Alarme dieses Hammers erreichen diese Nummer.",
        );
        format!("{}: {text}", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::person;

    fn wording(language: Language) -> Wording {
        Wording {
            name: "North".into(),
            language,
        }
    }

    #[test]
    fn a_stop_says_who_what_and_why() {
        let english = wording(Language::English);
        let names = ["shop", "worker"];
        assert_eq!(
            english.stop(&person(), &names, "attack"),
            "North: STOP ordered by Ada for 2: shop, worker. Reason: attack"
        );
        assert_eq!(
            english.start(&person(), &names[..1], "over"),
            "North: START ordered by Ada for 1: shop. Reason: over"
        );
        let german = wording(Language::German);
        assert_eq!(
            german.stop(&person(), &names, "Angriff"),
            "North: STOPP angeordnet von Ada für 2: shop, worker. Grund: Angriff"
        );
    }

    #[test]
    fn what_does_not_fit_is_counted_instead_of_named() {
        let english = wording(Language::English);
        let many: Vec<String> = (0..80)
            .map(|number| format!("application-{number:02}"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let reason = "r".repeat(200);
        let text = english.stop(&person(), &many, &reason);
        assert!(count(&text) <= MAX_SMS, "{text}");
        assert!(
            text.starts_with("North: STOP ordered by Ada for 80: application-00, application-01")
        );
        // every one that is not named is counted, and the reason is cut
        let named = text.matches("application-").count();
        assert!(
            text.contains(&format!(", +{}. Reason: rrr", 80 - named)),
            "{text}"
        );
        assert!(text.ends_with("r..."));
        // one name is named however long everything else is
        let long = "n".repeat(250);
        assert!(
            english
                .stop(&person(), &[long.as_str()], &reason)
                .contains("nnn")
        );
    }

    #[test]
    fn an_alert_is_sent_as_it_was_written() {
        let german = wording(Language::German);
        let text = "x".repeat(300);
        assert_eq!(german.alert(&text), format!("North: {text}"));
        assert_eq!(
            german.alert_ended("A-7", &person(), "gehalten"),
            "North: Alarm A-7 beendet von Ada: gehalten"
        );
        assert_eq!(
            wording(Language::English).alert_ended("A-7", &person(), "held"),
            "North: Alert A-7 ended by Ada: held"
        );
    }

    #[test]
    fn trouble_names_what_it_is_about() {
        let english = wording(Language::English);
        assert_eq!(
            english.trouble(NoticeKind::Stuck, &["shop"]),
            "North: STUCK, does not stop or start: shop"
        );
        assert!(
            english
                .trouble(NoticeKind::Unseen, &["shop"])
                .contains("NOT STOPPED AGAIN")
        );
        assert!(
            english
                .trouble(NoticeKind::RunsAgain, &["shop"])
                .contains("RUNS AGAIN")
        );
        let german = wording(Language::German);
        assert!(
            german
                .trouble(NoticeKind::RunsAgain, &["shop"])
                .contains("LÄUFT WIEDER")
        );
        assert!(german.test().starts_with("North: Test."));
    }
}
