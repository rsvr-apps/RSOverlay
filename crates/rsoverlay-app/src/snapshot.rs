//! Offscreen renders for docs and store art: UI drawn into a texture
//! (no window, no headset) and written to PNG.

use anyhow::{Context, Result};
use rsoverlay_core::RuntimeMode;
use rsoverlay_render::{GpuCtx, OverlayTarget};
use rsoverlay_ui::{views::DevView, EguiPanel};
use std::path::Path;
use std::time::Duration;
use tracing::info;

/// Card width in points matches one Settings-page column; 2× for crisp
/// text. Height is generous: the overview tool crops to the card.
const PPP: f32 = 2.0;
const SIZE: (u32, u32) = (1100, 2000);
/// Frames per card: lets animations settle and the stats sampler report.
const FRAMES: u32 = 24;
const FRAME_GAP: Duration = Duration::from_millis(60);

/// Every Settings card to `dir/NN-name.png`.
pub fn settings_cards(dir: &Path, config: &rsoverlay_core::Config) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let gpu = pollster::block_on(GpuCtx::new(RuntimeMode::Preview))?;
    let hooks = crate::preview::TestHooks { demo_batteries: true, ..Default::default() };
    let mut dev = DevView::default();
    crate::preview::seed_dev_view(&mut dev, config, &hooks);
    dev.set_demo_media("Northern Lights", "Ambient Works");
    // Show the GitHub build's Updates card as shipped, without a network check.
    dev.updates.supported = crate::UPDATE_CHECKS;
    dev.updates.offline = true;
    dev.vrchat.online = false;
    // RSO_UPDATE_DEMO=available|downloading|installed|failed: render the
    // card in that update state (docs and checks; never goes online).
    if let Ok(state) = std::env::var("RSO_UPDATE_DEMO") {
        dev.updates.demo(&state);
    }
    // RSO_XSO_DEMO=found|done: render the Import card in that state (never
    // looks at this PC's XSOverlay files).
    if let Ok(state) = std::env::var("RSO_XSO_DEMO") {
        dev.xso.demo(&state);
    }
    // RSO_CARDS_DEMO=1: apps that sent notifications, a per-app sound and
    // Discord's mute key filled in, to look at those cards populated.
    if std::env::var_os("RSO_CARDS_DEMO").is_some() {
        dev.perf_log.demo();
        for app in ["VRCX", "Chatty", "Discord"] {
            dev.push_notification(rsoverlay_notify::Notification { title: "hi".into(), source_app: app.into(), ..Default::default() });
        }
        dev.notif.muted = vec!["Chatty".into()];
        dev.add_avatar_alert(rsoverlay_core::vrcwatch::Alert {
            player: "Heavy One".into(),
            avatar: "Big Star".into(),
            when: "2026.12.05 08:13:31".into(),
            particle_systems: 87,
            audio_sources: 46,
            clamped: 15,
            ..Default::default()
        });
        dev.notif.app_sounds.insert("VRCX".into(), "none".into());
        dev.notif.app_sounds.insert("Discord".into(), "builtin".into());
        dev.mic_cfg.discord_mute = true;
        dev.mic_cfg.discord_keys = "ctrl+shift+f13".into();
        dev.mic_cfg.discord_deafen_keys = "ctrl+shift+f14".into();
        dev.wrist_buttons |= rsoverlay_ui::wrist::compact::DISCORD_BUTTONS;
        // A HOTAS: a throttle with two shortcuts set.
        use rsoverlay_core::config::{JoyAction, JoyChord};
        dev.joystick.enabled = true;
        let throttle = |buttons| Some(JoyChord { vid: 0x044f, pid: 0x0404, buttons });
        dev.joystick.set(JoyAction::Mic, throttle(1 << 4));
        dev.joystick.set(JoyAction::Dashboard, throttle((1 << 2) | rsoverlay_input::joystick::HAT_UP));
        dev.joy_states = vec![rsoverlay_input::joystick::JoyState { vid: 0x044f, pid: 0x0404, name: "Throttle".into(), buttons: 0 }];
        let look = |name: &str, theme: &str, accent: &str, density: &str| rsoverlay_core::config::Look { name: name.into(), theme: theme.into(), accent_hex: accent.into(), density: density.into() };
        dev.looks = vec![look("Night flying", "dark", "#6A9BCC", "compact"), look("Daytime", "light", "#D97757", "roomy")];
        dev.notif.network = true;
        dev.notif.network_token = "3f9c2a7be41d08c65a1e9b7d2c4f8e10".into();
        let _ = dev.take_sounds();
    }
    // RSO_CARDS_DENSITY=compact|roomy: the cards at another spacing.
    if let Ok(d) = std::env::var("RSO_CARDS_DENSITY") {
        rsoverlay_ui::theme::set_density(rsoverlay_ui::theme::Density::from_key(&d));
    }
    // RSO_WAITING_PANEL=1: also the window panel whose window closed, as
    // a headset shows it (window-panel size and scale).
    if std::env::var_os("RSO_WAITING_PANEL").is_some() {
        waiting_panel(&gpu, &dir.join("waiting-panel.png"))?;
    }
    // RSO_LYRICS=1: lyrics on the wrist, one picture every 50 ms.
    if std::env::var_os("RSO_LYRICS").is_some() {
        lyrics_frames(&gpu, dir)?;
    }
    // RSO_TOAST_FRAMES=1: a notification arriving and leaving on the VR
    // toast panel, one picture every 50 ms.
    if std::env::var_os("RSO_TOAST_FRAMES").is_some() {
        toast_frames(&gpu, dir)?;
    }
    // RSO_NEW_YEAR=1: the wrist on New Year's Eve and around midnight.
    if std::env::var_os("RSO_NEW_YEAR").is_some() {
        new_year(&gpu, &mut dev, dir)?;
    }
    // RSO_DASH_SHAPES=1: the VR dashboard as it opens and stretched.
    if std::env::var_os("RSO_DASH_SHAPES").is_some() {
        dash_shapes(&gpu, &mut dev, dir)?;
    }
    // RSO_VRCHAT_STATUS=1: the VRChat card and wrist chip, fine and not.
    if std::env::var_os("RSO_VRCHAT_STATUS").is_some() {
        vrchat_status(&gpu, &mut dev, dir)?;
    }
    // RSO_NOTES_PICS=1: pictures for the release notes: the wrist lighting
    // up under the laser, the startup logo, the colour themes, the spacings.
    if std::env::var_os("RSO_NOTES_PICS").is_some() {
        notes_pics(&gpu, &mut dev, dir)?;
    }
    if std::env::var_os("RSO_ANGLE_PICS").is_some() {
        angle_and_admin_pics(&gpu, dir)?;
    }
    let points = egui::vec2(SIZE.0 as f32, SIZE.1 as f32) / PPP;
    let mut time = 0.0;
    for index in 0.. {
        let target = OverlayTarget::new(&gpu, SIZE.0, SIZE.1);
        let mut panel = EguiPanel::new(&gpu.device, target.format, SIZE.0, SIZE.1);
        panel.set_pixels_per_point(PPP);
        let mut name = None;
        for _ in 0..FRAMES {
            time += FRAME_GAP.as_secs_f64();
            // Offscreen has no display: show the rate the overlay runs at
            // on a 90 Hz headset (representative, not measured here).
            dev.last_fps = 90.0;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)),
                time: Some(time),
                predicted_dt: FRAME_GAP.as_secs_f32(),
                ..Default::default()
            };
            // Real, measured UI frame time feeds the Stats card.
            let t0 = std::time::Instant::now();
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| name = dev.settings_card_ui(ctx, index));
            dev.record_frame_ms(t0.elapsed().as_secs_f32() * 1000.0);
            std::thread::sleep(FRAME_GAP);
        }
        let Some(name) = name else { break };
        let slug = name.to_ascii_lowercase().replace(' ', "-");
        let path = dir.join(format!("{index:02}-{slug}.png"));
        crate::preview::save_surface_as_png(&gpu, &target.texture, SIZE.0, SIZE.1, &path)?;
        info!("wrote {}", path.display());
    }
    Ok(())
}

