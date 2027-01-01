//! Keep the Windows default audio devices the user chose.
//!
//! SteamVR makes the headset the default output and input when it starts
//! (and again when the headset's audio device shows up), which undoes a
//! set-up like Voicemeeter's virtual cables every session. The keeper
//! remembers the last default the user chose and puts it back when the
//! default changes at those moments:
//!
//! * shortly after RSOverlay starts (it starts with SteamVR), and
//! * shortly after a new audio device appears (the headset connecting).
//!
//! A change at any other time is the user's own choice and becomes the
//! new remembered device, as does a pick in RSOverlay's volume card. When
//! the remembered device isn't connected, Windows' fallback isn't learned:
//! it comes back the moment the device does.

use crate::devices::Flow;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// After start, changes are SteamVR's for this long.
pub const START_GUARD: Duration = Duration::from_secs(45);
/// After a new device appears, changes are the system's for this long.
pub const DEVICE_GUARD: Duration = Duration::from_secs(15);
/// A pick in RSOverlay's card counts as the user's for this long.
pub const PICK_TRUST: Duration = Duration::from_secs(10);
/// At most this many restores per minute: if something keeps switching
/// back, stop fighting it.
const MAX_RESTORES_PER_MIN: usize = 4;

/// What one flow's rule decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// The current default is the user's choice now: remember it.
    Remember(String),
    /// Something else switched it: make this the default again.
    Restore(String),
}

/// The rule for one flow (output or input). Pure: time and devices come in.
#[derive(Clone, Debug)]
pub struct Rule {
    remembered: Option<String>,
    /// Nothing remembered: only a pick in RSOverlay's card starts it.
    picks_only: bool,
    /// Active device ids seen at the last check (`None` before the first).
    seen: Option<Vec<String>>,
    guard_until: Instant,
    restores: Vec<Instant>,
}

impl Rule {
    pub fn new(remembered: Option<String>, now: Instant) -> Self {
        Self { remembered: remembered.filter(|r| !r.is_empty()), picks_only: false, seen: None, guard_until: now + START_GUARD, restores: Vec::new() }
    }

    /// Nothing remembered and the user just turned keeping on: the
    /// defaults right now are theirs, no need to wait out the start guard.
    pub fn learn_now(mut self, now: Instant) -> Self {
        if self.remembered.is_none() {
            self.guard_until = now;
        }
        self
    }

    /// Leave this flow alone until a device is picked in RSOverlay's card.
    pub fn picks_only(mut self) -> Self {
        self.picks_only = true;
        self
    }

    pub fn remembered(&self) -> Option<&str> {
        self.remembered.as_deref()
    }

    /// One check. `current` is the Windows default, `active` every
    /// connected device, `picked` the device the user last picked in
    /// RSOverlay within [`PICK_TRUST`].
    pub fn observe(&mut self, now: Instant, current: Option<&str>, active: &[String], picked: Option<&str>) -> Step {
        if let Some(seen) = &self.seen {
            if active.iter().any(|id| !seen.contains(id)) {
                self.guard_until = self.guard_until.max(now + DEVICE_GUARD);
            }
        }
        self.seen = Some(active.to_vec());
        let Some(cur) = current else { return Step::Nothing };
        let Some(want) = self.remembered.clone() else {
            // Nothing learned yet: the first default seen outside a guard
            // (or picked here) is the user's.
            if (now >= self.guard_until && !self.picks_only) || picked == Some(cur) {
                self.remembered = Some(cur.to_owned());
                return Step::Remember(cur.to_owned());
            }
            return Step::Nothing;
        };
        if want == cur {
            return Step::Nothing;
        }
        let present = active.contains(&want);
        if picked == Some(cur) {
            self.remembered = Some(cur.to_owned());
            return Step::Remember(cur.to_owned());
        }
        if !present {
            // Windows' fallback while the device is unplugged: wait for it.
            return Step::Nothing;
        }
        if now < self.guard_until {
            self.restores.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
            if self.restores.len() >= MAX_RESTORES_PER_MIN {
                return Step::Nothing;
            }
            self.restores.push(now);
            return Step::Restore(want);
        }
        self.remembered = Some(cur.to_owned());
        Step::Remember(cur.to_owned())
    }
}

/// Something the keeper did, for the app to save or show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Now remembered: save it.
    Remembered { flow: Flow, id: String, name: String },
    /// Put back after something else switched it.
    Restored { flow: Flow, name: String },
    /// Putting it back failed.
    Failed { flow: Flow, name: String, error: String },
}

/// The keeper thread; it stops when this is dropped.
pub struct Keeper {
    events: Arc<Mutex<Vec<Event>>>,
    _stop: std::sync::mpsc::Sender<()>,
}

