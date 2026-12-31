//! Motion primitives — easing + a global "reduce motion" switch.
//!
//! Cost model: every animation here is a scalar interpolated on the CPU
//! and applied as a position offset or vertex-colour alpha. No offscreen
//! layers, no extra render passes; egui only schedules extra frames while
//! a value is actually moving.

use std::sync::atomic::{AtomicBool, Ordering};

static REDUCE: AtomicBool = AtomicBool::new(false);

/// Standard durations (seconds). Short on purpose: in VR, long UI
/// motion reads as lag rather than polish.
pub const FAST: f32 = 0.12;
pub const MEDIUM: f32 = 0.18;
pub const SLOW: f32 = 0.40;

pub fn set_reduce_motion(on: bool) {
    REDUCE.store(on, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCE.load(Ordering::Relaxed)
}

/// Duration honouring the reduce-motion switch.
pub fn dur(secs: f32) -> f32 {
    if reduced() {
        0.0
    } else {
        secs
    }
}

/// Cubic ease-out: fast start, gentle settle.
pub fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Eased 0→1 progress of an animation that started at `start` (egui
/// input time, seconds). Requests a repaint while still running.
pub fn progress(ctx: &egui::Context, start: f64, secs: f32) -> f32 {
    let secs = dur(secs);
    if secs <= 0.0 {
        return 1.0;
    }
    let t = ((ctx.input(|i| i.time) - start) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease_out(t)
}

/// Animate a value towards `target` (linear in time, `secs` for a full
/// unit change), honouring reduce-motion.
pub fn value(ctx: &egui::Context, id: egui::Id, target: f32, secs: f32) -> f32 {
    ctx.animate_value_with_time(id, target, dur(secs))
}

/// 0→1 hover/active blend for an element.
pub fn toggle(ctx: &egui::Context, id: egui::Id, on: bool, secs: f32) -> f32 {
    ctx.animate_bool_with_time(id, on, dur(secs))
}

/// Where an element that changes place is right now, and how long it has
/// been on screen (s; endless with reduce-motion or on a panel's very
/// first frame, so nothing animates then).
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: f64,
    born: f64,
    frame: u64,
}

/// Follow `target` with an eased move over `secs`. An element that wasn't
/// drawn last frame starts at its target instead of flying in from where
/// it once was. Returns (position, age).
pub fn glide(ctx: &egui::Context, id: egui::Id, target: f32, secs: f32) -> (f32, f32) {
    let (now, frame) = (ctx.input(|i| i.time), ctx.frame_nr());
    if reduced() {
        ctx.data_mut(|d| d.insert_temp(id, Glide { from: target, to: target, start: now, born: f64::NEG_INFINITY, frame }));
        return (target, f32::INFINITY);
    }
    let at = |g: &Glide| g.from + (g.to - g.from) * ease_out((now - g.start) as f32 / secs);
    let mut g = match ctx.data(|d| d.get_temp::<Glide>(id)).filter(|g| g.frame + 1 >= frame) {
        Some(g) => g,
        None => Glide { from: target, to: target, start: now, born: if frame == 0 { f64::NEG_INFINITY } else { now }, frame },
    };
    if (g.to - target).abs() > 0.01 {
        g = Glide { from: at(&g), to: target, start: now, ..g };
    }
    g.frame = frame;
    ctx.data_mut(|d| d.insert_temp(id, g));
    if now - g.start < f64::from(secs) {
        ctx.request_repaint();
    }
    (at(&g), (now - g.born) as f32)
}

/// Opacity of an element `age` s old that starts to appear after `delay`.
pub fn fade_in(ctx: &egui::Context, age: f32, delay: f32) -> f32 {
    if age < delay + MEDIUM {
        ctx.request_repaint();
    }
    ease_out((age - delay) / MEDIUM)
}

/// Where the shapes `ui` draws next begin: see [`restyle`].
pub fn mark(ui: &egui::Ui) -> usize {
    ui.ctx().graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.all_entries().len()))
}