/// The window picker with admin windows in it, and the readout while a
/// window is carried and angled. Made-up windows, nothing of this PC's.
fn angle_and_admin_pics(gpu: &GpuCtx, dir: &Path) -> Result<()> {
    use rsoverlay_ui::views::{CaptureSource, SourcePicker};
    use rsoverlay_ui::{shell, theme};
    let accent = egui::Color32::from_rgb(0xE8, 0x7C, 0xA0);
    let names = ["Chat", "Task Manager", "Music", "Notes", "Registry Editor", "Browser"];
    let win = |(i, n): (usize, &&str)| CaptureSource::Window { hwnd: i as isize + 1, title: n.to_string() };
    let mut sources = SourcePicker::default();
    sources.choices = names.iter().enumerate().map(win).collect();
    sources.admin = [2, 5].into();
    let moving = shell::GrabHud { width_m: 0.8, dist_m: 1.2, can_angle: true, ..Default::default() };
    let huds = [
        ("hud-moving", moving),
        ("hud-angled", shell::GrabHud { angle_deg: Some((32.0, -8.0)), ..moving }),
        ("hud-facing", shell::GrabHud { angle_deg: Some((0.0, 0.0)), ..moving }),
    ];
    let shoot = |w: u32, h: u32, name: &str, draw: &mut dyn FnMut(&egui::Context)| -> Result<()> {
        let target = OverlayTarget::new(gpu, w, h);
        let mut panel = EguiPanel::new(&gpu.device, target.format, w, h);
        panel.set_pixels_per_point(2.0);
        for i in 0..10 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32) / 2.0)),
                time: Some(f64::from(i) / 20.0),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| draw(ctx));
        }
        crate::preview::save_surface_as_png(gpu, &target.texture, w, h, &dir.join(format!("{name}.png")))?;
        Ok(())
    };
    shoot(1900, 1260, "admin-windows", &mut |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::none().fill(theme::bg_root()).inner_margin(20.0)).show(ctx, |ui| {
            rsoverlay_ui::window_panel::source_grid(ui, &mut sources, &[], accent);
        });
    })?;
    for (name, hud) in huds {
        shoot(1400, 700, name, &mut |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::none().fill(theme::bg_card())).show(ctx, |_| {});
            shell::paint_grab_hud(ctx, hud, accent);
        })?;
    }
    Ok(())
}

