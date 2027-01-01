//! Tracked-device battery widget + low-battery alerts.
//!
//! The UI crate stays OpenVR-agnostic: the app polls `IVRSystem` and
//! hands us plain [`BatteryReading`]s. Everything here is pure so the
//! alert hysteresis is unit-testable without a headset.

#[allow(unused_imports)]
use crate::i18n::{tf, tr};
use crate::icons::{self, icon};
use crate::theme;
use rsoverlay_notify::Notification;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryReading {
    /// Stable per-session key (the OpenVR device index).
    pub id: u32,
    /// "HMD", "Left hand", "Tracker · VIVE Tracker 3.0", …
    pub label: String,
    /// SteamVR's serial for the device ("LHR-D18C0099"), empty if none:
    /// tells apart trackers of one model, across reconnects and restarts.
    pub serial: String,
    /// 0.0..=1.0
    pub fraction: f32,
    pub charging: bool,
    /// SteamVR has no level for it: shown as "–", no estimate, alert or
    /// OSC value.
    pub unknown: bool,
    /// The device's SteamVR icon as an alpha mask (white, shape in alpha),
    /// loaded from the user's SteamVR install. `None` → our own icon.
    pub icon: Option<std::sync::Arc<egui::ColorImage>>,
}

/// Texture for a reading's SteamVR icon, uploaded once per image (the app
/// reuses one `Arc` per icon file, so the key is stable across polls).
fn icon_texture(ctx: &egui::Context, r: &BatteryReading) -> Option<(egui::TextureId, egui::Vec2)> {
    let img = r.icon.as_ref()?;
    let size = egui::vec2(img.size[0] as f32, img.size[1] as f32);
    let key = egui::Id::new(("device-icon", std::sync::Arc::as_ptr(img) as usize));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some((t.id(), size));
    }
    // Created outside `data_mut`: load_texture locks the context too.
    let t = ctx.load_texture(format!("device-icon-{}", r.id), (**img).clone(), egui::TextureOptions::LINEAR);
    let id = t.id();
    ctx.data_mut(|d| d.insert_temp(key, t));
    Some((id, size))
}

/// Draw a device's icon fitted inside `rect` (aspect kept) in `tint`:
/// its SteamVR icon when there is one, else our headset / controller.
pub fn paint_device_icon(ui: &egui::Ui, r: &BatteryReading, rect: egui::Rect, tint: egui::Color32) {
    match icon_texture(ui.ctx(), r) {
        Some((id, size)) => {
            let s = (rect.width() / size.x).min(rect.height() / size.y);
            let fit = egui::Rect::from_center_size(rect.center(), size * s);
            egui::Image::new((id, fit.size())).tint(tint).paint_at(ui, fit);
        }
        None => {
            let src = if r.label == "HMD" { crate::icons::HEADSET } else { crate::icons::CONTROLLER };
            crate::icons::icon(src, rect.height(), tint).paint_at(ui, rect);
        }
    }
}

/// Playtime estimate from each device's recent discharge (or charge)
/// rate: least-squares slope over the last [`EST_WINDOW_S`]. Battery %
/// moves in 1 % steps, so it waits for [`EST_MIN_SPAN_S`] of history and
/// a [`EST_MIN_DELTA`] change before claiming anything; plugging in or
/// unplugging restarts the history. Until a device has that much history
/// it borrows a rate: its twin's (the other controller, a tracker of the
/// same model) or the one it drained at last time ([`Self::save`] keeps
/// each device's rate across sessions).
#[derive(Default)]
pub struct BatteryEstimator {
    /// Per device ([`live_key`]).
    hist: std::collections::HashMap<String, Hist>,
    /// Device ([`save_key`]) → (kind, drain as fraction per second) it
    /// last showed over a long enough stretch.
    rates: std::collections::HashMap<String, (String, f64)>,
    /// Device ([`save_key`]) → the level it turns itself off at, for a
    /// battery that gives out early (see [`Self::learn_empty`]).
    empties: std::collections::HashMap<String, f32>,
    /// Device key → (charging, samples as seconds-ago) from the last
    /// run, waiting for that device to show up (see [`Self::restore`]).
    carried: std::collections::HashMap<String, (bool, Vec<(f64, f32)>)>,
}

#[derive(Default)]
struct Hist {
    charging: bool,
    q: std::collections::VecDeque<(f64, f32)>,
    /// A different charging flag seen since: (flag, first seen at).
    flip: Option<(bool, f64)>,
    seen: f64,
    kind: String,
    /// [`save_key`] and the last level, for when it's gone.
    saved_as: String,
    level: f32,
    /// Gone long enough to be off, not just out of radio contact.
    off: bool,
    /// Turned back on after that, at.
    back: Option<f64>,
    /// At or below its learned empty level since.
    under: Option<f64>,
}

/// Both controllers of a pair are one kind; anything else is its own.
fn kind(label: &str) -> String {
    if label.ends_with("hand") {
        "controller".into()
    } else {
        label.to_owned()
    }
}

/// The device this session: its serial, else label and index.
fn live_key(r: &BatteryReading) -> String {
    if r.serial.is_empty() {
        format!("{}#{}", r.label, r.id)
    } else {
        r.serial.clone()
    }
}

/// The device across sessions: its serial, else its label.
fn save_key(r: &BatteryReading) -> &str {
    if r.serial.is_empty() {
        &r.label
    } else {
        &r.serial
    }
}

/// An hour: controllers that last many hours lose 2 % only every half
/// hour or so, and a 15-minute window never saw the 2 % it waits for
/// (owner, Steam Frame controllers: no playtime ever showed).
pub const EST_WINDOW_S: f64 = 60.0 * 60.0;
pub const EST_MIN_SPAN_S: f64 = 120.0;
pub const EST_MIN_DELTA: f32 = 0.02;
/// At or above this a battery reads "full" (100 %).
const FULL: f32 = 0.995;
/// A charging flag has to hold this long to count. Trackers powered by a
/// strap battery flip it every few minutes (owner's log: "55 %" and "55 %
/// charging" alternating), and each flip used to wipe the history.
pub const FLIP_HOLD_S: f64 = 90.0;
/// A device that drops out keeps its history this long (owner: a tracker
/// losing its dongle link ten times in a minute).
pub const KEEP_MISSING_S: f64 = 15.0 * 60.0;
/// A drain rate is remembered once seen over this long.
pub const RATE_MIN_SPAN_S: f64 = 10.0 * 60.0;

