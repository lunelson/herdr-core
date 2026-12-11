//! Status facts from OSC 7501, kept per terminal exactly as reported.
//! A report replaces its record; `clear` removes a record and its children.
//! The turn goes up each time the root record leaves `working`, for any reason.

use crate::terminals::Terminal;
use ghostty_vt::StatusReport;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MAX_RECORDS: usize = 256;

/// One 7501 record. Words are the program's own; nothing is translated.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Status {
    /// idle, working, done, blocked or error.
    pub state: String,
    /// permission, question or auth (blocked only, when the program said).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// 0..100 (working or blocked, when the program said).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<u8>,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub app: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub msg: String,
}

impl Status {
    fn from(r: &StatusReport) -> Status {
        Status {
            state: r.state.into(),
            kind: r.kind.map(Into::into),
            progress: r.progress,
            app: r.app.clone(),
            title: r.title.clone(),
            msg: r.message.clone(),
        }
    }

    /// The report again as OSC 7501, for a new viewer's first paint.
    pub fn encode(&self, id: &str) -> String {
        let mut fields = vec![format!("state={}", self.state)];
        let mut push = |key: &str, value: &str| {
            if !value.is_empty() {
                fields.push(format!("{key}={value}"));
            }
        };
        push("id", id);
        push("kind", self.kind.as_deref().unwrap_or(""));
        push("progress", &self.progress.map(|p| p.to_string()).unwrap_or_default());
        push("app", &self.app);
        push("title", &base64(self.title.as_bytes()));
        push("msg", &base64(self.msg.as_bytes()));
        format!("\x1b]7501;{}\x1b\\", fields.join(":"))
    }
}

/// What a report changed, for events and waiters.
#[derive(Default, Debug, PartialEq)]
pub struct Change {
    pub status: bool,
    /// A fresh root report, not a child record or an unchanged recovery replay.
    pub root_report: bool,
    pub turn_ended: bool,
    /// It just got stuck: blocked on the user or errored (wasn't that before).
    pub stuck: bool,
}

/// The terminal's active status record: the root record if present, otherwise a
/// blocked child record (e.g. a startup trust dialog before the main session reports).
pub fn active(t: &Terminal) -> Option<&Status> {
    t.status.as_ref().or_else(|| t.records.values().find(|s| s.state == "blocked"))
}

/// Effective status word from a terminal: root if present, else `"blocked"` if any
/// child record is blocked, else `None`.
pub fn state(t: &Terminal) -> Option<&str> {
    active(t).map(|s| s.state.as_str())
}

/// Effective status word from a `status` event's `data` payload.
pub fn event_state(data: &serde_json::Value) -> Option<&str> {
    data["status"]["state"]
        .as_str()
        .or_else(|| data["records"].as_object()?.values().find_map(|s| s["state"].as_str().filter(|w| *w == "blocked")))
}

fn working(t: &Terminal) -> bool {
    t.status.as_ref().is_some_and(|s| s.state == "working")
}

fn end_turn(t: &mut Terminal, was_working: bool) -> bool {
    let ended = was_working && !working(t);
    if ended {
        t.turn += 1;
    }
    ended
}

fn stuck(t: &Terminal) -> Option<&str> {
    state(t).filter(|w| *w == "blocked" || *w == "error")
}

fn word(t: &Terminal) -> Option<String> {
    state(t).map(String::from)
}

fn stamp(t: &mut Terminal, was: Option<String>) {
    if word(t) != was {
        t.status_ms = Some(crate::runtime::now_ms());
    }
}

pub fn apply(t: &mut Terminal, r: &StatusReport) -> Change {
    let (was_working, was_word) = (working(t), word(t));
    let was = stuck(t).map(String::from);
    t.reported = true;
    if r.state == "clear" {
        if r.id.is_empty() {
            t.status = None;
            t.records.clear();
        } else {
            let child = format!("{}/", r.id);
            t.records.retain(|id, _| *id != r.id && !id.starts_with(&child));
        }
        forget_untracked(t);
    } else if r.id.is_empty() {
        t.status = Some(Status::from(r));
    } else {
        // Over the limit, the record updated longest ago goes; records saved
        // before updates were tracked count as oldest.
        if !t.records.contains_key(&r.id) && t.records.len() >= MAX_RECORDS - 1 {
            let updated = |id: &String| t.record_updates.get(id).copied().unwrap_or(0);
            let oldest = t.records.keys().min_by_key(|id| updated(id)).cloned().expect("non-empty");
            t.records.remove(&oldest);
            forget_untracked(t);
        }
        let next = t.record_updates.values().max().map_or(1, |n| n + 1);
        t.record_updates.insert(r.id.clone(), next);
        t.records.insert(r.id.clone(), Status::from(r));
    }
    stamp(t, was_word);
    Change {
        status: true,
        root_report: r.id.is_empty(),
        turn_ended: end_turn(t, was_working),
        stuck: stuck(t).is_some() && stuck(t) != was.as_deref(),
    }
}