fn notes_pics(gpu: &GpuCtx, dev: &mut DevView, dir: &Path) -> Result<()> {
    use rsoverlay_ui::theme;
    let shoot = |w: u32, h: u32, name: &str, frames: u32, draw: &mut dyn FnMut(&egui::Context, u32), moves: &dyn Fn(u32) -> Option<egui::Pos2>, each: bool| -> Result<()> {
        let target = OverlayTarget::new(gpu, w, h);
        let mut panel = EguiPanel::new(&gpu.device, target.format, w, h);
        panel.set_pixels_per_point(2.0);
        for i in 0..frames {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32) / 2.0)),
                time: Some(f64::from(i) / 20.0),
                events: moves(i).map(egui::Event::PointerMoved).into_iter().collect(),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| draw(ctx, i));
            if each || i + 1 == frames {
                let file = if each { format!("{name}-{i:03}.png") } else { format!("{name}.png") };
                crate::preview::save_surface_as_png(gpu, &target.texture, w, h, &dir.join(file))?;
            }
        }
        Ok(())
    };
    let toasts = std::mem::replace(&mut dev.toasts_external, true);
    let docked = std::mem::replace(&mut dev.dock_layout, true);
    // Public pictures: nothing about this PC's own apps, devices or load.
    let own = (std::mem::take(&mut dev.show_volume), std::mem::take(&mut dev.show_system), std::mem::take(&mut dev.show_vrchat));
    // An ordinary day, the laser sweeping over the clock and the batteries,
    // never resting long enough for a tooltip.
    let day = |_: u32| rsoverlay_ui::newyear::pretend(90_030_000);
    shoot(1200, 1300, "wrist-hover", 48, &mut |ctx, i| {
        day(i);
        dev.wrist_ui(ctx);
    }, &|i| {
        let stops = [egui::pos2(150.0, 110.0), egui::pos2(95.0, 278.0), egui::pos2(270.0, 278.0), egui::pos2(445.0, 278.0)];
        (i >= 5).then(|| {
            let t = (i - 5) as f32 / 10.0;
            let (n, f) = ((t as usize).min(3), (t.fract() * 3.0).min(1.0));
            let from = if n == 0 { stops[0] } else { stops[n - 1] };
            from + (stops[n] - from) * f
        })
    }, true)?;
    let accent = theme::parse_hex("#E88FA2").unwrap_or(egui::Color32::WHITE);
    shoot(1200, 800, "splash", 8, &mut |ctx, _| dev.splash_preview(ctx, accent, 1.5), &|_| None, false)?;
    let saved = theme::saved_key();
    for name in ["Midnight", "Paper", "High contrast"] {
        theme::apply_saved(&format!("custom:{name}"));
        shoot(2048, 1280, &format!("theme-{}", name.replace(' ', "-")), 30, &mut |ctx, _| dev.ui_with(ctx, None), &|_| None, false)?;
    }
    theme::apply_saved(&saved);
    for key in ["compact", "roomy"] {
        theme::set_density(theme::Density::from_key(key));
        shoot(2048, 1280, &format!("spacing-{key}"), 30, &mut |ctx, _| dev.ui_with(ctx, None), &|_| None, false)?;
    }
    theme::set_density(theme::Density::from_key("comfortable"));
    (dev.show_volume, dev.show_system, dev.show_vrchat) = own;
    dev.dock_layout = docked;
    dev.toasts_external = toasts;
    Ok(())
}