/// Gone this long it turned off; radio dropouts are shorter.
pub const OFF_AFTER_S: f64 = 12.0;
/// Off again this soon after it was turned back on: the battery gave out.
pub const GIVES_OUT_S: f64 = 180.0;
/// Only a battery this low can be giving out.
pub const GIVES_OUT_BELOW: f32 = 0.30;
/// Still running this long at its learned empty level: that was wrong.
pub const UNLEARN_S: f64 = 10.0 * 60.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Estimate {
    /// Seconds until empty (discharging) or full (charging).
    pub secs: f64,
    pub charging: bool,
}

impl BatteryEstimator {
    pub fn update(&mut self, now_s: f64, readings: &[BatteryReading]) {
        for r in readings.iter().filter(|r| !r.unknown) {
            let key = live_key(r);
            if !self.hist.contains_key(&key) {
                // Seed from the last run if it's the same device in the
                // same state (a restart dropped the playtime for the
                // minutes it took to see 2 % again; owner).
                let seed = [r.serial.as_str(), r.label.as_str()]
                    .into_iter()
                    .filter(|k| !k.is_empty())
                    .find_map(|k| self.carried.remove(k))
                    .filter(|(c, _)| *c == r.charging);
                let q = seed.map(|(_, s)| s.into_iter().map(|(ago, f)| (now_s - ago, f)).collect()).unwrap_or_default();
                self.hist.insert(key.clone(), Hist { charging: r.charging, q, ..Default::default() });
            }
            let h = self.hist.get_mut(&key).expect("inserted above");
            h.seen = now_s;
            h.kind = kind(&r.label);
            save_key(r).clone_into(&mut h.saved_as);
            h.level = r.fraction;
            if std::mem::take(&mut h.off) {
                h.back = Some(now_s);
            }
            if !r.charging && self.empties.get(save_key(r)).is_some_and(|e| r.fraction <= *e) {
                if now_s - *h.under.get_or_insert(now_s) >= UNLEARN_S {
                    self.empties.remove(save_key(r));
                    h.under = None;
                }
            } else {
                h.under = None;
            }
            if h.charging == r.charging {
                h.flip = None;
            } else {
                match h.flip {
                    Some((c, since)) if c == r.charging => {
                        if now_s - since >= FLIP_HOLD_S {
                            h.charging = c;
                            h.flip = None;
                            h.q.clear();
                        }
                    }
                    _ => h.flip = Some((r.charging, now_s)),
                }
            }
            // A full battery reads 100 % for a while after it's unplugged
            // (or while it sat on the charger): that flat stretch isn't
            // drain, and averaged in it made a ~2 h Steam Frame read 8 h
            // (owner). Its history starts when it leaves 100 %.
            if !h.charging && r.fraction >= FULL {
                h.q.clear();
            }
            h.q.push_back((now_s, r.fraction));
            while h.q.front().is_some_and(|(t, _)| now_s - t > EST_WINDOW_S) {
                h.q.pop_front();
            }
            // Long enough to trust: remember how fast it drains.
            if let Some((slope, false)) = slope(h) {
                let span = h.q.back().map_or(0.0, |b| b.0) - h.q.front().map_or(0.0, |f| f.0);
                if slope < 0.0 && span >= RATE_MIN_SPAN_S {
                    self.rates.insert(save_key(r).to_owned(), (h.kind.clone(), -slope));
                }
            }
        }
        self.learn_empty(now_s);
        self.hist.retain(|_, h| now_s - h.seen <= KEEP_MISSING_S);
    }

    /// An ageing battery gives out long before 0 % (owner: a controller
    /// that turned itself off at 15 %, with "1h 05m left"). Turned back
    /// on, it's off again within a minute or two: that is the sign. Being
    /// off once isn't, you may have turned it off.
    fn learn_empty(&mut self, now_s: f64) {
        let gone: Vec<String> = self.hist.iter().filter(|(_, h)| !h.off && now_s - h.seen >= OFF_AFTER_S).map(|(k, _)| k.clone()).collect();
        for key in &gone {
            let Some(h) = self.hist.get_mut(key) else { continue };
            h.off = true;
            h.under = None;
            let gave_out = h.back.take().is_some_and(|b| h.seen - b <= GIVES_OUT_S);
            // Several at once: SteamVR turned them off.
            if gave_out && gone.len() == 1 && !h.charging && h.level > 0.0 && h.level <= GIVES_OUT_BELOW {
                tracing::info!("battery: {} gives out at {}%", h.saved_as, pct(h.level));
                self.empties.insert(h.saved_as.clone(), h.level);
            }
        }
    }

    /// The level `r` turns itself off at: 0 unless it was seen giving out
    /// earlier.
    pub fn empty_at(&self, r: &BatteryReading) -> f32 {
        self.empties.get(save_key(r)).copied().unwrap_or(0.0)
    }

    /// The history as text, to carry it across a restart: one device per
    /// line, `key<TAB>charging<TAB>secs_ago:fraction ...` (key: serial,
    /// else label; a label several devices share is left out), then each
    /// remembered rate as `#rate<TAB>key<TAB>kind<TAB>fraction_per_s` and
    /// learned empty level as `#empty<TAB>key<TAB>fraction`.
    pub fn save(&self, now_s: f64, readings: &[BatteryReading]) -> String {
        let mut out = String::new();
        for r in readings {
            let key = save_key(r);
            if readings.iter().filter(|o| save_key(o) == key).count() > 1 || key.contains(['\t', '\n']) || key.starts_with('#') {
                continue;
            }
            let Some(h) = self.hist.get(&live_key(r)) else { continue };
            if h.q.is_empty() {
                continue;
            }
            let samples: Vec<String> = h.q.iter().map(|(t, f)| format!("{:.0}:{f:.4}", now_s - t)).collect();
            out += &format!("{key}\t{}\t{}\n", u8::from(h.charging), samples.join(" "));
        }
        let mut rates: Vec<_> = self.rates.iter().filter(|(k, (kd, _))| !k.contains(['\t', '\n']) && !kd.contains(['\t', '\n'])).collect();
        rates.sort_by(|a, b| a.0.cmp(b.0));
        for (key, (kd, rate)) in rates {
            out += &format!("#rate\t{key}\t{kd}\t{rate:e}\n");
        }
        let mut empties: Vec<_> = self.empties.iter().filter(|(k, _)| !k.contains(['\t', '\n'])).collect();
        empties.sort_by(|a, b| a.0.cmp(b.0));
        for (key, level) in empties {
            out += &format!("#empty\t{key}\t{level:.4}\n");
        }
        out
    }

