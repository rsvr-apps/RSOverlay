//! Stand-in window contents for the VR preview scenes. Real captures
//! would put whatever is on the user's desktop into screenshots, so the
//! preview paints a few generic, unbranded "apps" instead: an editor,
//! notes, a chat, a game guide and two whole desktops.

use egui::{pos2, vec2, Color32, FontId, Rect};
use rsoverlay_ui::theme;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MockApp {
    Editor,
    Notes,
    Guide,
    Chat,
    /// Whole monitors: a chat with a music player, and a 3D editor.
    DesktopChat,
    DesktopWorld,
}

const KW: Color32 = Color32::from_rgb(0xC6, 0x9C, 0xE6);
const TY: Color32 = Color32::from_rgb(0x7D, 0xD3, 0xC0);
const FN: Color32 = Color32::from_rgb(0x82, 0xB1, 0xFF);
const ST: Color32 = Color32::from_rgb(0xB2, 0xD9, 0x7C);
const CM: Color32 = Color32::from_rgb(0x6B, 0x6B, 0x75);
const TX: Color32 = Color32::from_rgb(0xD8, 0xD8, 0xDE);
const NU: Color32 = Color32::from_rgb(0xE6, 0xB3, 0x5C);

impl MockApp {
    pub fn title(self) -> &'static str {
        match self {
            Self::Editor => "Editor: panel.rs",
            Self::Notes => "Notes: sprint plan",
            Self::Guide => "Guide: Act III bosses",
            Self::Chat => "Chat: Lake crew",
            Self::DesktopChat => "Screen 1",
            Self::DesktopWorld => "Screen 2",
        }
    }

    pub fn paint(self, ui: &egui::Ui, r: Rect) {
        let p = ui.painter_at(r);
        p.rect_filled(r, 10.0, Color32::from_rgb(0x0E, 0x0E, 0x11));
        p.rect_stroke(r, 10.0, egui::Stroke::new(1.0_f32, theme::stroke_card()));
        match self {
            Self::Editor => editor(&p, r),
            Self::Notes => notes(&p, r),
            Self::Guide => guide(&p, r),
            Self::Chat => chat(&p, r),
            Self::DesktopChat => desktop_chat(ui, r),
            Self::DesktopWorld => desktop_world(&p, r),
        }
    }
}

fn spans(p: &egui::Painter, at: egui::Pos2, parts: &[(&str, Color32)], font: &FontId) {
    let mut x = at.x;
    for (t, c) in parts {
        let g = p.layout_no_wrap(t.to_string(), font.clone(), *c);
        let w = g.size().x;
        p.galley(pos2(x, at.y), g, *c);
        x += w;
    }
}

fn editor(p: &egui::Painter, r: Rect) {
    // Tab strip.
    let tabs = Rect::from_min_size(r.min, vec2(r.width(), 60.0));
    p.rect_filled(tabs, egui::Rounding { nw: 10.0, ne: 10.0, sw: 0.0, se: 0.0 }, Color32::from_rgb(0x15, 0x15, 0x19));
    let mut x = r.left() + 12.0;
    for (i, t) in ["panel.rs", "layout.rs", "Cargo.toml"].iter().enumerate() {
        let g = p.layout_no_wrap(t.to_string(), FontId::proportional(24.0), if i == 0 { TX } else { CM });
        let w = g.size().x + 28.0;
        let tab = Rect::from_min_size(pos2(x, tabs.top() + 6.0), vec2(w, 52.0));
        if i == 0 {
            p.rect_filled(tab, egui::Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 }, Color32::from_rgb(0x0E, 0x0E, 0x11));
        }
        p.galley(tab.center() - g.size() / 2.0, g, TX);
        x += w + 4.0;
    }
    let f = FontId::monospace(25.6);
    let lines: &[&[(&str, Color32)]] = &[
        &[("/// Fade panels you're not looking at.", CM)],
        &[("pub fn ", KW), ("in_view", FN), ("(head: &", TX), ("Affine3A", TY), (", panel: &", TX), ("Affine3A", TY), (", clip: ", TX), ("f32", TY), (") -> ", TX), ("bool", TY), (" {", TX)],
        &[("    let ", KW), ("to_panel = (panel.translation - head.translation).", TX), ("normalize_or_zero", FN), ("();", TX)],
        &[("    let ", KW), ("normal = panel.matrix3.z_axis;", TX)],
        &[("    let ", KW), ("cos = -to_panel.", TX), ("dot", FN), ("(normal);", TX)],
        &[("    cos >= clip.", TX), ("to_radians", FN), ("().", TX), ("cos", FN), ("()", TX)],
        &[("}", TX)],
        &[("", TX)],
        &[("#[test]", NU)],
        &[("fn ", KW), ("edge_on_panels_hide", FN), ("() {", TX)],
        &[("    let ", KW), ("head = ", TX), ("Affine3A", TY), ("::", TX), ("IDENTITY", NU), (";", TX)],
        &[("    let ", KW), ("side = ", TX), ("Affine3A", TY), ("::", TX), ("from_rotation_y", FN), ("(", TX), ("80f32", NU), (".", TX), ("to_radians", FN), ("());", TX)],
        &[("    assert!", FN), ("(!", TX), ("in_view", FN), ("(&head, &side, ", TX), ("60.0", NU), ("));", TX)],
        &[("}", TX)],
        &[("", TX)],
        &[("// TODO: ", CM), ("hysteresis so panels don't flicker at the edge", ST)],
    ];
    let mut y = tabs.bottom() + 16.0;
    for (n, line) in lines.iter().enumerate() {
        if y > r.bottom() - 24.0 {
            break;
        }
        let num = p.layout_no_wrap(format!("{:>3}", n + 41), f.clone(), CM);
        p.galley(pos2(r.left() + 14.0, y), num, CM);
        if n == 4 {
            p.rect_filled(Rect::from_min_size(pos2(r.left() + 60.0, y - 3.0), vec2(r.width() - 90.0, 38.0)), 4.0, Color32::from_rgb(0x1A, 0x1A, 0x20));
        }
        spans(p, pos2(r.left() + 92.0, y), line, &f);
        y += 41.6;
    }
}

