//! When the automation rules fire (AutomationEngine.ts + the AI widget's burn maths), shared by both Lucent apps: the
//! fired-alert memory, the AI burn rate and its projections, the pre-meeting pause and renewal windows of the calendar
//! feed, and revenue milestones. What an alert looks like (toast text, locale) stays with the app that shows it.

use std::collections::HashMap;

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use serde_json::Value;

use crate::storage::settings::{Automations, PreMeetingRule, RenewalRule};

/// `kv` keys: alerts already shown, AI burn samples, the last 30-day revenue per provider.
pub const KV_FIRED: &str = "toast_fired";

/// Fired keys are forgotten after 45 days (`pruneFired`).
const KEEP_MS: i64 = 45 * 86_400_000;
const MINUTE: i64 = 60_000;

/// Alerts already shown, key -> Unix ms: every alert fires once, across restarts.
#[derive(Default, Debug)]
pub struct Fired {
    map: HashMap<String, i64>,
    dirty: bool,
}

impl Fired {
    pub fn load(json: Option<&str>, now_ms: i64) -> Fired {
        let mut map: HashMap<String, i64> = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
        map.retain(|_, t| now_ms - *t < KEEP_MS);
        Fired { map, dirty: false }
    }

    /// True the first time `key` is seen.
    pub fn once(&mut self, key: &str, now_ms: i64) -> bool {
        if self.map.contains_key(key) {
            return false;
        }
        self.map.insert(key.to_string(), now_ms);
        self.dirty = true;
        true
    }

    /// Settings › Automations « Reset fired history ».
    pub fn clear(&mut self) {
        self.map.clear();
        self.dirty = true;
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The JSON to save, once something changed.
    pub fn take_save(&mut self) -> Option<String> {
        std::mem::take(&mut self.dirty).then(|| serde_json::to_string(&self.map).unwrap_or_default())
    }
}

/// An RFC 3339 instant as Unix ms.
pub fn ms(rfc3339: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(rfc3339).ok().map(|d| d.timestamp_millis())
}

// ------------------------------------------------------------------------------------------------ calendar

/// A coming calendar event (the feed's `CalendarEvent`), as the rules read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Upcoming {
    pub uid: String,
    pub title: String,
    pub start: DateTime<Local>,
    pub all_day: bool,
    pub url: Option<String>,
    pub recurring: bool,
}

/// The events of the calendar provider's data (`{ events: [...] }`) that start after `now`.
pub fn upcoming(data: &Value, now: DateTime<Local>) -> Vec<Upcoming> {
    let s = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    data.get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let raw = s(e, "start");
            // All-day events may come as a bare date: local midnight.
            let start = DateTime::parse_from_rfc3339(&raw)
                .map(|d| d.with_timezone(&Local))
                .ok()
                .or_else(|| NaiveDate::parse_from_str(&raw, "%Y-%m-%d").ok().and_then(|d| Local.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest()))?;
            (start > now).then(|| Upcoming {
                uid: s(e, "uid"),
                title: s(e, "title"),
                start,
                all_day: e.get("allDay").and_then(Value::as_bool).unwrap_or(false),
                url: e.get("url").and_then(Value::as_str).filter(|u| !u.is_empty()).map(String::from),
                recurring: e.get("recurring").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

fn until_ms(e: &Upcoming, now: DateTime<Local>) -> i64 {
    (e.start - now).num_milliseconds()
}

/// Rule 1: timed events starting within the rule's minutes while music plays (`onCalendarTick`).
pub fn meeting_due<'a>(events: &'a [Upcoming], rule: &PreMeetingRule, playing: bool, now: DateTime<Local>) -> Vec<&'a Upcoming> {
    if !rule.enabled || !playing {
        return Vec::new();
    }
    let window = rule.minutes as i64 * MINUTE;
    events.iter().filter(|e| !e.all_day && (1..=window).contains(&until_ms(e, now))).collect()
}

/// Rule 4: events whose title holds a renewal keyword, starting within the rule's hours.
pub fn renewal_due<'a>(events: &'a [Upcoming], rule: &RenewalRule, now: DateTime<Local>) -> Vec<&'a Upcoming> {
    if !rule.enabled {
        return Vec::new();
    }
    let keywords: Vec<String> = rule.keywords.iter().map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
    let window = (rule.hours * 60.0) as i64 * MINUTE;
    events
        .iter()
        .filter(|e| {
            let title = e.title.to_lowercase();
            (1..=window).contains(&until_ms(e, now)) && keywords.iter().any(|k| title.contains(k.as_str()))
        })
        .collect()
}

/// The next moment an event enters a rule's window (the meeting one only matters with music playing, but its window
/// opens whatever plays): a wake-up instead of a per-minute tick.
pub fn next_check(events: &[Upcoming], rules: &Automations, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let lead = |e: &Upcoming| {
        let mut v = Vec::new();
        if rules.pre_meeting_pause.enabled && !e.all_day {
            v.push(e.start - chrono::Duration::minutes(rules.pre_meeting_pause.minutes as i64));
        }
        if rules.renewal_reminder.enabled {
            v.push(e.start - chrono::Duration::minutes((rules.renewal_reminder.hours * 60.0) as i64));
        }
        v
    };
    events.iter().flat_map(lead).filter(|t| *t > now).min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;


    #[test]
    fn fired_keys_fire_once_survive_a_restart_and_expire() {
        let mut f = Fired::default();
        assert!(f.once("a", 1000) && !f.once("a", 2000));
        let saved = f.take_save().unwrap();
        assert!(f.take_save().is_none(), "nothing new to save");
        assert!(!Fired::load(Some(&saved), 5000).once("a", 5000));
        assert!(Fired::load(Some(&saved), 1000 + KEEP_MS + 1).is_empty());
        f.clear();
        assert!(f.once("a", 3000));
    }




    #[test]
    fn calendar_rules_open_their_windows_and_wake_on_time() {
        let now = Local.with_ymd_and_hms(2026, 12, 6, 10, 0, 0).unwrap();
        let at = |m: i64| (now + chrono::Duration::minutes(m)).to_rfc3339();
        let data = json!({ "events": [
            { "uid": "m", "title": "Standup", "start": at(2), "allDay": false },
            { "uid": "later", "title": "Review", "start": at(30), "allDay": false },
            { "uid": "netflix", "title": "Netflix renewal", "start": at(20 * 60), "allDay": false, "recurring": true },
            { "uid": "past", "title": "Gone", "start": at(-5), "allDay": false },
            { "uid": "day", "title": "Holiday", "start": "2026-12-07", "allDay": true },
        ]});
        let ev = upcoming(&data, now);
        assert_eq!(ev.len(), 4, "past events left out, bare dates read");
        let rules = Automations::default();
        let m: Vec<&str> = meeting_due(&ev, &rules.pre_meeting_pause, true, now).iter().map(|e| e.uid.as_str()).collect();
        assert_eq!(m, ["m"]);
        assert!(meeting_due(&ev, &rules.pre_meeting_pause, false, now).is_empty(), "nothing playing");
        let r: Vec<&str> = renewal_due(&ev, &rules.renewal_reminder, now).iter().map(|e| e.uid.as_str()).collect();
        assert_eq!(r, ["netflix"]);
        // Next: « Review » enters the 2-minute window at 10:28.
        assert_eq!(next_check(&ev, &rules, now), Some(now + chrono::Duration::minutes(28)));
    }

}