    /// Take back what [`Self::save`] wrote `saved_ago_s` seconds ago;
    /// each device picks its history up when it next reports.
    pub fn restore(&mut self, text: &str, saved_ago_s: f64) {
        for line in text.lines() {
            let mut parts = line.split('\t');
            if let Some(rest) = line.strip_prefix("#rate\t") {
                let mut p = rest.split('\t');
                if let (Some(key), Some(kd), Some(Ok(rate))) = (p.next(), p.next(), p.next().map(str::parse::<f64>)) {
                    if rate.is_finite() && rate > 0.0 {
                        self.rates.insert(key.to_owned(), (kd.to_owned(), rate));
                    }
                }
                continue;
            }
            if let Some((key, level)) = line.strip_prefix("#empty\t").and_then(|l| l.split_once('\t')) {
                if let Some(level) = level.trim().parse::<f32>().ok().filter(|l| *l > 0.0 && *l <= GIVES_OUT_BELOW) {
                    self.empties.insert(key.to_owned(), level);
                }
                continue;
            }
            let (Some(label), Some(charging), Some(samples)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let samples: Vec<(f64, f32)> = samples
                .split(' ')
                .filter_map(|s| {
                    let (ago, f) = s.split_once(':')?;
                    Some((ago.parse::<f64>().ok()? + saved_ago_s.max(0.0), f.parse::<f32>().ok()?))
                })
                .filter(|(ago, f)| *ago <= EST_WINDOW_S && f.is_finite())
                .collect();
            if !samples.is_empty() {
                self.carried.insert(label.to_owned(), (charging == "1", samples));
            }
        }
    }

    /// Playtime from the device's own history; until it has enough, a
    /// discharging device borrows a drain rate: its twin's this session
    /// (tester: only one of two controllers showed a playtime: one had
    /// dropped 2 % already, the other not yet), else its own from last
    /// time, else its twin's from last time.
    pub fn estimate(&self, r: &BatteryReading) -> Option<Estimate> {
        if r.unknown {
            return None;
        }
        let key = live_key(r);
        let h = self.hist.get(&key)?;
        // Plugged in or out a moment ago (not confirmed yet): neither the
        // old rate nor a new one is right.
        if h.flip.is_some() {
            return None;
        }
        let left = f64::from((r.fraction - self.empty_at(r)).max(0.0));
        if let Some(e) = own(h, r, left) {
            return Some(e);
        }
        if h.charging {
            return None;
        }
        let twin = self
            .hist
            .iter()
            .filter(|(k, o)| **k != key && o.kind == h.kind)
            .filter_map(|(_, o)| slope(o))
            .filter(|(slope, charging)| !charging && *slope < 0.0)
            .map(|(slope, _)| -slope)
            .next();
        let rate = twin
            .or_else(|| self.rates.get(save_key(r)).map(|(_, rate)| *rate))
            .or_else(|| self.rates.values().find(|(kd, _)| *kd == h.kind).map(|(_, rate)| *rate))?;
        let secs = left / rate;
        (secs.is_finite() && secs < 48.0 * 3600.0).then_some(Estimate { secs, charging: false })
    }
}

/// `left`: the charge it can still use.
fn own(h: &Hist, r: &BatteryReading, left: f64) -> Option<Estimate> {
    let (slope, charging) = slope(h)?;
    let secs = if charging {
        if slope <= 0.0 {
            return None;
        }
        f64::from(1.0 - r.fraction) / slope
    } else {
        if slope >= 0.0 {
            return None;
        }
        left / -slope
    };
    (secs.is_finite() && secs < 48.0 * 3600.0).then_some(Estimate { secs, charging })
}

/// Least-squares fraction per second over the window, once there's
/// enough history to trust it.
fn slope(h: &Hist) -> Option<(f64, bool)> {
    let q = &h.q;
    let (t0, f0) = *q.front()?;
    let (t1, _) = *q.back()?;
    let span = t1 - t0;
    let lo = q.iter().map(|(_, f)| *f).fold(f32::MAX, f32::min);
    let hi = q.iter().map(|(_, f)| *f).fold(f32::MIN, f32::max);
    if span < EST_MIN_SPAN_S || hi - lo < EST_MIN_DELTA {
        return None;
    }
    let n = q.len() as f64;
    let mt = q.iter().map(|(t, _)| t - t0).sum::<f64>() / n;
    let mf = q.iter().map(|(_, f)| f64::from(*f - f0)).sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for (t, f) in q {
        let dt = t - t0 - mt;
        num += dt * (f64::from(*f - f0) - mf);
        den += dt * dt;
    }
    if den <= 0.0 {
        return None;
    }
    Some((num / den, h.charging))
}

/// A lightning bolt (charging mark, Tabler's filled bolt) filling `rect`.
pub fn paint_bolt(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    crate::icons::paint(painter, crate::icons::BOLT, rect.expand(rect.width().min(rect.height()) * 0.15), color);
}

/// Some devices don't tell SteamVR they're charging until they're full
/// (tester: the charging mark only ever showed at 100 %). A battery whose
/// level climbs [`CHARGE_RISE`] above its low point counts as charging
/// until it drops [`CHARGE_FALL`] below its high point. The rise is 2 %:
/// a resting battery can bounce up 1 %, which marked controllers as
/// charging and hid their playtime estimates (tester).
#[derive(Default)]
pub struct ChargeSense {
    /// Per device: (low point, high point, rising).
    seen: std::collections::HashMap<u32, (f32, f32, bool)>,
}

pub const CHARGE_RISE: f32 = 0.02;
pub const CHARGE_FALL: f32 = 0.01;

impl ChargeSense {
    pub fn apply(&mut self, readings: &mut [BatteryReading]) {
        for r in readings.iter_mut().filter(|r| !r.unknown) {
            let f = r.fraction;
            let e = self.seen.entry(r.id).or_insert((f, f, false));
            if e.2 {
                e.1 = e.1.max(f);
                if f <= e.1 - CHARGE_FALL + 1e-4 {
                    *e = (f, f, false);
                }
            } else {
                e.0 = e.0.min(f);
                if f >= e.0 + CHARGE_RISE - 1e-4 {
                    *e = (f, f, true);
                }
            }
            r.charging |= e.2;
        }
        self.seen.retain(|id, _| readings.iter().any(|r| r.id == *id));
    }
}

/// "2h 05m" / "45m" / "<1m".
pub fn format_duration(secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    match m {
        0 => "<1m".into(),
        m if m < 60 => format!("{m}m"),
        m => format!("{}h {:02}m", m / 60, m % 60),
    }
}

/// Re-arm margin above the threshold. Without it a device hovering at
/// the threshold (19 % ↔ 20 % jitter) would re-alert every poll.
pub const REARM_MARGIN_PCT: u8 = 5;

/// Fires one toast per device when it drops below `warn_pct` while
/// discharging. Re-arms once the device charges or climbs back above
/// `warn_pct + REARM_MARGIN_PCT`.
#[derive(Default)]
pub struct LowBatteryWatch {
    /// Bitset of device indices already alerted. OpenVR caps tracked
    /// devices at 64, so one u64 covers every index.
    alerted: u64,
}

impl LowBatteryWatch {
    #[cfg(test)]
    fn update(&mut self, readings: &[BatteryReading], warn_pct: u8) -> Vec<Notification> {
        self.check(readings, warn_pct, |_| 0.0)
    }

