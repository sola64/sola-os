//! The automations that end in a toast: prayer reminders and adhans, the pre-meeting music pause and renewal reminders. When a rule fires is `lucent_core::automations`; this module turns it into toasts in the UI language.
//! Every alert fires once: its key is kept in `kv.toast_fired` for 45 days, like the WebView's localStorage.

use chrono::{DateTime, Local};
use lucent_core::automations::{self as core, Fired};
use lucent_core::i18n::{Lang, bi, ui, ui_dyn, ui_fill};
use lucent_core::storage::db::Db;
use lucent_core::storage::settings::Settings;
use serde_json::Value;

use crate::toast::{Toast, ToastAction};
use crate::widgets::data::text;
use crate::widgets::{format, prayer};

pub struct Automations {
    fired: Fired,
    /// The song last seen playing (None until the first one).
    track: Option<String>,
}

/// What a calendar check asks for: toasts, a media pause, and when to look again.
#[derive(Default)]
pub struct CalendarOut {
    pub toasts: Vec<Toast>,
    pub pause: bool,
    pub next: Option<DateTime<Local>>,
}

impl Automations {
    pub fn load(db: &Db, now_ms: i64) -> Automations {
        Automations {
            fired: Fired::load(db.kv_get(core::KV_FIRED).as_deref(), now_ms),
            track: None,
        }
    }

    /// Another song plays (`v` = the `media:state` event). Not the one already playing when Lucent starts, nor the same
    /// one after a pause.
    pub fn track(&mut self, v: &Value, on: bool) -> Option<Toast> {
        let title = text(v, "title");
        if text(v, "status") != "Playing" || title.is_empty() || self.track.as_deref() == Some(title) {
            return None;
        }
        let first = self.track.replace(title.to_string()).is_none();
        (on && !first).then(|| Toast::new("track", "track", title, Some(text(v, "artist").to_string())).lasting(5_000))
    }

    /// The `kv` documents to save, once something changed.
    pub fn take_saves(&mut self) -> Vec<(&'static str, String)> {
        [(core::KV_FIRED, self.fired.take_save())]
            .into_iter()
            .filter_map(|(k, v)| Some((k, v?)))
            .collect()
    }

    /// Settings › Automations « Reset fired history ».
    pub fn reset_history(&mut self) {
        self.fired.clear();
    }

    /// Prayer alerts due now (`data` = the `prayer` provider's data), each with « is the adhan » (the chime rings for
    /// those), and when the next one is due.
    pub fn prayer(&mut self, data: &Value, settings: &Settings, lang: Lang, now: DateTime<Local>) -> (Vec<(Toast, bool)>, Option<DateTime<Local>>) {
        let prefs = &settings.prayer;
        let (due, next) = prayer::due(data, &prefs.alerts, prefs.reminder_minutes, now);
        let place = [text(data, "name"), text(data, "city")].into_iter().find(|s| !s.is_empty()).unwrap_or_default().to_string();
        let mut out = Vec::new();
        for d in due {
            if !self.fired.once(&d.once, now.timestamp_millis()) {
                continue;
            }
            let name = ui_dyn(lang, &format!("prayer.{}", d.key)).unwrap_or(d.key);
            let time = format::time(lang, &settings.time_format, &d.at);
            out.push(if d.pre {
                let title = ui_fill(lang, "prayer.toast.soon", &[("name", name), ("minutes", &prefs.reminder_minutes.to_string())]);
                let sub = ui_fill(lang, "prayer.toast.at", &[("time", &time), ("place", &place)]);
                (Toast::new(format!("prayer-pre-{}-{}", d.date, d.key), "prayer", title, Some(sub)).lasting(12_000), false)
            } else {
                let title = if d.key == "sunrise" { ui_fill(lang, "prayer.toast.sunrise", &[("time", &time)]) } else { ui_fill(lang, "prayer.toast.now", &[("name", name), ("time", &time)]) };
                (Toast::new(format!("prayer-{}-{}", d.date, d.key), "prayer", title, Some(place.clone())).lasting(20_000), true)
            });
        }
        (out, next)
    }

    /// Rules 1 and 4 on the calendar feed (`onCalendarTick`): the music pause before a meeting (only while something
    /// plays) and renewal reminders, plus when an event next enters a window.
    pub fn calendar(&mut self, data: &Value, settings: &Settings, lang: Lang, playing: bool, now: DateTime<Local>) -> CalendarOut {
        let rules = &settings.automations;
        let events = core::upcoming(data, now);
        let now_ms = now.timestamp_millis();
        let mut out = CalendarOut { next: core::next_check(&events, rules, now), ..CalendarOut::default() };
        for e in core::meeting_due(&events, &rules.pre_meeting_pause, playing, now) {
            if self.fired.once(&format!("meeting:{}", e.uid), now_ms) {
                out.pause = true;
                out.toasts.push(meeting_toast(lang, &settings.time_format, e, rules.pre_meeting_pause.minutes));
            }
        }
        for e in core::renewal_due(&events, &rules.renewal_reminder, now) {
            if self.fired.once(&format!("renewal:{}", e.uid), now_ms) {
                out.toasts.push(renewal_toast(lang, &settings.time_format, e, now));
            }
        }
        out
    }

}