/// The VR dashboard at its default shape, taller and wider.
fn dash_shapes(gpu: &GpuCtx, dev: &mut DevView, dir: &Path) -> Result<()> {
    let docked = std::mem::replace(&mut dev.dock_layout, true);
    for (name, w, h) in [("default", 2048, 1280), ("taller", 2048, 2200), ("wider", 2800, 1280)] {
        let target = OverlayTarget::new(gpu, w, h);
        let mut panel = EguiPanel::new(&gpu.device, target.format, w, h);
        panel.set_pixels_per_point(2.0);
        for i in 0..8 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32) / 2.0)),
                time: Some(f64::from(i) * 0.5),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| dev.ui_with(ctx, None));
        }
        crate::preview::save_surface_as_png(gpu, &target.texture, w, h, &dir.join(format!("dash-{name}.png")))?;
    }
    // RSO_FEATURE_CLIPS: an edge dragged down and back, 20 fps.
    if std::env::var_os("RSO_FEATURE_CLIPS").is_some() {
        let target = OverlayTarget::new(gpu, 2048, 2200);
        let mut panel = EguiPanel::new(&gpu.device, target.format, 2048, 1280);
        panel.set_pixels_per_point(2.0);
        panel.set_clear(wgpu::Color::TRANSPARENT);
        let toasts = std::mem::replace(&mut dev.toasts_external, true);
        // Public pictures: the Volume card lists this PC's own devices and
        // running apps, and the PC card its load.
        let own = (std::mem::take(&mut dev.show_volume), std::mem::take(&mut dev.show_system));
        {
            use rsoverlay_core::vrcstatus::{Level, Part, Reading, Status};
            let parts = ["Authentication / Login", "Social / Friends List", "USA, West (San José)", "Europe (Amsterdam)", "Japan (Tokyo)"];
            dev.vrchat.demo(Reading::Known(Status { level: Level::Ok, parts: parts.map(|n| Part { name: n.into(), level: Level::Ok }).to_vec(), incidents: Vec::new() }));
        }
        for i in 0..100_u32 {
            // Rest, stretch, rest, back.
            let t = f64::from(i) / 100.0;
            let up = ((t - 0.1) / 0.35).clamp(0.0, 1.0) - ((t - 0.65) / 0.3).clamp(0.0, 1.0);
            let h = 1280 + (900.0 * up * up * (3.0 - 2.0 * up)) as u32;
            panel.resize(2048, h);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, h as f32 / 2.0))),
                time: Some(50.0 + f64::from(i) * 0.05),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| dev.ui_with(ctx, None));
            crate::preview::save_surface_as_png(gpu, &target.texture, 2048, 2200, &dir.join(format!("stretchclip-{i:03}.png")))?;
        }
        dev.toasts_external = toasts;
        (dev.show_volume, dev.show_system) = own;
    }
    // Stretching: every step drawn into the top-left of one big texture,
    // against a new texture per step.
    let big = OverlayTarget::new(gpu, 2048, 3200);
    for fresh in [true, false] {
        let mut panel = EguiPanel::new(&gpu.device, big.format, 2048, 1280);
        panel.set_pixels_per_point(2.0);
        let mut ms = Vec::new();
        for i in 0..60_u32 {
            let h = 1282 + i * 10;
            let t = std::time::Instant::now();
            let own = fresh.then(|| OverlayTarget::new(gpu, 2048, h));
            let target = own.as_ref().unwrap_or(&big);
            panel.resize(2048, h);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, h as f32 / 2.0))),
                time: Some(100.0 + f64::from(i) / 90.0),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| dev.ui_with(ctx, None));
            gpu.device.poll(wgpu::Maintain::Wait);
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
            if i == 59 {
                let name = if fresh { "own" } else { "big" };
                crate::preview::save_surface_as_png(gpu, &target.texture, 2048, h, &dir.join(format!("stretch-{name}.png")))?;
            }
        }
        ms.sort_by(f64::total_cmp);
        info!("stretch step, fresh texture {fresh}: median {:.1} ms, worst {:.1} ms", ms[30], ms[59]);
    }
    dev.dock_layout = docked;
    Ok(())
}