    /// `empty_at`: the level a device turns itself off at. The warning
    /// counts from there, so it comes as long before as on a good battery.
    pub fn check(&mut self, readings: &[BatteryReading], warn_pct: u8, empty_at: impl Fn(&BatteryReading) -> f32) -> Vec<Notification> {
        let warn = f32::from(warn_pct) / 100.0;
        let rearm = f32::from(warn_pct.saturating_add(REARM_MARGIN_PCT)) / 100.0;
        let mut out = Vec::new();
        for r in readings.iter().filter(|r| !r.unknown) {
            let Some(bit) = 1u64.checked_shl(r.id) else { continue };
            let armed = self.alerted & bit == 0;
            let empty = empty_at(r);
            let usable = if empty > 0.0 { (r.fraction - empty) / (1.0 - empty) } else { r.fraction };
            if r.charging || usable >= rearm {
                self.alerted &= !bit;
            } else if armed && usable < warn {
                self.alerted |= bit;
                out.push(Notification {
                    title: tf("{0} battery low", &[&tr(&r.label)]),
                    content: if empty > 0.0 {
                        tf("{0}% left, turns off at about {1}%", &[&pct(r.fraction), &pct(empty)])
                    } else {
                        format!("{}% remaining", pct(r.fraction))
                    },
                    timeout: 6.0,
                    ..Default::default()
                });
            }
        }
        out
    }
}

impl BatteryReading {
    /// "83%", or "–" when SteamVR has no level.
    pub fn level_text(&self) -> String {
        if self.unknown {
            "–".into()
        } else {
            format!("{}%", pct(self.fraction))
        }
    }

    /// Below `warn_pct` and not charging (never for an unknown level).
    pub fn is_low(&self, warn_pct: u32) -> bool {
        !self.unknown && !self.charging && pct(self.fraction) < warn_pct
    }
}

fn pct(fraction: f32) -> u32 {
    (fraction * 100.0).round() as u32
}

/// Dashboard card. `warn_pct` is editable inline.
#[allow(clippy::too_many_arguments)]
pub fn card(
    ui: &mut egui::Ui,
    readings: &[BatteryReading],
    hidden: &mut Vec<String>,
    estimates: &BatteryEstimator,
    warn_pct: &mut u8,
    sound: &mut bool,
    steamvr_icons: &mut bool,
    osc: &mut BatteryOsc,
    accent: egui::Color32,
) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add(icon(icons::BATTERY, 18.0, crate::theme::fg_muted()));
            ui.add_space(6.0);
            ui.label(theme::card_title("Battery"));
            crate::widgets::popout_button(ui, "Battery", accent);
        });
        ui.add_space(6.0);
        if readings.is_empty() {
            ui.label(theme::body_muted(tr("no battery-reporting devices")));
        }
        for r in readings.iter().filter(|r| !hidden.contains(&r.label)) {
            row(ui, r, estimates.estimate(r), *warn_pct, accent);
        }
        device_toggles(ui, readings, hidden);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(theme::body_muted(tr("warn below")));
            crate::theme::fit_slider(ui);
            ui.add(egui::Slider::new(warn_pct, 5..=50).suffix("%"));
        });
        ui.checkbox(sound, tr("chime when low")).on_hover_text(tr("Play a short chime in VR with the low-battery alert"));
        ui.checkbox(steamvr_icons, tr("SteamVR device icons"))
            .on_hover_text(tr("Show each device with the icon from your own SteamVR install (Index, Quest, Vive, trackers…). Off: RSOverlay's own icons."));
        ui.checkbox(&mut osc.enabled, tr("send to VRChat avatar")).on_hover_text(tf("OSC /avatar/parameters/{0}/HMD, {1}/LeftHand, {2}/Charging/HMD ... (float 0-1 / bool)", &[&osc.prefix, &osc.prefix, &osc.prefix]));
    });
}

/// "Devices": a checkbox per device to show / hide it. Hidden devices
/// that aren't connected right now stay listed so they can be shown again.
fn device_toggles(ui: &mut egui::Ui, readings: &[BatteryReading], hidden: &mut Vec<String>) {
    let mut labels: Vec<String> = readings.iter().map(|r| r.label.clone()).collect();
    labels.extend(hidden.iter().filter(|h| !labels.contains(h)).cloned().collect::<Vec<_>>());
    if labels.is_empty() {
        return;
    }
    let title = if hidden.is_empty() { tr("Devices").to_string() } else { tf("Devices ({0} hidden)", &[&hidden.len()]) };
    egui::CollapsingHeader::new(theme::body_muted(&title)).id_source("battery-devices").show(ui, |ui| {
        for label in labels {
            let mut shown = !hidden.contains(&label);
            if ui.checkbox(&mut shown, tr(label.as_str())).on_hover_text(tr("Hidden devices don't show anywhere and don't raise low-battery alerts")).changed() {
                if shown {
                    hidden.retain(|h| *h != label);
                } else {
                    hidden.push(label);
                }
            }
        }
    });
}

