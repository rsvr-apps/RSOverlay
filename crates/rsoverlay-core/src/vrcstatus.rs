//! Are VRChat's servers up? Reads VRChat's public status page
//! (status.vrchat.com), and only while something on screen shows it.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const HOST: &str = "status.vrchat.com";
const PATH: &str = "/api/v2/summary.json";
/// The page people open for the details.
pub const PAGE: &str = "https://status.vrchat.com";
const MAX_BODY: usize = 1 << 20;
/// How often to ask: all fine / something is wrong or no answer.
const EVERY: Duration = Duration::from_secs(120);
const EVERY_TROUBLE: Duration = Duration::from_secs(45);
/// An answer older than this says nothing about now.
const STALE: Duration = Duration::from_secs(600);

/// How bad it is, mildest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Maintenance,
    /// Slow, or only partly working.
    Issues,
    Down,
}

impl Level {
    /// The page's word for one component. An unknown word is worth a
    /// look rather than an "OK".
    fn of_component(s: &str) -> Self {
        match s {
            "operational" => Self::Ok,
            "under_maintenance" => Self::Maintenance,
            "major_outage" => Self::Down,
            _ => Self::Issues,
        }
    }
}

/// One service or region on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub level: Level,
    pub parts: Vec<Part>,
    /// Titles of what VRChat is reporting right now.
    pub incidents: Vec<String>,
}

/// What to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Not asked yet, or the last answer is too old.
    Checking,
    /// The status page didn't answer (often: no internet).
    NoAnswer,
    Known(Status),
}

fn parse(body: &[u8]) -> anyhow::Result<Status> {
    let v: serde_json::Value = serde_json::from_slice(body)?;
    let list = v["components"].as_array().ok_or_else(|| anyhow::anyhow!("no components in the answer"))?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    // Groups come in the page's order, their members by group.
    let position = |c: &serde_json::Value| c["position"].as_i64().unwrap_or(0);
    let group_position = |c: &serde_json::Value| list.iter().find(|g| g["id"] == c["group_id"]).map_or(position(c), position);
    let mut shown: Vec<&serde_json::Value> = list.iter().filter(|c| c["group"] != true).collect();
    shown.sort_by_key(|c| (group_position(c), position(c)));
    let parts: Vec<Part> = shown.iter().map(|c| Part { name: text(&c["name"]), level: Level::of_component(c["status"].as_str().unwrap_or_default()) }).collect();
    anyhow::ensure!(!parts.is_empty(), "no components in the answer");
    let incidents: Vec<String> = v["incidents"].as_array().into_iter().flatten().map(|i| text(&i["name"])).filter(|n| !n.is_empty()).collect();
    let every_down = parts.iter().all(|p| p.level == Level::Down);
    let level = match v["status"]["indicator"].as_str() {
        Some("critical") => Level::Down,
        _ if every_down => Level::Down,
        _ => {
            // One region or service out isn't all of VRChat down.
            let worst = parts.iter().map(|p| p.level).max().unwrap_or(Level::Ok).min(Level::Issues);
            // Reported, but no component marked yet.
            if worst == Level::Ok && !incidents.is_empty() { Level::Issues } else { worst }
        }
    };
    Ok(Status { level, parts, incidents })
}

#[derive(Default)]
struct Inner {
    /// Last good answer.
    good: Option<(Instant, Status)>,
    asked: Option<Instant>,
    failed: bool,
    busy: bool,
}

impl Inner {
    fn due(&self, now: Instant) -> bool {
        let fine = !self.failed && self.good.as_ref().is_some_and(|(_, s)| s.level == Level::Ok);
        let every = if fine { EVERY } else { EVERY_TROUBLE };
        !self.busy && self.asked.is_none_or(|t| now.duration_since(t) >= every)
    }

    fn reading(&self, now: Instant) -> Reading {
        match &self.good {
            Some((t, s)) if now.duration_since(*t) < STALE => Reading::Known(s.clone()),
            _ if self.failed => Reading::NoAnswer,
            _ => Reading::Checking,
        }
    }
}