/// The VRChat status widget and wrist chip in each state.
fn vrchat_status(gpu: &GpuCtx, dev: &mut DevView, dir: &Path) -> Result<()> {
    use rsoverlay_core::vrcstatus::{Incident, Level, Part, Reading, Status};
    use rsoverlay_ui::{widgets::WidgetKind, window_panel::Attach, wrist::compact};
    const W: (u32, u32) = (1200, 1300);
    let known = |level, login, europe, incidents: &[&str]| {
        let part = |name: &str, level| Part { name: name.into(), level };
        Reading::Known(Status {
            level,
            parts: vec![
                part("Authentication / Login", login),
                part("Social / Friends List", login),
                part("SDK Asset Uploads", Level::Ok),
                part("Realtime Player State Changes", Level::Ok),
                part("USA, West (San José)", Level::Ok),
                part("USA, East (Washington D.C.)", Level::Ok),
                part("Europe (Amsterdam)", europe),
                part("Japan (Tokyo)", Level::Ok),
            ],
            incidents: incidents.iter().map(|s| Incident { name: s.to_string(), update: "We're aware of the problem and are looking into it.".into(), ..Default::default() }).collect(),
        })
    };
    let compact_before = dev.wrist_compact;
    dev.wrist_compact |= compact::VRCHAT | compact::PERF | compact::ALERTS;
    for (name, r) in [
        ("ok", known(Level::Ok, Level::Ok, Level::Ok, &[])),
        ("issues", known(Level::Issues, Level::Issues, Level::Down, &["Realtime Networking Performance Issues (EU)"])),
        ("no-answer", Reading::NoAnswer),
    ] {
        dev.vrchat.demo(r);
        for part in ["widget", "wrist"] {
            let target = OverlayTarget::new(gpu, W.0, W.1);
            let mut panel = EguiPanel::new(&gpu.device, target.format, W.0, W.1);
            panel.set_pixels_per_point(2.0);
            for i in 0..6 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0))),
                    time: Some(i as f64),
                    ..Default::default()
                };
                panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
                    if part == "wrist" {
                        dev.wrist_ui(ctx);
                    } else {
                        dev.widget_ui(ctx, &[WidgetKind::VrchatStatus], 0, Attach::World, false, None, None);
                    }
                });
            }
            crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("vrchat-{part}-{name}.png")))?;
        }
    }
    dev.wrist_compact = compact_before;
    Ok(())
}