fn notes(p: &egui::Painter, r: Rect) {
    let x = r.left() + 26.0;
    let mut y = r.top() + 22.0;
    p.text(pos2(x, y), egui::Align2::LEFT_TOP, "Sprint plan", FontId::proportional(48.0), TX);
    y += 80.0;
    p.text(pos2(x, y), egui::Align2::LEFT_TOP, "Week 48 · VR overlay", FontId::proportional(25.6), CM);
    y += 64.0;
    let items: &[(bool, &str)] = &[
        (true, "Wrist toolbar: compact + More"),
        (true, "Dock + close on every panel"),
        (false, "Focus mode: dim everything else"),
        (false, "Work layout preset"),
        (false, "Resize windows from VR"),
        (false, "Multi-monitor wall"),
    ];
    for (done, t) in items {
        let b = Rect::from_min_size(pos2(x, y + 2.0), vec2(28.0, 28.0));
        p.rect_stroke(b, 4.0, egui::Stroke::new(1.5_f32, if *done { TY } else { CM }));
        if *done {
            p.line_segment([b.left_center() + vec2(4.0, 0.0), b.center_bottom() - vec2(1.0, 5.0)], egui::Stroke::new(2.0_f32, TY));
            p.line_segment([b.center_bottom() - vec2(1.0, 5.0), b.right_top() + vec2(-3.0, 4.0)], egui::Stroke::new(2.0_f32, TY));
        }
        p.text(pos2(x + 48.0, y), egui::Align2::LEFT_TOP, *t, FontId::proportional(30.4), if *done { CM } else { TX });
        y += 60.8;
    }
    y += 22.4;
    p.text(pos2(x, y), egui::Align2::LEFT_TOP, "Notes", FontId::proportional(35.2), TX);
    y += 60.8;
    for t in ["Panels idle at 5 fps when you look away.", "Keyboard: real key hold, no auto-repeat by default."] {
        p.text(pos2(x, y), egui::Align2::LEFT_TOP, format!("•  {t}"), FontId::proportional(27.2), TX);
        y += 48.0;
    }
}

fn guide(p: &egui::Painter, r: Rect) {
    let x = r.left() + 26.0;
    let mut y = r.top() + 22.0;
    p.text(pos2(x, y), egui::Align2::LEFT_TOP, "The Hollow Warden", FontId::proportional(48.0), TX);
    y += 76.8;
    p.text(pos2(x, y), egui::Align2::LEFT_TOP, "Act III · optional boss · recommended level 42", FontId::proportional(25.6), CM);
    y += 64.0;
    for (h, body) in [
        ("Phase 1", "Stay at mid range. The sweep has a long wind-up: dodge through it, not away."),
        ("Phase 2 (below 60%)", "Adds spawn from the pillars. Clear them first; the boss heals while they live."),
        ("Phase 3 (below 25%)", "Arena floods. Stand on the raised stones; frost damage is doubled in water."),
        ("Drops", "Warden's Lantern (12%), Hollow Plate set, 3,400 gold."),
    ] {
        p.text(pos2(x, y), egui::Align2::LEFT_TOP, h, FontId::proportional(32.0), NU);
        y += 48.0;
        let g = p.layout(body.to_string(), FontId::proportional(27.2), TX, r.width() - 60.0);
        let h = g.size().y;
        p.galley(pos2(x, y), g, TX);
        y += h + 34.0;
    }
}