impl Keeper {
    /// Start keeping. `output` / `input` are the remembered endpoint ids
    /// (empty = learn the next choice; `learn_now` = take the current
    /// defaults as the choice, for when the user has just turned it on;
    /// `all` false = only keep what was picked in RSOverlay's card).
    pub fn spawn(output: &str, input: &str, learn_now: bool, all: bool) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let (o, i, ev) = (output.to_owned(), input.to_owned(), events.clone());
        if let Err(e) = std::thread::Builder::new().name("rsoverlay-audio-keeper".into()).spawn(move || imp::run(o, i, (learn_now, all), ev, rx)) {
            tracing::warn!("audio keeper thread failed to start: {e}");
        }
        Self { events, _stop: tx }
    }

    /// What happened since the last call.
    pub fn take_events(&self) -> Vec<Event> {
        self.events.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default()
    }
}

#[cfg(windows)]
mod imp {
    use super::{Event, Rule, Step};
    use crate::devices::{friendly_name, id_of, last_pick, Flow};
    use crate::policy::{IPolicyConfig, Role};
    use std::collections::HashMap;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::{eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    pub(super) fn run(output: String, input: String, (learn_now, all): (bool, bool), events: Arc<Mutex<Vec<Event>>>, stop: mpsc::Receiver<()>) {
        // SAFETY: COM init for this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("audio keeper: MMDeviceEnumerator unavailable: {e}");
                return;
            }
        };
        let now = Instant::now();
        let rule = |id| match (all, learn_now) {
            (false, _) => Rule::new(Some(id), now).picks_only(),
            (true, true) => Rule::new(Some(id), now).learn_now(now),
            (true, false) => Rule::new(Some(id), now),
        };
        let mut rules = [(Flow::Output, eRender, rule(output)), (Flow::Input, eCapture, rule(input))];
        let mut names: HashMap<String, String> = HashMap::new();
        let mut policy: Option<IPolicyConfig> = None;
        tracing::info!("audio keeper: on (output {:?}, input {:?})", rules[0].2.remembered(), rules[1].2.remembered());
        loop {
            match stop.recv_timeout(Duration::from_secs(1)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                _ => return,
            }
            for (flow, data_flow, rule) in &mut rules {
                // SAFETY: COM calls on a live enumerator.
                let (current, active) = unsafe {
                    let current = enumerator.GetDefaultAudioEndpoint(*data_flow, eConsole).ok().and_then(|d| id_of(&d));
                    let mut active = Vec::new();
                    if let Ok(coll) = enumerator.EnumAudioEndpoints(*data_flow, DEVICE_STATE_ACTIVE) {
                        for i in 0..coll.GetCount().unwrap_or(0) {
                            let Ok(d) = coll.Item(i) else { continue };
                            let Some(id) = id_of(&d) else { continue };
                            names.entry(id.clone()).or_insert_with(|| friendly_name(&d).unwrap_or_else(|| id.clone()));
                            active.push(id);
                        }
                    }
                    (current, active)
                };
                let picked = last_pick(*flow, super::PICK_TRUST);
                let name = |id: &str| names.get(id).cloned().unwrap_or_else(|| id.to_owned());
                let event = match rule.observe(Instant::now(), current.as_deref(), &active, picked.as_deref()) {
                    Step::Nothing => continue,
                    Step::Remember(id) => {
                        tracing::info!("audio keeper: {flow:?} remembered as {}", name(&id));
                        Event::Remembered { flow: *flow, name: name(&id), id }
                    }
                    Step::Restore(id) => {
                        let from = current.as_deref().map(name).unwrap_or_default();
                        if policy.is_none() {
                            policy = IPolicyConfig::new().ok();
                        }
                        let r: Result<(), String> = match &policy {
                            Some(p) => [Role::Console, Role::Multimedia, Role::Communications]
                                .into_iter()
                                .try_for_each(|role| p.set_default_endpoint(&id, role))
                                .map_err(|e| e.to_string()),
                            None => Err("this Windows doesn't offer switching".into()),
                        };
                        match r {
                            Ok(()) => {
                                tracing::info!("audio keeper: {flow:?} switched to {from}; put back {}", name(&id));
                                Event::Restored { flow: *flow, name: name(&id) }
                            }
                            Err(e) => {
                                tracing::warn!("audio keeper: putting back {flow:?} {}: {e}", name(&id));
                                Event::Failed { flow: *flow, name: name(&id), error: e }
                            }
                        }
                    }
                };
                if let Ok(mut ev) = events.lock() {
                    ev.push(event);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Event;
    use std::sync::{mpsc, Arc, Mutex};

    /// SteamVR on Linux doesn't switch the system defaults: nothing to keep.
    pub(super) fn run(_output: String, _input: String, _mode: (bool, bool), _events: Arc<Mutex<Vec<Event>>>, stop: mpsc::Receiver<()>) {
        let _ = stop.recv();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn steamvr_switching_at_start_is_undone() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some("vm".into()), t0);
        let all = ids(&["vm", "index"]);
        assert_eq!(r.observe(t0, Some("vm"), &all, None), Step::Nothing);
        assert_eq!(r.observe(t0 + Duration::from_secs(5), Some("index"), &all, None), Step::Restore("vm".into()));
        assert_eq!(r.remembered(), Some("vm"));
    }

    #[test]
    fn a_change_later_on_is_the_users_choice() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some("vm".into()), t0);
        let all = ids(&["vm", "speakers"]);
        r.observe(t0, Some("vm"), &all, None);
        let later = t0 + START_GUARD + Duration::from_secs(1);
        assert_eq!(r.observe(later, Some("speakers"), &all, None), Step::Remember("speakers".into()));
        assert_eq!(r.remembered(), Some("speakers"));
        assert_eq!(r.observe(later + Duration::from_secs(1), Some("speakers"), &all, None), Step::Nothing);
    }