/// The wrist at a few moments of New Year's Eve.
fn new_year(gpu: &GpuCtx, dev: &mut DevView, dir: &Path) -> Result<()> {
    const W: (u32, u32) = (1200, 1300);
    let target = OverlayTarget::new(gpu, W.0, W.1);
    let mut panel = EguiPanel::new(&gpu.device, target.format, W.0, W.1);
    panel.set_pixels_per_point(2.0);
    let t0 = std::time::Instant::now();
    for (name, ms) in [("day", -40_000_000), ("finale", -7_400), ("greeting-1", 1_500), ("greeting-2", 6_300), ("later", 90_000), ("tokyo", -28_800_000 + 4_000), ("next-day", 7_300_000), ("ordinary", 90_000_000)] {
        // The first frame loads the glyphs; then the animations settle.
        for i in 0..3 {
            rsoverlay_ui::newyear::pretend(ms);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0))),
                time: Some(t0.elapsed().as_secs_f64() + f64::from(i) * 0.5),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
                dev.wrist_ui(ctx);
            });
        }
        crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("new-year-{name}.png")))?;
    }
    // RSO_NEW_YEAR_CLIP: midnight as frames at 20 fps, for a clip.
    if std::env::var_os("RSO_NEW_YEAR_CLIP").is_some() {
        for i in 0..200_i64 {
            rsoverlay_ui::newyear::pretend(-4_000 + i * 50);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0))),
                time: Some(50.0 + i as f64 * 0.05),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
                dev.wrist_ui(ctx);
            });
            crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("clip-{i:03}.png")))?;
        }
    }
    // The laser resting (with a tremor) on the countdown and on a button.
    for (name, at) in [("tip-cities", egui::pos2(460.0, 150.0)), ("tip-button", egui::pos2(450.0, 45.0))] {
        for i in 0..60 {
            rsoverlay_ui::newyear::pretend(-28_000_000);
            let wobble = egui::vec2((i as f32).sin(), (i as f32 * 0.7).cos()) * 4.0;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0))),
                time: Some(100.0 + t0.elapsed().as_secs_f64() + f64::from(i) / 60.0),
                events: vec![egui::Event::PointerMoved(at + wobble)],
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
                dev.wrist_ui(ctx);
            });
        }
        crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("new-year-{name}.png")))?;
    }
    // More open with every chip on: zoomed out so all of it fits.
    let before = std::mem::replace(&mut dev.wrist_expanded, true);
    let mut zoom = 1.0;
    for i in 0..4 {
        panel.set_pixels_per_point(2.0 * zoom);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0) / zoom)),
            time: Some(300.0 + f64::from(i)),
            ..Default::default()
        };
        let mut need = 0.0;
        panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| need = dev.wrist_ui(ctx).content_h);
        zoom = crate::vr_logic::wrist_fit(1.0, 650.0, need);
        info!("wrist with More open needs {need} points, zoom {zoom}");
    }
    // RSO_MOTION: opening More, frame by frame, then a window toolbar.
    if std::env::var_os("RSO_MOTION").is_some() {
        // The laser has left the panel.
        let raw = egui::RawInput { events: vec![egui::Event::PointerGone], time: Some(399.0), ..Default::default() };
        panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
            dev.wrist_ui(ctx);
        });
        let mut shot = |dev: &mut DevView, t: f64, name: &str| -> Result<()> {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0) / zoom)),
                time: Some(t),
                ..Default::default()
            };
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
                dev.wrist_ui(ctx);
            });
            crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("motion-{name}.png")))?;
            Ok(())
        };
        dev.wrist_expanded = false;
        for i in 0..5 {
            shot(dev, 400.0 + f64::from(i), "more-0")?;
        }
        dev.wrist_expanded = true;
        for (i, at) in [0.0, 0.03, 0.06, 0.1, 0.15, 0.4].into_iter().enumerate() {
            shot(dev, 410.0 + at, &format!("more-{}", i + 1))?;
        }
        // More opened and closed, 30 fps.
        for i in 0..90_u32 {
            dev.wrist_expanded = (15..60).contains(&i);
            shot(dev, 420.0 + f64::from(i) / 30.0, &format!("clip-{i:03}"))?;
        }
        for (i, (at, on)) in [(0.0, false), (1.0, false), (2.0, true), (2.04, true), (2.09, true), (2.4, true)].into_iter().enumerate() {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0))), time: Some(500.0 + at), ..Default::default() };
            panel.set_pixels_per_point(2.0);
            panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
                rsoverlay_ui::window_panel::show_waiting(ctx, "Notes", rsoverlay_ui::window_panel::Attach::World, None, false, Some(false), on, egui::Color32::from_rgb(240, 140, 165));
            });
            crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("motion-bar-{i}.png")))?;
        }
    }
    dev.wrist_expanded = before;
    crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join("new-year-more.png"))?;
    Ok(())
}

fn demo_toast() -> rsoverlay_notify::Notification {
    // `RSO_TOAST_FRAMES=vrchat`: VRChat reporting a problem.
    if std::env::var("RSO_TOAST_FRAMES").is_ok_and(|v| v == "vrchat") {
        use rsoverlay_core::vrcstatus::{Incident, Level, News};
        let incident = Incident { name: "API Performance Issues".into(), update: "We're aware of and are investigating degraded performance and instability of our API systems.".into(), ..Default::default() };
        rsoverlay_ui::vrchat_status::toast(&News::Problem { level: Level::Issues, incident })
    } else {
        rsoverlay_notify::Notification { title: "World invite".into(), content: "A friend invited you to a world".into(), source_app: "VRCX".into(), timeout: 1.0, ..Default::default() }
    }
}