/// A made-up group chat.
fn chat(p: &egui::Painter, r: Rect) {
    let side = Rect::from_min_size(r.min, vec2(if r.width() < 1000.0 { 236.0 } else { 300.0 }, r.height()));
    p.rect_filled(side, egui::Rounding { nw: 10.0, sw: 10.0, ne: 0.0, se: 0.0 }, Color32::from_rgb(0x15, 0x15, 0x19));
    for (i, t) in ["Lake crew", "World builders", "Movie night", "Avatars", "Photos"].iter().enumerate() {
        let row = Rect::from_min_size(side.min + vec2(12.0, 18.0 + i as f32 * 58.0), vec2(side.width() - 24.0, 50.0));
        if i == 0 {
            p.rect_filled(row, 8.0, Color32::from_rgb(0x24, 0x24, 0x2B));
        }
        p.text(row.left_center() + vec2(16.0, 0.0), egui::Align2::LEFT_CENTER, format!("#  {t}"), FontId::proportional(24.0), if i == 0 { TX } else { CM });
    }
    let x = side.right() + 30.0;
    let mut y = r.top() + 24.0;
    for (who, color, at, text) in [
        ("Mika", TY, "8:12 PM", "the new lake world is up!"),
        ("Jun", NU, "8:14 PM", "on my way, just charging my trackers"),
        ("Ren", KW, "8:19 PM", "saved you both a spot on the jetty"),
        ("Mika", TY, "8:21 PM", "the stars look so good in the water"),
        ("Jun", NU, "8:23 PM", "ok I'm in, where are you?"),
    ] {
        if y + 90.0 > r.bottom() - 80.0 {
            break;
        }
        p.circle_filled(pos2(x + 28.0, y + 34.0), 27.0, color.gamma_multiply(0.35));
        p.text(pos2(x + 28.0, y + 34.0), egui::Align2::CENTER_CENTER, &who[..1], FontId::proportional(28.0), color);
        let name = p.text(pos2(x + 74.0, y), egui::Align2::LEFT_TOP, who, FontId::proportional(28.0), color);
        p.text(name.right_center() + vec2(14.0, 1.0), egui::Align2::LEFT_CENTER, at, FontId::proportional(20.0), CM);
        p.text(pos2(x + 74.0, y + 36.0), egui::Align2::LEFT_TOP, text, FontId::proportional(if r.width() < 1000.0 { 25.0 } else { 30.0 }), TX);
        y += 104.0;
    }
    let field = Rect::from_min_max(pos2(x, r.bottom() - 74.0), pos2(r.right() - 24.0, r.bottom() - 20.0));
    p.rect_stroke(field, 8.0, egui::Stroke::new(1.0_f32, theme::stroke_card()));
    p.text(field.left_center() + vec2(18.0, 0.0), egui::Align2::LEFT_CENTER, "Message # Lake crew", FontId::proportional(25.0), CM);
}

/// Wallpaper and taskbar; returns the space for windows.
fn desktop(p: &egui::Painter, r: Rect, lit: usize) -> Rect {
    let (top, bottom) = (Color32::from_rgb(0x2B, 0x1F, 0x4D), Color32::from_rgb(0x8A, 0x3E, 0x63));
    let mut m = egui::Mesh::default();
    for (at, c) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), bottom), (r.left_bottom(), bottom)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
    for (x, h, c) in [(0.16, 210.0, 0x3A), (0.42, 290.0, 0x33), (0.68, 240.0, 0x3A), (0.90, 320.0, 0x2C)] {
        let base = pos2(r.left() + r.width() * x, r.bottom());
        p.add(egui::Shape::convex_polygon(vec![base - vec2(330.0, 0.0), base - vec2(0.0, h), base + vec2(330.0, 0.0)], Color32::from_rgb(c, 0x1C, c + 0x12), egui::Stroke::NONE));
    }
    let bar = Rect::from_min_max(pos2(r.left(), r.bottom() - 46.0), r.max);
    p.rect_filled(bar, 0.0, Color32::from_rgb(0x12, 0x10, 0x18));
    for (i, c) in [FN, TY, NU, KW, ST].into_iter().enumerate() {
        let icon = Rect::from_center_size(bar.center() + vec2((i as f32 - 2.0) * 50.0, -1.0), vec2(28.0, 28.0));
        p.rect_filled(icon, 7.0, c.gamma_multiply(0.85));
        if i == lit {
            p.rect_filled(Rect::from_center_size(icon.center_bottom() + vec2(0.0, 6.0), vec2(16.0, 3.0)), 1.5, TX);
        }
    }
    p.text(bar.right_center() - vec2(18.0, 0.0), egui::Align2::RIGHT_CENTER, "8:24 PM", FontId::proportional(20.0), TX);
    Rect::from_min_max(r.min, pos2(r.right(), bar.top()))
}