fn row(ui: &mut egui::Ui, r: &BatteryReading, est: Option<Estimate>, warn_pct: u8, accent: egui::Color32) {
    let low = !r.unknown && !r.charging && pct(r.fraction) < u32::from(warn_pct);
    let fill = if low { theme::DANGER } else { accent };
    ui.horizontal(|ui| {
        let (ir, _) = ui.allocate_exact_size(egui::vec2(26.0, 20.0), egui::Sense::hover());
        paint_device_icon(ui, r, ir, fill);
        ui.label(theme::body_muted(tr(&r.label)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if r.unknown {
                "–".to_string()
            } else if r.charging {
                format!("⚡{}%", pct(r.fraction))
            } else {
                format!("{}%", pct(r.fraction))
            };
            ui.monospace(egui::RichText::new(text).color(fill).size(theme::SIZE_BODY));
            if let Some(e) = est {
                let t = if e.charging {
                    tf("full in ~{0}", &[&format_duration(e.secs)])
                } else {
                    tf("~{0} left", &[&format_duration(e.secs)])
                };
                ui.label(egui::RichText::new(t).size(theme::SIZE_CAPTION + 1.0).color(theme::fg_muted()));
            }
        });
    });
    // Thin level bar under the label; painter-drawn so it stays 3px on
    // every pixels-per-point.
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 3.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 1.5, crate::theme::veil(0x18));
    // Bar glides to new readings instead of jumping every 5 s poll.
    let shown = crate::motion::value(ui.ctx(), egui::Id::new(("battery-bar", r.id)), r.fraction.clamp(0.0, 1.0), crate::motion::SLOW);
    let mut filled = rect;
    filled.set_width(rect.width() * shown);
    p.rect_filled(filled, 1.5, fill);
    ui.add_space(4.0);
}

/// Publishes battery levels as VRChat avatar parameters:
/// `<prefix>/<Device>` float 0..1 and `<prefix>/Charging/<Device>` bool.
/// Sends a device only when its level moved >= 1 % or charging flipped,
/// plus a full resend every [`OSC_HEARTBEAT`] so an avatar loaded
/// mid-session picks the values up.
pub struct BatteryOsc {
    pub enabled: bool,
    pub prefix: String,
    last: std::collections::HashMap<u32, (f32, bool)>,
    last_full: Option<std::time::Instant>,
}

pub const OSC_HEARTBEAT: std::time::Duration = std::time::Duration::from_secs(30);

impl Default for BatteryOsc {
    fn default() -> Self {
        Self { enabled: false, prefix: "RSO/Battery".into(), last: Default::default(), last_full: None }
    }
}

impl BatteryOsc {
    pub fn messages(
        &mut self,
        readings: &[BatteryReading],
        now: std::time::Instant,
    ) -> Vec<(String, rsoverlay_osc::OscValue)> {
        use rsoverlay_osc::OscValue;
        if !self.enabled {
            return Vec::new();
        }
        let full = self.last_full.is_none_or(|t| now.duration_since(t) >= OSC_HEARTBEAT);
        if full {
            self.last_full = Some(now);
        }
        let mut out = Vec::new();
        for r in readings.iter().filter(|r| !r.unknown) {
            let changed = match self.last.get(&r.id) {
                None => true,
                Some(&(f, c)) => (f - r.fraction).abs() >= 0.01 || c != r.charging,
            };
            if !(full || changed) {
                continue;
            }
            self.last.insert(r.id, (r.fraction, r.charging));
            let dev = osc_device_name(r);
            out.push((format!("{}/{dev}", self.prefix), OscValue::Float32(r.fraction.clamp(0.0, 1.0))));
            out.push((format!("{}/Charging/{dev}", self.prefix), OscValue::Bool(r.charging)));
        }
        out
    }
}