/// The program ended: its status facts reset.
pub fn reset(t: &mut Terminal) -> Change {
    let (was_working, was_word) = (working(t), word(t));
    let had = t.status.is_some() || !t.records.is_empty();
    t.status = None;
    t.records.clear();
    t.record_updates.clear();
    stamp(t, was_word);
    Change { status: had, turn_ended: end_turn(t, was_working), ..Default::default() }
}

fn forget_untracked(t: &mut Terminal) {
    let records = &t.records;
    t.record_updates.retain(|id, _| records.contains_key(id));
}

/// The error the program is reporting as it ends, for its exit note: the
/// root record's first line, without control characters (the note is typed in).
pub fn exit_error(t: &Terminal) -> Option<String> {
    let s = t.status.as_ref().filter(|s| s.state == "error")?;
    let line: String = s.msg.lines().next()?.chars().filter(|c| !c.is_control()).collect();
    let line = line.trim_end_matches('.');
    (!line.trim().is_empty()).then(|| line.chars().take(200).collect())
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { TABLE[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminals::{NewTerminal, Registry};

    fn terminal() -> Terminal {
        let mut r = Registry::default();
        let new = NewTerminal { argv: vec!["x".into()], cwd: "/".into(), ..Default::default() };
        let id = r.create(new, 0).unwrap();
        r.terminals.remove(&id).unwrap()
    }

    fn report(state: &'static str, id: &str) -> StatusReport {
        StatusReport {
            state,
            kind: None,
            progress: None,
            id: id.into(),
            app: String::new(),
            title: String::new(),
            message: String::new(),
        }
    }

    #[test]
    fn the_turn_counts_every_way_of_leaving_working() {
        let mut t = terminal();
        assert!(!apply(&mut t, &report("idle", "")).turn_ended);
        apply(&mut t, &report("working", ""));
        assert!(apply(&mut t, &report("done", "")).turn_ended); // finished
        apply(&mut t, &report("working", ""));
        assert!(apply(&mut t, &report("idle", "")).turn_ended); // interrupted
        apply(&mut t, &report("working", ""));
        assert!(apply(&mut t, &report("blocked", "")).turn_ended); // asks permission
        apply(&mut t, &report("working", ""));
        assert!(apply(&mut t, &report("clear", "")).turn_ended); // cleared
        apply(&mut t, &report("working", ""));
        assert!(!apply(&mut t, &report("working", "sub")).turn_ended, "child records don't count");
        assert!(reset(&mut t).turn_ended); // exited
        assert_eq!(t.turn, 5);
        assert!(t.status.is_none() && t.reported);
    }

    #[test]
    fn the_status_time_moves_only_when_the_word_changes() {
        let mut t = terminal();
        assert_eq!(t.status_ms, None, "never said anything");
        apply(&mut t, &report("working", ""));
        let since = t.status_ms.expect("its first word");
        t.status_ms = Some(1);
        apply(&mut t, &report("working", ""));
        apply(&mut t, &report("done", "sub"));
        assert_eq!(t.status_ms, Some(1), "the same word again, or a child record");
        apply(&mut t, &report("done", ""));
        assert!(t.status_ms >= Some(since));
        t.status_ms = Some(1);
        reset(&mut t);
        assert!(t.status_ms > Some(1), "exiting clears the word");
    }

    #[test]
    fn getting_stuck_is_news_even_outside_a_turn() {
        let mut t = terminal();
        apply(&mut t, &report("idle", ""));
        assert!(apply(&mut t, &report("error", "")).stuck, "e.g. it failed while starting");
        assert!(!apply(&mut t, &report("error", "")).stuck, "once");
        assert!(apply(&mut t, &report("blocked", "")).stuck);
        assert!(!apply(&mut t, &report("idle", "")).stuck);
    }

    #[test]
    fn clear_removes_a_record_and_its_children() {
        let mut t = terminal();
        for id in ["build", "build/test", "buildx", "deploy"] {
            apply(&mut t, &report("working", id));
        }
        apply(&mut t, &report("clear", "build"));
        assert_eq!(t.records.keys().collect::<Vec<_>>(), ["buildx", "deploy"]);
    }

    #[test]
    fn over_the_limit_the_child_record_updated_longest_ago_goes() {
        let mut t = terminal();
        // First in, but last alphabetically: the old first-key rule would keep it.
        apply(&mut t, &report("working", "zzz"));
        for i in 0..MAX_RECORDS - 2 {
            apply(&mut t, &report("working", &format!("c{i:03}")));
        }
        assert_eq!(t.records.len(), MAX_RECORDS - 1);
        apply(&mut t, &report("working", "new"));
        assert!(!t.records.contains_key("zzz") && t.records.contains_key("c000"), "least recently updated");
        apply(&mut t, &report("done", "c000")); // an update refreshes it
        apply(&mut t, &report("working", "newer"));
        assert!(t.records.contains_key("c000") && !t.records.contains_key("c001"));
        assert_eq!(t.records.len(), MAX_RECORDS - 1);
        assert!(t.records.keys().eq(t.record_updates.keys()), "tracked exactly");
    }

    #[test]
    fn records_from_before_update_tracking_go_first_and_tracking_follows_clears() {
        let mut t = terminal();
        for i in 0..MAX_RECORDS - 1 {
            t.records.insert(format!("old{i:03}"), Status::from(&report("working", "")));
        }
        apply(&mut t, &report("working", "a"));
        apply(&mut t, &report("working", "b"));
        assert!(t.records.contains_key("a") && t.records.contains_key("b") && t.records.len() == MAX_RECORDS - 1);
        assert!(!t.records.contains_key("old000") && !t.records.contains_key("old001"));
        let tracked = |t: &Terminal| t.record_updates.keys().cloned().collect::<Vec<_>>();
        apply(&mut t, &report("working", "a/x"));
        apply(&mut t, &report("clear", "a"));
        assert_eq!(tracked(&t), ["b"]);
        apply(&mut t, &report("clear", ""));
        assert!(t.records.is_empty() && t.record_updates.is_empty());
        apply(&mut t, &report("working", "c"));
        reset(&mut t);
        assert!(t.records.is_empty() && t.record_updates.is_empty());
    }

    #[test]
    fn the_exit_error_is_the_live_root_errors_first_line_only() {
        let mut t = terminal();
        let error = |msg: &str| StatusReport { message: msg.into(), ..report("error", "") };
        assert_eq!(exit_error(&t), None, "never said");
        apply(&mut t, &error("rate limited.\n\x1b[31mmore"));
        assert_eq!(exit_error(&t).as_deref(), Some("rate limited"));
        apply(&mut t, &error("bad\x1b]0;x\x07 thing\r"));
        assert_eq!(exit_error(&t).as_deref(), Some("bad]0;x thing"), "no control characters");
        apply(&mut t, &error(&"x".repeat(500)));
        assert_eq!(exit_error(&t).map(|m| m.chars().count()), Some(200));
        apply(&mut t, &error(""));
        assert_eq!(exit_error(&t), None, "nothing to say");
        apply(&mut t, &error("boom"));
        apply(&mut t, &report("done", ""));
        assert_eq!(exit_error(&t), None, "an old error");
        apply(&mut t, &error("boom"));
        apply(&mut t, &report("clear", ""));
        assert_eq!(exit_error(&t), None, "cleared");
        apply(&mut t, &StatusReport { message: "child".into(), ..report("error", "sub") });
        assert_eq!(exit_error(&t), None, "a child record's error");
    }

    #[test]
    fn reports_encode_back_to_what_the_parser_reads() {
        let mut screen = ghostty_vt::Terminal::new(80, 24, 1 << 20);
        let sent = StatusReport {
            state: "blocked",
            kind: Some("permission"),
            progress: Some(40),
            id: "a/b".into(),
            app: "claude-code".into(),
            title: "Run tests".into(),
            message: "Apply these changes?".into(),
        };
        screen.write(Status::from(&sent).encode("a/b").as_bytes());
        assert_eq!(screen.take_status_reports(), vec![sent]);
        assert_eq!(base64(b"Apply?"), "QXBwbHk/");
        assert_eq!(base64(b"ab"), "YWI=");
    }

    #[test]
    fn a_blocked_child_counts_only_when_root_is_absent() {
        let mut t = terminal();
        let mut trust = report("blocked", "startup/trust");
        trust.kind = Some("permission");

        let c = apply(&mut t, &trust);
        assert!(c.stuck && !c.root_report && !c.turn_ended);
        assert_eq!(state(&t), Some("blocked"));
        assert_eq!(active(&t).and_then(|s| s.kind.as_deref()), Some("permission"));
        assert!(!apply(&mut t, &trust).stuck, "stuck fires once");

        // A child error never makes a rootless terminal stuck.
        let mut t2 = terminal();
        assert!(!apply(&mut t2, &report("error", "sub")).stuck);
        assert_eq!(state(&t2), None);

        // Once root reports, root wins over child records and child changes never end turns.
        apply(&mut t, &report("working", ""));
        assert_eq!(state(&t), Some("working"));
        let c = apply(&mut t, &report("blocked", "sub"));
        assert!(!c.stuck && !c.turn_ended);
        assert_eq!(state(&t), Some("working"));
        assert_eq!(t.turn, 0);

        assert_eq!(
            event_state(&serde_json::json!({"status": null, "records": {"startup/trust": {"state": "blocked"}}})),
            Some("blocked")
        );
        assert_eq!(
            event_state(&serde_json::json!({"status": {"state": "working"}, "records": {"sub": {"state": "blocked"}}})),
            Some("working")
        );
    }
}