fn open_or_calendar(url: Option<&String>) -> ToastAction {
    ToastAction::Open { target: url.cloned().unwrap_or_else(|| "calendar-app".into()) }
}

fn meeting_toast(lang: Lang, time_format: &str, e: &core::Upcoming, minutes: u32) -> Toast {
    Toast {
        action_label: Some(ui(lang, "toast.meeting.action").into()),
        action: Some(open_or_calendar(e.url.as_ref())),
        ..Toast::new(
            format!("meeting-{}", e.uid),
            "calendar",
            ui_fill(lang, "toast.meeting.title", &[("title", &e.title), ("minutes", &minutes.to_string())]),
            Some(ui_fill(lang, "toast.meeting.subtitle", &[("time", &format::time(lang, time_format, &e.start))])),
        )
        .lasting(12_000)
    }
}

/// Keep or cancel: « Garder » acknowledges (this occurrence never fires again), « Résilier » opens the subscription's
/// page from the event, else the calendar.
fn renewal_toast(lang: Lang, time_format: &str, e: &core::Upcoming, now: DateTime<Local>) -> Toast {
    let today = now.date_naive();
    let when = if e.all_day {
        format::start_time(lang, time_format, e.start.naive_local(), true, today)
    } else {
        ui_fill(lang, "toast.renewal.subtitle", &[("time", &format::time(lang, time_format, &e.start))])
    };
    let prompt = ui(lang, if e.recurring { "toast.renewal.promptRecurring" } else { "toast.renewal.prompt" });
    Toast {
        action_label: Some(ui(lang, "toast.renewal.keep").into()),
        action: Some(ToastAction::Dismiss),
        secondary_label: Some(ui(lang, "toast.renewal.cancel").into()),
        secondary_action: Some(open_or_calendar(e.url.as_ref())),
        ..Toast::new(
            format!("renewal-{}", e.uid),
            "renewal",
            ui_fill(lang, "toast.renewal.title", &[("title", &e.title), ("day", &format::relative_day(lang, e.start.date_naive(), today))]),
            Some(format!("{when} · {prompt}")),
        )
        .lasting(20_000)
    }
}

/// Settings › Automations « Test »: the rule's toast with sample data (`test`), and the line Settings shows after.
pub fn test(rule: &str, settings: &Settings, lang: Lang, playing: bool, now: DateTime<Local>) -> Option<(Toast, String)> {
    let tf = &settings.time_format;
    let n = now.timestamp_millis();
    let sample = |title: &'static str, minutes: i64, recurring: bool| core::Upcoming {
        uid: format!("test-{n}"),
        title: ui(lang, title).into(),
        start: now + chrono::Duration::minutes(minutes),
        all_day: false,
        url: None,
        recurring,
    };
    Some(match rule {
        "preMeetingPause" => {
            let t = meeting_toast(lang, tf, &sample("toast.test.sampleMeeting", 5, false), settings.automations.pre_meeting_pause.minutes);
            (t, ui(lang, if playing { "toast.test.meetingPaused" } else { "toast.test.meeting" }).into())
        }
        "renewalReminder" => (renewal_toast(lang, tf, &sample("toast.test.sampleRenewal", 20 * 60, true), now), ui(lang, "toast.test.renewal").into()),
        _ => return None,
    })
}

/// The provider a `provider:update` event is about: its name is in the payload, never in the topic.
pub fn provider_of<'a>(topic: &str, v: &'a Value) -> Option<&'a str> {
    (topic == "provider:update").then(|| text(v, "id"))
}

