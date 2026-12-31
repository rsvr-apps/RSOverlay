//! When tooltips appear. egui waits until the pointer hasn't moved at all
//! for a moment, which a laser in a hand never does, so in VR they never
//! came. Here the pointer may tremble: staying near one spot is enough.

/// How far the pointer may wander and still count as resting, points.
const WANDER: f32 = 14.0;
/// How long it rests before tooltips may appear, seconds.
const REST_S: f64 = 0.35;

#[derive(Clone, Copy)]
struct Rest {
    at: egui::Pos2,
    since: f64,
}

/// Call at the start of every frame, before the UI is built.
pub fn begin_frame(ctx: &egui::Context) {
    let id = egui::Id::new("rso-tooltip-rest");
    let (now, pos, down) = ctx.input(|i| (i.time, i.pointer.latest_pos(), i.pointer.any_down()));
    let left = match pos.filter(|_| !down) {
        Some(p) => {
            let rest = ctx.data(|d| d.get_temp::<Rest>(id)).filter(|r| r.at.distance(p) <= WANDER).unwrap_or(Rest { at: p, since: now });
            ctx.data_mut(|d| d.insert_temp(id, rest));
            REST_S - (now - rest.since)
        }
        None => {
            ctx.data_mut(|d| d.remove::<Rest>(id));
            f64::INFINITY
        }
    };
    if left > 0.0 && left.is_finite() {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    // egui's own wait: none once we say so, forever until then.
    let delay = if left <= 0.0 { 0.0 } else { f32::INFINITY };
    let style = ctx.style().interaction.clone();
    if style.tooltip_delay != delay || style.show_tooltips_only_when_still {
        ctx.style_mut(|s| {
            s.interaction.tooltip_delay = delay;
            s.interaction.show_tooltips_only_when_still = false;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a wide button with a tooltip at 90 fps; the pointer is where
    /// `at` says, after moving in from outside the button (egui counts a
    /// pointer that never moved as still forever, so the very first touch
    /// of a panel may show a tooltip at once). True if the tooltip was
    /// open at the end.
    fn opens(secs: f32, at: impl Fn(f32) -> egui::Pos2) -> bool {
        let ctx = egui::Context::default();
        let mut open = false;
        const LEAD_IN: u32 = 10;
        for i in 0..LEAD_IN + (secs * 90.0) as u32 {
            let t = (i as f32 - LEAD_IN as f32) / 90.0;
            let pos = if i < LEAD_IN { egui::pos2(100.0, 300.0 - 10.0 * i as f32) } else { at(t) };
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))),
                time: Some(1.0 + f64::from(t)),
                events: vec![egui::Event::PointerMoved(pos)],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                begin_frame(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = ui.interact(egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(500.0, 60.0)), egui::Id::new("b"), egui::Sense::click());
                    open = r.on_hover_text("what it does").is_tooltip_open();
                });
            });
        }
        open
    }

    #[test]
    fn a_trembling_laser_gets_its_tooltip() {
        assert!(opens(1.0, |t| egui::pos2(100.0 + 5.0 * (t * 50.0).sin(), 50.0 + 4.0 * (t * 37.0).cos())));
    }

    #[test]
    fn passing_over_or_a_short_stop_shows_none() {
        assert!(!opens(1.0, |t| egui::pos2(40.0 + 400.0 * t, 50.0)));
        assert!(!opens(0.25, |_| egui::pos2(100.0, 50.0)));
    }
}