/// Avatar-parameter-safe device name: `HMD`, `LeftHand`, `RightHand`,
/// `Tracker<index>`, else `Device<index>`.
pub fn osc_device_name(r: &BatteryReading) -> String {
    match r.label.as_str() {
        "HMD" => "HMD".into(),
        "Left hand" => "LeftHand".into(),
        "Right hand" => "RightHand".into(),
        l if l.starts_with("Tracker") => format!("Tracker{}", r.id),
        _ => format!("Device{}", r.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rising_battery_counts_as_charging() {
        let mut s = ChargeSense::default();
        let mut at = |f: f32, reported: bool| {
            let mut r = vec![BatteryReading { id: 1, label: "Left hand".into(), fraction: f, charging: reported, ..Default::default() }];
            s.apply(&mut r);
            r[0].charging
        };
        assert!(!at(0.50, false));
        assert!(!at(0.49, false), "discharging");
        assert!(!at(0.495, false), "jitter isn't charging");
        assert!(!at(0.50, false), "a 1 % bounce isn't charging");
        assert!(at(0.51, false), "climbed 2 % from its low: charging");
        assert!(at(0.62, false));
        assert!(at(0.615, false), "a wobble keeps it");
        assert!(!at(0.61, false), "dropped 1 % from its high: unplugged");
        assert!(at(0.40, true), "SteamVR's own flag always wins");
    }

    fn r(id: u32, fraction: f32, charging: bool) -> BatteryReading {
        BatteryReading { id, label: format!("dev{id}"), fraction, charging, ..Default::default() }
    }

    #[test]
    fn playtime_survives_a_restart() {
        // 10 minutes of a controller draining 80 % -> 75 %.
        let mut e = BatteryEstimator::default();
        for i in 0..=10 {
            e.update(f64::from(i) * 60.0, &[r(3, 0.80 - 0.005 * i as f32, false)]);
        }
        assert!(e.estimate(&r(3, 0.75, false)).is_some());
        let saved = e.save(600.0, &[r(3, 0.75, false)]);
        // Restarted 30 s later; SteamVR gave it another index this time.
        let mut e2 = BatteryEstimator::default();
        e2.restore(&saved, 30.0);
        e2.update(2.0, &[r(5, 0.75, false)].map(|mut x| {
            x.label = "dev3".into();
            x
        }));
        let est = e2.estimate(&BatteryReading { label: "dev3".into(), ..r(5, 0.75, false) }).expect("estimate right after the restart");
        // 0.5 %/min: 75 % lasts about 150 min.
        assert!((est.secs / 60.0 - 150.0).abs() < 10.0, "{}", est.secs / 60.0);
        // Charging now: the drain history doesn't apply.
        let mut e3 = BatteryEstimator::default();
        e3.restore(&saved, 30.0);
        e3.update(2.0, &[BatteryReading { label: "dev3".into(), ..r(5, 0.75, true) }]);
        assert!(e3.estimate(&BatteryReading { label: "dev3".into(), ..r(5, 0.75, true) }).is_none());
    }

    #[test]
    fn alerts_once_per_crossing() {
        let mut w = LowBatteryWatch::default();
        assert!(w.update(&[r(1, 0.50, false)], 20).is_empty());
        assert_eq!(w.update(&[r(1, 0.19, false)], 20).len(), 1);
        assert!(w.update(&[r(1, 0.15, false)], 20).is_empty());
    }

    #[test]
    fn hysteresis_blocks_jitter() {
        let mut w = LowBatteryWatch::default();
        w.update(&[r(1, 0.19, false)], 20);
        // Climbs to 21 % (below 20 + 5) and drops again: no re-alert.
        assert!(w.update(&[r(1, 0.21, false)], 20).is_empty());
        assert!(w.update(&[r(1, 0.19, false)], 20).is_empty());
        // Clears the re-arm margin, then drops: alerts again.
        w.update(&[r(1, 0.25, false)], 20);
        assert_eq!(w.update(&[r(1, 0.18, false)], 20).len(), 1);
    }

    #[test]
    fn charging_rearms_and_suppresses() {
        let mut w = LowBatteryWatch::default();
        w.update(&[r(2, 0.10, false)], 20);
        assert!(w.update(&[r(2, 0.10, true)], 20).is_empty());
        assert_eq!(w.update(&[r(2, 0.10, false)], 20).len(), 1);
    }

    #[test]
    fn osc_sends_on_change_and_heartbeat() {
        use std::time::{Duration, Instant};
        let mut o = BatteryOsc { enabled: true, ..Default::default() };
        let t0 = Instant::now();
        let hmd = |f, c| BatteryReading { label: "HMD".into(), ..r(0, f, c) };
        let first = o.messages(&[hmd(0.80, false)], t0);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].0, "RSO/Battery/HMD");
        assert_eq!(first[1].0, "RSO/Battery/Charging/HMD");
        // < 1 % drift, before heartbeat: silent.
        assert!(o.messages(&[hmd(0.805, false)], t0 + Duration::from_secs(5)).is_empty());
        // Charging flip: resend.
        assert_eq!(o.messages(&[hmd(0.805, true)], t0 + Duration::from_secs(10)).len(), 2);
        // Heartbeat: resend even unchanged.
        assert_eq!(o.messages(&[hmd(0.805, true)], t0 + OSC_HEARTBEAT).len(), 2);
    }

    #[test]
    fn osc_names_and_disabled() {
        let mut o = BatteryOsc::default();
        assert!(o.messages(&[r(0, 0.5, false)], std::time::Instant::now()).is_empty());
        let mut t = r(5, 0.5, false);
        t.label = "Tracker x".into();
        assert_eq!(osc_device_name(&t), "Tracker5");
        t.label = "Left hand".into();
        assert_eq!(osc_device_name(&t), "LeftHand");
    }

    fn rd(id: u32, f: f32, charging: bool) -> BatteryReading {
        BatteryReading { id, label: "HMD".into(), fraction: f, charging, ..Default::default() }
    }

    #[test]
    fn a_controller_without_history_yet_borrows_its_pairs_rate() {
        let hand = |id, label: &str, f| BatteryReading { id, label: label.into(), fraction: f, charging: false, ..Default::default() };
        let mut e = BatteryEstimator::default();
        // Left drains 1 %/min; right has sat on 80 % so far.
        for i in 0..=120 {
            let t = i as f64 * 5.0;
            e.update(t, &[hand(1, "Left hand", 0.9 - t as f32 / 6000.0), hand(2, "Right hand", 0.8)]);
        }
        let right = hand(2, "Right hand", 0.8);
        let est = e.estimate(&right).expect("borrowed estimate");
        assert!((est.secs - 0.8 * 6000.0).abs() < 300.0, "{}", est.secs);
        // The headset never borrows from a controller.
        e.update(605.0, &[hand(1, "Left hand", 0.8), hand(2, "Right hand", 0.8), BatteryReading { id: 0, label: "HMD".into(), fraction: 0.7, ..Default::default() }]);
        assert!(e.estimate(&BatteryReading { id: 0, label: "HMD".into(), fraction: 0.7, ..Default::default() }).is_none());
    }

    #[test]
    fn estimate_needs_history_then_tracks_drain() {
        let mut e = BatteryEstimator::default();
        // 1 % per minute, sampled every 5 s.
        let mut last = rd(0, 1.0, false);
        for i in 0..=120 {
            let t = i as f64 * 5.0;
            last = rd(0, 1.0 - (t / 60.0) as f32 * 0.01, false);
            e.update(t, std::slice::from_ref(&last));
            if t < EST_MIN_SPAN_S {
                assert!(e.estimate(&last).is_none(), "too early at {t}s");
            }
        }
        // At 90 %, 1 %/min -> ~90 minutes left.
        let est = e.estimate(&last).expect("estimate after 10 min");
        assert!(!est.charging);
        assert!((est.secs / 60.0 - 90.0).abs() < 2.0, "{}", est.secs / 60.0);
    }

    /// Owner (Steam Frame): 100 % for 14 minutes after coming off the
    /// charger, then 1 % every 80 s. The flat start isn't drain: about
    /// 2 h left at 95 %, not 8.
    #[test]
    fn a_full_plateau_is_not_counted_as_drain() {
        let mut e = BatteryEstimator::default();
        let mut t = 0.0;
        while t < 14.0 * 60.0 {
            e.update(t, &[rd(0, 1.0, false)]);
            t += 5.0;
        }
        let start = t;
        let mut last = rd(0, 1.0, false);
        while t < start + 5.0 * 80.0 {
            let pct = 100.0 - ((t - start) / 80.0).floor() - 1.0;
            last = rd(0, (pct / 100.0) as f32, false);
            e.update(t, std::slice::from_ref(&last));
            t += 5.0;
        }
        let h = e.estimate(&last).expect("estimate").secs / 3600.0;
        assert!((1.6..2.6).contains(&h), "{h} h");
    }

    /// Long-lasting controllers: 4 %/h, whole-percent readings that
    /// bounce 1 % up and down. An estimate shows within about half an
    /// hour, and it's in the right range.
    #[test]
    fn a_slow_drain_still_gets_an_estimate() {
        let mut e = BatteryEstimator::default();
        let mut first = None;
        let mut last = rd(0, 0.78, false);
        for i in 0..=720 {
            let t = i as f64 * 5.0;
            let true_pct = 78.0 - 4.0 * t / 3600.0;
            let bounce = if i % 3 == 0 { 0.6 } else { 0.0 };
            last = rd(0, ((true_pct + bounce).floor() / 100.0) as f32, false);
            e.update(t, std::slice::from_ref(&last));
            if first.is_none() && e.estimate(&last).is_some() {
                first = Some(t);
            }
        }
        let first = first.expect("no estimate in an hour");
        assert!(first <= 40.0 * 60.0, "first estimate after {} min", first / 60.0);
        // 74 % at 4 %/h: about 18.5 h.
        let h = e.estimate(&last).unwrap().secs / 3600.0;
        assert!((14.0..24.0).contains(&h), "{h} h");
    }

    #[test]
    fn plugging_in_resets_and_reports_time_to_full() {
        let mut e = BatteryEstimator::default();
        for i in 0..60 {
            e.update(i as f64 * 5.0, &[rd(0, 0.5 - i as f32 * 0.001, false)]);
        }
        e.update(300.0, &[rd(0, 0.44, true)]);
        assert!(e.estimate(&rd(0, 0.44, true)).is_none(), "history restarted");
        let mut r = rd(0, 0.44, true);
        for i in 1..=60 {
            r = rd(0, 0.44 + i as f32 * 0.002, true); // +2.4 %/min
            e.update(300.0 + i as f64 * 5.0, std::slice::from_ref(&r));
        }
        let est = e.estimate(&r).unwrap();
        assert!(est.charging);
        assert!((est.secs / 60.0 - (1.0 - 0.56) / 0.024).abs() < 1.0);
    }

    fn tracker(id: u32, serial: &str, f: f32, charging: bool) -> BatteryReading {
        BatteryReading { id, label: "Tracker · VIVE Tracker".into(), serial: serial.into(), fraction: f, charging, ..Default::default() }
    }

    /// Owner's log: a tracker on a strap battery flips "55 %" / "55 %
    /// charging" every minute or two. That's no plug-in: the estimate
    /// carries on.
    #[test]
    fn a_flapping_charging_flag_keeps_the_history() {
        let mut e = BatteryEstimator::default();
        // Draining 1 %/min, the flag flicking on for 30 s every 3 minutes.
        for i in 0..=240 {
            let t = i as f64 * 5.0;
            let flick = (i % 36) < 6 && i > 0;
            e.update(t, &[tracker(5, "LHR-A", 0.9 - t as f32 / 6000.0, flick)]);
        }
        let est = e.estimate(&tracker(5, "LHR-A", 0.7, false)).expect("estimate despite the flicker");
        assert!((est.secs - 0.7 * 6000.0).abs() < 400.0, "{}", est.secs);
    }

    /// Owner's log: a tracker lost its dongle link ten times in a minute.
    #[test]
    fn a_short_dropout_keeps_the_history() {
        let mut e = BatteryEstimator::default();
        for i in 0..=120 {
            let t = i as f64 * 5.0;
            e.update(t, &[tracker(5, "LHR-A", 0.9 - t as f32 / 6000.0, false)]);
        }
        // Gone for a minute, back under another index.
        e.update(660.0, &[]);
        e.update(665.0, &[tracker(9, "LHR-A", 0.79, false)]);
        assert!(e.estimate(&tracker(9, "LHR-A", 0.79, false)).is_some());
        // Gone for longer than KEEP_MISSING_S: history dropped (the rate
        // it learned stays).
        e.update(665.0 + KEEP_MISSING_S + 1.0, &[]);
        assert!(e.hist.is_empty());
        assert!(e.rates.contains_key("LHR-A"));
    }

    /// A strap battery runs out: the tracker's own battery takes over at
    /// 100 %. Its drain rate from last time gives the playtime at once.
    #[test]
    fn a_remembered_rate_gives_playtime_straight_away() {
        let mut e = BatteryEstimator::default();
        // Last session: 20 %/h for half an hour.
        for i in 0..=360 {
            let t = i as f64 * 5.0;
            e.update(t, &[tracker(5, "LHR-A", 0.9 - t as f32 * 0.2 / 3600.0, false)]);
        }
        let saved = e.save(1800.0, &[tracker(5, "LHR-A", 0.8, false)]);
        assert!(saved.contains("#rate\tLHR-A\t"), "{saved}");
        // Next session, a day later: on the strap, then the strap is empty.
        let mut e2 = BatteryEstimator::default();
        e2.restore(&saved, 86_400.0);
        for i in 0..=30 {
            e2.update(i as f64 * 5.0, &[tracker(2, "LHR-A", 1.0, true)]);
        }
        assert!(e2.estimate(&tracker(2, "LHR-A", 1.0, true)).is_none(), "on strap power");
        for i in 31..=60 {
            e2.update(i as f64 * 5.0, &[tracker(2, "LHR-A", 1.0, false)]);
        }
        let est = e2.estimate(&tracker(2, "LHR-A", 1.0, false)).expect("playtime from last time's rate");
        assert!((est.secs / 3600.0 - 5.0).abs() < 0.3, "{}", est.secs / 3600.0);
        // Another tracker of that model, never seen before, borrows it.
        e2.update(400.0, &[tracker(2, "LHR-A", 1.0, false), tracker(3, "LHR-B", 0.6, false)]);
        let b = e2.estimate(&tracker(3, "LHR-B", 0.6, false)).expect("borrowed from its twin");
        assert!((b.secs / 3600.0 - 3.0).abs() < 0.3, "{}", b.secs / 3600.0);
    }

    /// Several trackers of one model share a label: their serials keep
    /// them apart, so each history survives a restart.
    #[test]
    fn trackers_of_one_model_are_saved_by_serial() {
        let mut e = BatteryEstimator::default();
        for i in 0..=60 {
            let t = i as f64 * 10.0;
            e.update(t, &[tracker(1, "LHR-A", 0.9 - t as f32 / 6000.0, false), tracker(2, "LHR-B", 0.5 - t as f32 / 3000.0, false)]);
        }
        let saved = e.save(600.0, &[tracker(1, "LHR-A", 0.8, false), tracker(2, "LHR-B", 0.3, false)]);
        let mut e2 = BatteryEstimator::default();
        e2.restore(&saved, 10.0);
        e2.update(1.0, &[tracker(4, "LHR-B", 0.3, false), tracker(5, "LHR-A", 0.8, false)]);
        let a = e2.estimate(&tracker(5, "LHR-A", 0.8, false)).unwrap();
        let b = e2.estimate(&tracker(4, "LHR-B", 0.3, false)).unwrap();
        assert!((a.secs - 0.8 * 6000.0).abs() < 300.0, "{}", a.secs);
        assert!((b.secs - 0.3 * 3000.0).abs() < 150.0, "{}", b.secs);
    }

    /// Owner: a third tracker SteamVR gives no level for. Listed as "–",
    /// never low, never estimated, nothing sent over OSC.
    #[test]
    fn an_unknown_level_is_shown_but_never_used() {
        let t = BatteryReading { id: 7, label: "Tracker · VIVE Tracker 3.0".into(), unknown: true, ..Default::default() };
        let other = BatteryReading { id: 8, label: t.label.clone(), fraction: 0.9, ..Default::default() };
        assert_eq!(t.level_text(), "–");
        assert!(!t.is_low(20));
        let mut e = BatteryEstimator::default();
        for i in 0..=200 {
            let o = BatteryReading { fraction: 0.9 - i as f32 * 0.001, ..other.clone() };
            e.update(i as f64 * 5.0, &[t.clone(), o]);
        }
        assert!(e.estimate(&t).is_none(), "borrowed a sibling's rate");
        assert!(LowBatteryWatch::default().update(std::slice::from_ref(&t), 20).is_empty());
    }

    fn left_hand(f: f32) -> BatteryReading {
        BatteryReading { id: 2, label: "Left hand".into(), serial: "LHR-L".into(), fraction: f, ..Default::default() }
    }

    /// Polls every 5 s from `t` for `secs`, with the controller on or off.
    fn run(e: &mut BatteryEstimator, t: &mut f64, secs: f64, level: Option<f32>) {
        let end = *t + secs;
        while *t < end {
            let hmd = BatteryReading { id: 9, label: "HMD".into(), fraction: 0.9, ..Default::default() };
            let all: Vec<_> = level.map(left_hand).into_iter().chain([hmd]).collect();
            e.update(*t, &all);
            *t += 5.0;
        }
    }

    /// Owner's log, 1 Jan 2027: off at 16 %, back on, off after 77, 27
    /// and 37 s, while RSOverlay promised another hour.
    #[test]
    fn a_battery_that_gives_out_early_is_learned() {
        let (mut e, mut t) = (BatteryEstimator::default(), 0.0);
        e.restore("#rate\tLHR-L\tcontroller\t3.84e-5\n", 0.0);
        run(&mut e, &mut t, 60.0, Some(0.16));
        assert!(e.estimate(&left_hand(0.16)).unwrap().secs > 3600.0);
        run(&mut e, &mut t, 21.0, None);
        assert_eq!(e.empty_at(&left_hand(0.15)), 0.0, "off once: you may have done that");
        run(&mut e, &mut t, 77.0, Some(0.15));
        run(&mut e, &mut t, 15.0, None);
        assert_eq!(e.empty_at(&left_hand(0.15)), 0.15);
        run(&mut e, &mut t, 27.0, Some(0.15));
        assert!(e.estimate(&left_hand(0.15)).unwrap().secs < 60.0);

        // Next day, charged: time and warning count down to 15 %.
        let mut e2 = BatteryEstimator::default();
        e2.restore(&e.save(t, &[left_hand(0.15)]), 86_400.0);
        e2.update(0.0, &[left_hand(0.35)]);
        let secs = e2.estimate(&left_hand(0.35)).unwrap().secs;
        assert!((secs - 0.20 / 3.84e-5).abs() < 60.0, "{secs}");
        let mut w = LowBatteryWatch::default();
        assert!(w.check(&[left_hand(0.35)], 20, |r| e2.empty_at(r)).is_empty());
        let n = w.check(&[left_hand(0.30)], 20, |r| e2.empty_at(r));
        assert_eq!(n.len(), 1);
        assert!(n[0].content.contains("30%") && n[0].content.contains("15%"), "{}", n[0].content);

        // A new battery runs on past it: forgotten again.
        let mut t = 10.0;
        run(&mut e2, &mut t, UNLEARN_S + 10.0, Some(0.14));
        assert_eq!(e2.empty_at(&left_hand(0.14)), 0.0);
    }

    #[test]
    fn other_dropouts_dont_teach_an_empty_level() {
        // Radio blips on a low battery.
        let (mut e, mut t) = (BatteryEstimator::default(), 0.0);
        for _ in 0..10 {
            run(&mut e, &mut t, 10.0, Some(0.2));
            run(&mut e, &mut t, 5.0, None);
        }
        assert!(e.empties.is_empty());
        // Turned off and on with a good battery.
        let (mut e, mut t) = (BatteryEstimator::default(), 0.0);
        for _ in 0..3 {
            run(&mut e, &mut t, 60.0, Some(0.6));
            run(&mut e, &mut t, 30.0, None);
        }
        assert!(e.empties.is_empty());
        // Both controllers off at once: SteamVR did that.
        let mut e = BatteryEstimator::default();
        let right = BatteryReading { id: 4, label: "Right hand".into(), serial: "LHR-R".into(), ..left_hand(0.2) };
        for i in 0..60 {
            let on = (i / 6) % 2 == 0;
            e.update(f64::from(i) * 5.0, if on { vec![left_hand(0.2), right.clone()] } else { vec![] }.as_slice());
        }
        assert!(e.empties.is_empty());
    }

    #[test]
    fn duration_format() {
        assert_eq!(format_duration(20.0), "<1m");
        assert_eq!(format_duration(45.0 * 60.0), "45m");
        assert_eq!(format_duration(125.0 * 60.0), "2h 05m");
    }

    #[test]
    fn devices_tracked_independently() {
        let mut w = LowBatteryWatch::default();
        let n = w.update(&[r(0, 0.1, false), r(63, 0.1, false), r(64, 0.1, false)], 20);
        // Index 64 is out of OpenVR's range and ignored rather than wrapping.
        assert_eq!(n.len(), 2);
    }
}