/// A window panel waiting for its window ("Waiting for Discord to open").
fn toast_frames(gpu: &GpuCtx, dir: &Path) -> Result<()> {
    const W: (u32, u32) = (1200, 800);
    let mut dev = DevView::default();
    dev.toasts_external = true;
    // `RSO_TOAST_FRAMES=battery`: a controller that gives out at 15 %.
    if std::env::var("RSO_TOAST_FRAMES").is_ok_and(|v| v == "battery") {
        use rsoverlay_ui::battery::BatteryReading;
        dev.restore_battery_history("#empty\tdemo\t0.15\n", 0.0);
        let at = |f| vec![BatteryReading { id: 1, label: "Left hand".into(), serial: "demo".into(), fraction: f, ..Default::default() }];
        dev.set_batteries(at(0.32));
        dev.set_batteries(at(0.31));
    } else {
        dev.push_notification(demo_toast());
    }
    let mut panel: Option<EguiPanel> = None;
    let t0 = std::time::Instant::now();
    for i in 0..34 {
        let target = OverlayTarget::new(gpu, W.0, W.1);
        let panel = panel.get_or_insert_with(|| {
            let mut p = EguiPanel::new(&gpu.device, target.format, W.0, W.1);
            p.set_pixels_per_point(2.0);
            p
        });
        std::thread::sleep(std::time::Duration::from_millis(50 * i).saturating_sub(t0.elapsed()));
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))),
            time: Some(t0.elapsed().as_secs_f64()),
            ..Default::default()
        };
        panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| dev.toasts_ui(ctx));
        crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("toast-{i:02}.png")))?;
    }
    Ok(())
}

/// `RSO_LYRICS`: the wrist with made-up lyrics, a line change frame by frame.
fn lyrics_frames(gpu: &GpuCtx, dir: &Path) -> Result<()> {
    use rsoverlay_ui::lyrics::Lyrics;
    const W: (u32, u32) = (1200, 1300);
    const LINES: [&str; 5] = [
        "Put the kettle on, the moon is late",
        "I left my shadow at the garden gate",
        "",
        "And every lamp along the road to you hums a little tune it never really knew",
        "So hum it with me",
    ];
    let mut dev = DevView::default();
    dev.set_demo_media("Paper Lanterns", "The Example Band");
    dev.set_demo_art();
    let target = OverlayTarget::new(gpu, W.0, W.1);
    let mut panel = EguiPanel::new(&gpu.device, target.format, W.0, W.1);
    panel.set_pixels_per_point(2.0);
    for i in 0..260 {
        let n = i / 52;
        let line = |n: usize| LINES.get(n).copied().unwrap_or_default().to_owned();
        let prev = if n > 0 { line(n - 1) } else { String::new() };
        dev.set_demo_lyrics(Some(Lyrics { prev, now: line(n), next: line(n + 1), after: line(n + 2), index: n, into: 0.0, lasts: 2.2 }));
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 650.0))),
            time: Some(i as f64 * 0.05),
            ..Default::default()
        };
        panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
            dev.wrist_ui(ctx);
        });
        crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, &dir.join(format!("lyrics-{i:03}.png")))?;
    }
    Ok(())
}

fn waiting_panel(gpu: &GpuCtx, path: &Path) -> Result<()> {
    const W: (u32, u32) = (1920, 1200);
    const SCALE: f32 = 1.5;
    let target = OverlayTarget::new(gpu, W.0, W.1);
    let mut panel = EguiPanel::new(&gpu.device, target.format, W.0, W.1);
    panel.set_pixels_per_point(SCALE);
    let points = egui::vec2(W.0 as f32, W.1 as f32) / SCALE;
    for i in 0..FRAMES {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)),
            time: Some(i as f64 * FRAME_GAP.as_secs_f64()),
            predicted_dt: FRAME_GAP.as_secs_f32(),
            ..Default::default()
        };
        panel.render(&gpu.device, &gpu.queue, &target.view, raw, |ctx| {
            rsoverlay_ui::window_panel::show_waiting(ctx, "Discord", rsoverlay_ui::window_panel::Attach::World, None, false, Some(false), true, rsoverlay_ui::theme::ACCENT);
        });
    }
    crate::preview::save_surface_as_png(gpu, &target.texture, W.0, W.1, path)?;
    info!("wrote {}", path.display());
    Ok(())
}