/// Toasts for results that come back as events: a failed act, an ejected drive.
pub fn from_event(topic: &str, v: &Value, usb: &Value, lang: Lang) -> Option<Toast> {
    match topic {
        "act:failed" => {
            let what = text(v, "what");
            // The act's code name, in the UI language when it has one.
            let action = ui_dyn(lang, &format!("act.{what}")).unwrap_or(what);
            Some(Toast::new(format!("act-{what}"), "warning", ui_fill(lang, "sysmenu.failed", &[("action", action)]), Some(text(v, "error").to_string())))
        }
        "mode:done" => {
            let title = bi(lang, "Mode {name} lancé", "{name} mode is on").replace("{name}", text(v, "name"));
            let errors: Vec<&str> = v.get("errors").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            Some(Toast::new("mode", if errors.is_empty() { "success" } else { "warning" }, title, Some(errors.join(" · "))))
        }
        "usb:ejected" => {
            let id = text(v, "id");
            let drive = usb.as_array().into_iter().flatten().find(|d| text(d, "id") == id).map(|d| {
                let label = [text(d, "label"), ui(lang, "usb.drive")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
                format!("{label} ({})", text(d, "letter"))
            });
            Some(match v.get("error").and_then(Value::as_str) {
                None => Toast::new(format!("usb-{id}"), "success", ui(lang, "usb.safe"), drive),
                Some("Device is currently in use") => Toast::new(format!("usb-{id}"), "warning", ui(lang, "usb.inUse"), drive),
                Some(e) => Toast::new(format!("usb-{id}"), "warning", ui_fill(lang, "sysmenu.failed", &[("action", ui(lang, "usb.eject"))]), Some(e.to_string())),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn fresh() -> Automations {
        Automations { fired: Fired::default(), track: None }
    }

    #[test]
    fn a_new_song_is_announced_once() {
        let mut a = fresh();
        let song = |title: &str, status: &str| json!({ "title": title, "artist": "Nina", "status": status });
        assert_eq!(a.track(&song("One", "Playing"), true), None, "already playing when Sola started");
        assert_eq!(a.track(&song("Two", "Changing"), true), None);
        let t = a.track(&song("Two", "Playing"), true).expect("a new song");
        assert_eq!((t.title.as_str(), t.subtitle.as_deref()), ("Two", Some("Nina")));
        assert_eq!(a.track(&song("Two", "Paused"), true), None);
        assert_eq!(a.track(&song("Two", "Playing"), true), None, "the same one after a pause");
        assert_eq!(a.track(&song("Three", "Playing"), false), None, "off by default");
        assert!(!Settings::default().automations.track_toast);
        assert_eq!(a.track(&json!({ "status": "Playing" }), true), None);
    }

    #[test]
    fn every_rule_has_a_test_toast() {
        let s = Settings::default();
        for rule in ["preMeetingPause", "renewalReminder"] {
            let (t, line) = test(rule, &s, Lang::En, true, Local::now()).unwrap_or_else(|| panic!("{rule}"));
            assert!(!t.title.is_empty() && !line.is_empty(), "{rule}");
        }
        assert!(test("nope", &s, Lang::En, true, Local::now()).is_none());
    }

    #[test]
    fn provider_events_name_their_provider_in_the_payload() {
        assert_eq!(provider_of("provider:update", &json!({ "id": "prayer" })), Some("prayer"));
        assert_eq!(provider_of("media:state", &json!({ "id": "prayer" })), None);
    }





    #[test]
    fn the_calendar_pauses_music_once_and_reminds_renewals() {
        let mut a = fresh();
        let s = Settings::default();
        let now = Local.with_ymd_and_hms(2026, 12, 6, 10, 0, 0).unwrap();
        let at = |m: i64| (now + chrono::Duration::minutes(m)).to_rfc3339();
        let data = json!({ "events": [
            { "uid": "m", "title": "Standup", "start": at(1), "allDay": false, "url": "https://meet.example/x" },
            { "uid": "r", "title": "Netflix renewal", "start": at(600), "allDay": false, "recurring": true },
        ]});
        let quiet = a.calendar(&data, &s, Lang::En, false, now);
        assert!(!quiet.pause && quiet.toasts.len() == 1, "nothing plays: the renewal only");
        assert_eq!(quiet.toasts[0].secondary_label.as_deref(), Some(ui(Lang::En, "toast.renewal.cancel")));
        let out = a.calendar(&data, &s, Lang::En, true, now);
        assert!(out.pause && out.toasts.len() == 1);
        assert_eq!(out.toasts[0].action, Some(ToastAction::Open { target: "https://meet.example/x".into() }));
        assert!(!a.calendar(&data, &s, Lang::En, true, now).pause, "once per event");
    }



    #[test]
    fn eject_results_name_the_drive() {
        let usb = json!([{ "id": "USB\\1", "letter": "E:", "label": "KEY" }]);
        let ok = from_event("usb:ejected", &json!({ "id": "USB\\1", "error": null }), &usb, Lang::En).unwrap();
        assert_eq!((ok.kind.as_deref(), ok.subtitle.as_deref()), (Some("success"), Some("KEY (E:)")));
        let busy = from_event("usb:ejected", &json!({ "id": "USB\\1", "error": "Device is currently in use" }), &usb, Lang::En).unwrap();
        assert_eq!(busy.kind.as_deref(), Some("warning"));
        let mode = from_event("mode:done", &json!({ "name": "Jeu", "errors": [] }), &Value::Null, Lang::Fr).unwrap();
        assert_eq!((mode.title.as_str(), mode.kind.as_deref(), mode.subtitle), ("Mode Jeu lancé", Some("success"), None));
        let mode = from_event("mode:done", &json!({ "name": "Jeu", "errors": ["a", "b"] }), &Value::Null, Lang::En).unwrap();
        assert_eq!((mode.kind.as_deref(), mode.subtitle.as_deref()), (Some("warning"), Some("a · b")));
        let failed = from_event("act:failed", &json!({ "what": "volume", "error": "no device" }), &Value::Null, Lang::En).unwrap();
        assert_eq!(failed.title, "volume failed");
    }
}