    #[test]
    fn the_headset_connecting_later_reopens_the_guard() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some("vm".into()), t0);
        let late = t0 + START_GUARD + Duration::from_secs(60);
        r.observe(late, Some("vm"), &ids(&["vm"]), None);
        // The Index's audio shows up, then SteamVR makes it the default.
        let plugged = ids(&["vm", "index"]);
        assert_eq!(r.observe(late + Duration::from_secs(1), Some("vm"), &plugged, None), Step::Nothing);
        assert_eq!(r.observe(late + Duration::from_secs(3), Some("index"), &plugged, None), Step::Restore("vm".into()));
        // Once the guard is over, a change sticks.
        let after = late + Duration::from_secs(1) + DEVICE_GUARD + Duration::from_secs(1);
        assert_eq!(r.observe(after, Some("index"), &plugged, None), Step::Remember("index".into()));
    }

    #[test]
    fn a_pick_in_rsoverlay_counts_even_during_the_guard() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some("vm".into()), t0);
        let all = ids(&["vm", "speakers"]);
        assert_eq!(r.observe(t0 + Duration::from_secs(2), Some("speakers"), &all, Some("speakers")), Step::Remember("speakers".into()));
    }

    #[test]
    fn an_unplugged_device_is_waited_for_not_forgotten() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some("usb".into()), t0);
        let late = t0 + START_GUARD + Duration::from_secs(60);
        // Unplugged: Windows falls back to the speakers. Not learned.
        assert_eq!(r.observe(late, Some("speakers"), &ids(&["speakers"]), None), Step::Nothing);
        assert_eq!(r.observe(late + Duration::from_secs(30), Some("speakers"), &ids(&["speakers"]), None), Step::Nothing);
        // Plugged back in: it comes back.
        assert_eq!(r.observe(late + Duration::from_secs(31), Some("speakers"), &ids(&["speakers", "usb"]), None), Step::Restore("usb".into()));
    }

    #[test]
    fn nothing_learned_yet_takes_the_first_settled_default() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some(String::new()), t0);
        assert_eq!(r.remembered(), None);
        // During the start guard the default may be SteamVR's: not learned.
        assert_eq!(r.observe(t0, Some("index"), &ids(&["index", "vm"]), None), Step::Nothing);
        let later = t0 + START_GUARD;
        assert_eq!(r.observe(later, Some("vm"), &ids(&["index", "vm"]), None), Step::Remember("vm".into()));
    }

    #[test]
    fn turning_it_on_takes_the_current_devices_at_once() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some(String::new()), t0).learn_now(t0);
        assert_eq!(r.observe(t0, Some("vm"), &ids(&["vm", "index"]), None), Step::Remember("vm".into()));
        // ...and still guards them from SteamVR right after.
        let mut kept = Rule::new(Some("vm".into()), t0).learn_now(t0);
        assert_eq!(kept.observe(t0 + Duration::from_secs(1), Some("index"), &ids(&["vm", "index"]), None), Step::Restore("vm".into()));
    }

    /// Owner: picked Voicemeeter in the Volume card and had to do it again
    /// every session.
    #[test]
    fn a_pick_is_remembered_and_what_was_never_picked_is_left_alone() {
        let all = ids(&["index", "vm", "speakers"]);
        let t0 = Instant::now();
        let mut r = Rule::new(Some(String::new()), t0).picks_only();
        let late = t0 + START_GUARD + Duration::from_secs(60);
        assert_eq!(r.observe(late, Some("index"), &all, None), Step::Nothing, "SteamVR's choice is fine until you pick");
        assert_eq!(r.observe(late + Duration::from_secs(5), Some("vm"), &all, Some("vm")), Step::Remember("vm".into()));
        // Next session: SteamVR switches it, it comes back.
        let t1 = late + Duration::from_secs(9000);
        let mut r = Rule::new(Some("vm".into()), t1).picks_only();
        assert_eq!(r.observe(t1 + Duration::from_secs(8), Some("index"), &all, None), Step::Restore("vm".into()));
    }

    #[test]
    fn it_stops_fighting_something_that_keeps_switching() {
        let t0 = Instant::now();
        let mut r = Rule::new(Some("vm".into()), t0);
        let all = ids(&["vm", "index"]);
        let mut restores = 0;
        for s in 0..20 {
            if let Step::Restore(_) = r.observe(t0 + Duration::from_secs(s), Some("index"), &all, None) {
                restores += 1;
            }
        }
        assert_eq!(restores, MAX_RESTORES_PER_MIN);
    }
}