/// Fade and move shapes `from..to` that `ui` has already drawn, as one
/// group. Costs nothing once `alpha` is 1 and there's no offset.
pub fn restyle(ui: &egui::Ui, from: usize, to: usize, alpha: f32, offset: egui::Vec2) {
    if alpha >= 1.0 && offset == egui::Vec2::ZERO {
        return;
    }
    let alpha = alpha.clamp(0.0, 1.0);
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        let shapes: Vec<_> = list.all_entries().skip(from).take(to.saturating_sub(from)).cloned().collect();
        for (i, mut c) in shapes.into_iter().enumerate() {
            egui::epaint::shape_transform::adjust_colors(&mut c.shape, &|col| {
                // Placeholders take the text's fallback colour, faded too.
                if *col != egui::Color32::PLACEHOLDER {
                    *col = col.gamma_multiply(alpha);
                }
            });
            c.shape.translate(offset);
            let clip = c.clip_rect.union(c.clip_rect.translate(offset));
            list.set(egui::layers::ShapeIdx(from + i), clip, c.shape);
        }
    });
}

/// Linear colour blend in premultiplied space.
pub fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_endpoints_and_monotonic() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert_eq!(ease_out(2.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=20 {
            let v = ease_out(i as f32 / 20.0);
            assert!(v >= prev);
            prev = v;
        }
        // Ease-out front-loads: halfway in time is well past halfway.
        assert!(ease_out(0.5) > 0.8);
    }

    /// One frame at `t` with an element at `x` (None: not drawn).
    fn glide_frame(ctx: &egui::Context, t: f64, x: Option<f32>) -> Option<(f32, f32)> {
        let mut out = None;
        let _ = ctx.run(egui::RawInput { time: Some(t), ..Default::default() }, |ctx| out = x.map(|x| glide(ctx, egui::Id::new("g"), x, 0.2)));
        out
    }

    #[test]
    fn glide_moves_smoothly_and_new_elements_dont_fly_in() {
        let ctx = egui::Context::default();
        let (x, age) = glide_frame(&ctx, 1.0, Some(10.0)).unwrap();
        assert_eq!((x, age), (10.0, f32::INFINITY), "first frame: in place, not appearing");
        assert_eq!(glide_frame(&ctx, 1.1, Some(110.0)).unwrap().0, 10.0, "starts from where it was");
        let mid = glide_frame(&ctx, 1.2, Some(110.0)).unwrap().0;
        assert!(mid > 10.0 && mid < 110.0, "{mid}");
        assert_eq!(glide_frame(&ctx, 1.31, Some(110.0)).unwrap().0, 110.0);
        // Gone for a while, back elsewhere: appears there.
        glide_frame(&ctx, 1.4, None);
        glide_frame(&ctx, 1.5, None);
        assert_eq!(glide_frame(&ctx, 1.6, Some(50.0)).unwrap(), (50.0, 0.0));
    }

    #[test]
    fn restyle_fades_and_moves_only_its_own_shapes() {
        let ctx = egui::Context::default();
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                let r = egui::Rect::from_min_size(egui::pos2(5.0, 5.0), egui::vec2(10.0, 10.0));
                ui.painter().rect_filled(r, 0.0, egui::Color32::WHITE);
                let from = mark(ui);
                ui.painter().rect_filled(r, 0.0, egui::Color32::WHITE);
                restyle(ui, from, mark(ui), 0.0, egui::vec2(0.0, 7.0));
            });
        });
        let rects: Vec<_> = out.shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { Some((r.rect.top(), r.fill)) } else { None }).collect();
        // (The first one is the panel's own empty background.)
        assert_eq!(rects[1..], [(5.0, egui::Color32::WHITE), (12.0, egui::Color32::TRANSPARENT)]);
    }

    #[test]
    fn mix_endpoints() {
        let a = egui::Color32::BLACK;
        let b = egui::Color32::WHITE;
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5).r(), 128);
    }

    #[test]
    fn reduce_motion_zeroes_durations() {
        set_reduce_motion(true);
        assert_eq!(dur(SLOW), 0.0);
        set_reduce_motion(false);
        assert_eq!(dur(SLOW), SLOW);
    }
}