/// Asks while it's being looked at: every [`Watch::reading`] call may
/// start one short background request; without calls nothing is sent.
#[derive(Default)]
pub struct Watch {
    inner: Arc<Mutex<Inner>>,
    /// May ask the network (off by default: tests, docs renders).
    pub online: bool,
    demo: Option<Reading>,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Watch {
    /// Show this instead of asking (docs renders).
    pub fn demo(&mut self, r: Reading) {
        self.demo = Some(r);
    }

    pub fn reading(&self) -> Reading {
        if let Some(d) = &self.demo {
            return d.clone();
        }
        let now = Instant::now();
        let mut inner = lock(&self.inner);
        if self.online && inner.due(now) {
            inner.busy = true;
            inner.asked = Some(now);
            let shared = self.inner.clone();
            let spawned = std::thread::Builder::new().name("vrchat-status".into()).spawn(move || {
                let got = crate::update::http_get(HOST, PATH, MAX_BODY, &mut |_, _| {}).and_then(|b| parse(&b));
                let mut inner = lock(&shared);
                inner.busy = false;
                match got {
                    Ok(s) => {
                        if inner.good.as_ref().is_none_or(|(_, old)| *old != s) {
                            tracing::info!("VRChat status: {:?} {:?}", s.level, s.incidents);
                        }
                        inner.failed = false;
                        inner.good = Some((Instant::now(), s));
                    }
                    Err(e) => {
                        if !inner.failed {
                            tracing::warn!("VRChat status: {e:#}");
                        }
                        inner.failed = true;
                    }
                }
            });
            if spawned.is_err() {
                inner.busy = false;
            }
        }
        inner.reading(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(indicator: &str, login: &str, europe: &str, incidents: &str) -> Vec<u8> {
        // As the page sends it: groups and members mixed, in no order.
        format!(
            r#"{{"components":[
            {{"id":"eu","name":"Europe (Amsterdam)","status":"{europe}","position":3,"group_id":"net","group":false}},
            {{"id":"api","name":"API / Website","status":"operational","position":1,"group_id":null,"group":true}},
            {{"id":"net","name":"Realtime Networking","status":"operational","position":2,"group_id":null,"group":true}},
            {{"id":"login","name":"Authentication / Login","status":"{login}","position":1,"group_id":"api","group":false}}],
            "incidents":[{incidents}],"status":{{"indicator":"{indicator}","description":"x"}}}}"#
        )
        .into_bytes()
    }

    #[test]
    fn all_fine_lists_the_services_in_page_order() {
        let s = parse(&page("none", "operational", "operational", "")).unwrap();
        assert_eq!(s.level, Level::Ok);
        let names: Vec<_> = s.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Authentication / Login", "Europe (Amsterdam)"]);
    }

    #[test]
    fn one_region_out_is_issues_not_down() {
        let s = parse(&page("major", "operational", "major_outage", "")).unwrap();
        assert_eq!((s.level, s.parts[1].level), (Level::Issues, Level::Down));
    }

    #[test]
    fn everything_out_is_down() {
        assert_eq!(parse(&page("critical", "major_outage", "operational", "")).unwrap().level, Level::Down);
        assert_eq!(parse(&page("major", "major_outage", "major_outage", "")).unwrap().level, Level::Down);
    }

    #[test]
    fn a_fresh_report_counts_before_any_service_is_marked() {
        let s = parse(&page("none", "operational", "operational", r#"{"name":"Login problems"}"#)).unwrap();
        assert_eq!((s.level, s.incidents), (Level::Issues, vec!["Login problems".to_string()]));
    }

    #[test]
    fn an_answer_without_services_is_an_error_not_ok() {
        assert!(parse(b"{}").is_err());
        assert!(parse(br#"{"components":[]}"#).is_err());
        assert!(parse(b"<html>").is_err());
    }

    #[test]
    fn asks_again_sooner_when_something_is_wrong_and_drops_old_answers() {
        let t = Instant::now();
        let mut i = Inner::default();
        assert!(i.due(t));
        assert_eq!(i.reading(t), Reading::Checking);
        let ok = parse(&page("none", "operational", "operational", "")).unwrap();
        i.asked = Some(t);
        i.good = Some((t, ok.clone()));
        assert!(!i.due(t + EVERY_TROUBLE));
        assert!(i.due(t + EVERY));
        // No answer: ask sooner, keep the last one until it's old.
        i.failed = true;
        assert!(i.due(t + EVERY_TROUBLE));
        assert_eq!(i.reading(t + EVERY), Reading::Known(ok));
        assert_eq!(i.reading(t + STALE), Reading::NoAnswer);
        i.busy = true;
        assert!(!i.due(t + STALE));
    }

    #[test]
    fn offline_never_asks() {
        let w = Watch::default();
        assert_eq!(w.reading(), Reading::Checking);
        assert!(lock(&w.inner).asked.is_none());
    }
}