/// A window's frame with its title; returns the inside.
fn win(p: &egui::Painter, w: Rect, title: &str) -> Rect {
    p.rect_filled(w, 10.0, Color32::from_rgb(0x16, 0x16, 0x1B));
    p.rect_stroke(w, 10.0, egui::Stroke::new(1.0_f32, Color32::from_rgb(0x3A, 0x38, 0x44)));
    p.text(w.left_top() + vec2(16.0, 18.0), egui::Align2::LEFT_CENTER, title, FontId::proportional(18.0), CM);
    for i in 0..3 {
        p.circle_filled(w.right_top() + vec2(-20.0 - 22.0 * i as f32, 18.0), 5.0, Color32::from_rgb(0x4A, 0x48, 0x55));
    }
    Rect::from_min_max(w.min + vec2(0.0, 36.0), w.max)
}

fn desktop_chat(ui: &egui::Ui, r: Rect) {
    let p = ui.painter_at(r);
    let area = desktop(&p, r, 0);
    let music = win(&p, Rect::from_min_max(pos2(area.right() - 336.0, area.top() + 26.0), area.max - vec2(22.0, 26.0)), "Music");
    let chat_r = win(&p, Rect::from_min_max(area.min + vec2(22.0, 26.0), pos2(area.right() - 356.0, area.bottom() - 26.0)), "Chat");
    chat(&ui.painter_at(chat_r), chat_r);
    let cover = Rect::from_min_size(music.min + vec2(37.0, 14.0), vec2(240.0, 240.0));
    for i in 0..60 {
        let t = i as f32 / 59.0;
        let y = cover.top() + 240.0 * t;
        let c = Color32::from_rgb((18.0 + 40.0 * (1.0 - t)) as u8, (30.0 + 150.0 * (1.0 - (t - 0.42).abs() * 2.2).max(0.0)) as u8, (80.0 + 70.0 * (1.0 - t)) as u8);
        p.rect_filled(Rect::from_min_size(pos2(cover.left(), y), vec2(240.0, 5.0)), 0.0, c);
    }
    let mid = cover.center().x;
    p.text(pos2(mid, cover.bottom() + 34.0), egui::Align2::CENTER_CENTER, "Paper Lanterns", FontId::proportional(27.0), TX);
    p.text(pos2(mid, cover.bottom() + 64.0), egui::Align2::CENTER_CENTER, "The Example Band", FontId::proportional(20.0), CM);
    let line = Rect::from_min_size(pos2(cover.left(), cover.bottom() + 92.0), vec2(240.0, 5.0));
    p.rect_filled(line, 2.5, Color32::from_rgb(0x3A, 0x38, 0x44));
    p.rect_filled(Rect::from_min_size(line.min, vec2(96.0, 5.0)), 2.5, theme::ACCENT);
    for (i, t) in ["Night Ferry", "Glass Garden", "Slow Comet", "Window Seat"].iter().enumerate() {
        let y = line.bottom() + 34.0 + i as f32 * 34.0;
        if y < music.bottom() - 14.0 {
            p.text(pos2(cover.left(), y), egui::Align2::LEFT_CENTER, *t, FontId::proportional(20.0), CM);
            p.text(pos2(cover.right(), y), egui::Align2::RIGHT_CENTER, format!("3:{:02}", 12 + i * 11), FontId::proportional(18.0), CM);
        }
    }
}

/// A made-up 3D editor building a small room.
fn desktop_world(p: &egui::Painter, r: Rect) {
    let area = desktop(p, r, 3);
    let w = win(p, area.shrink2(vec2(22.0, 26.0)), "World editor: Rooftop lounge");
    let view = Rect::from_min_max(w.min + vec2(230.0, 0.0), w.max - vec2(260.0, 12.0));
    p.rect_filled(view, 4.0, Color32::from_rgb(0x24, 0x26, 0x30));
    let v = p.with_clip_rect(view);
    let at = |x: f32, y: f32, z: f32| view.center() + vec2((x - y) * 62.0, (x + y) * 31.0 - z * 62.0 + 40.0);
    let grid = egui::Stroke::new(1.0_f32, Color32::from_rgb(0x38, 0x3B, 0x48));
    for i in -8..=8 {
        let i = i as f32;
        v.line_segment([at(i, -8.0, 0.0), at(i, 8.0, 0.0)], grid);
        v.line_segment([at(-8.0, i, 0.0), at(8.0, i, 0.0)], grid);
    }
    let cube = |x: f32, y: f32, sx: f32, sy: f32, h: f32, c: Color32, on: bool| {
        let s = if on { egui::Stroke::new(2.0_f32, NU) } else { egui::Stroke::NONE };
        let (x1, y1) = (x + sx, y + sy);
        v.add(egui::Shape::convex_polygon(vec![at(x, y1, 0.0), at(x1, y1, 0.0), at(x1, y1, h), at(x, y1, h)], c.gamma_multiply(0.62).to_opaque(), s));
        v.add(egui::Shape::convex_polygon(vec![at(x1, y, 0.0), at(x1, y1, 0.0), at(x1, y1, h), at(x1, y, h)], c.gamma_multiply(0.80).to_opaque(), s));
        v.add(egui::Shape::convex_polygon(vec![at(x, y, h), at(x1, y, h), at(x1, y1, h), at(x, y1, h)], c, s));
    };
    cube(-3.0, -3.0, 6.0, 6.0, 0.12, Color32::from_rgb(0x6B, 0x4A, 0x3C), false);
    cube(-3.0, -3.0, 6.0, 0.2, 2.2, Color32::from_rgb(0x4B, 0x42, 0x66), false);
    cube(-3.0, -3.0, 0.2, 6.0, 2.2, Color32::from_rgb(0x55, 0x4A, 0x74), false);
    cube(-2.5, -2.5, 3.2, 1.0, 0.6, Color32::from_rgb(0x7A, 0x66, 0xB0), false);
    cube(-2.5, -1.3, 1.0, 2.4, 0.6, Color32::from_rgb(0x7A, 0x66, 0xB0), false);
    cube(-0.6, -0.6, 1.3, 1.3, 0.4, Color32::from_rgb(0xC9, 0x6A, 0x86), true);
    cube(1.9, -2.5, 0.6, 0.6, 1.3, Color32::from_rgb(0x4E, 0x92, 0x62), false);
    let o = at(0.05, 0.05, 0.4);
    for (d, c) in [(vec2(64.0, 32.0), Color32::from_rgb(0xE8, 0x5D, 0x5D)), (vec2(-64.0, 32.0), FN), (vec2(0.0, -78.0), ST)] {
        v.arrow(o, d, egui::Stroke::new(3.0_f32, c));
    }
    for (i, t) in ["Rooftop lounge", "   Floor", "   Walls", "   Sofa", "   Table", "   Plant", "   Lanterns", "   City", "   Lights", "   Spawn"].iter().enumerate() {
        let y = w.top() + 24.0 + i as f32 * 33.0;
        if i == 4 {
            p.rect_filled(Rect::from_min_size(pos2(w.left() + 8.0, y - 15.0), vec2(214.0, 30.0)), 5.0, Color32::from_rgb(0x34, 0x30, 0x44));
        }
        p.text(pos2(w.left() + 20.0, y), egui::Align2::LEFT_CENTER, *t, FontId::proportional(20.0), if i == 0 || i == 4 { TX } else { CM });
    }
    for (i, (k, t)) in [("Table", ""), ("Position", "0.1  0.1  0.0"), ("Rotation", "0  0  0"), ("Scale", "1.3  1.3  0.4"), ("Material", "Rose wood"), ("Shadows", "On"), ("Grab", "Off")].iter().enumerate() {
        let y = w.top() + 24.0 + i as f32 * 38.0;
        p.text(pos2(view.right() + 18.0, y), egui::Align2::LEFT_CENTER, *k, FontId::proportional(20.0), if i == 0 { TX } else { CM });
        p.text(pos2(w.right() - 18.0, y), egui::Align2::RIGHT_CENTER, *t, FontId::proportional(20.0), TX);
    }
}
