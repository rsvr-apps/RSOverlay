//! Showcase pictures and clips: the preview's scenes, offscreen, under a
//! black and white night sky (`--vr-preview --scene <preset or clip>
//! --film <file>`, see `tools/make-showcase.py`).
//!
//! Every panel is RSOverlay's real UI with made-up content. Time is the
//! frame number, so a clip comes out the same on any PC. Rendered at twice
//! the size and scaled down by ffmpeg (a developer's tool, not shipped).

use super::*;
use rsoverlay_ui::lyrics::Lyrics;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const OUT: (u32, u32) = (1920, 1080);
const SUPER: u32 = 2;
const FPS: u32 = 30;
/// The wrist's clock in every picture: an evening in January.
const EVENING_MS: i64 = (24 + 20) * 3_600_000 + 24 * 60_000;

const SONG: [&str; 7] = [
    "Put the kettle on, the moon is late",
    "I left my shadow at the garden gate",
    "Every lamp along the road to you",
    "Hums a little tune it never knew",
    "So hum it with me",
    "Till the morning's blue",
    "",
];
const LINE_S: f64 = 2.2;

#[derive(Copy, Clone, PartialEq)]
enum Clip {
    Windows,
    Wrist,
    Chat,
    Game,
    Reopen,
}

impl Clip {
    fn from_arg(s: &str) -> Option<(Self, f64)> {
        Some(match s {
            "clip-windows" => (Self::Windows, 7.5),
            "clip-wrist" => (Self::Wrist, 9.0),
            "clip-chat" => (Self::Chat, 7.5),
            "clip-game" => (Self::Game, 7.5),
            "clip-reopen" => (Self::Reopen, 7.5),
            _ => return None,
        })
    }
}

/// 0 before `from`, 1 after `to`, eased between.
fn ease(t: f64, from: f64, to: f64) -> f32 {
    let x = ((t - from) / (to - from)).clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn lerp2(a: (f32, f32), b: (f32, f32), k: f32) -> (f32, f32) {
    (mix(a.0, b.0, k), mix(a.1, b.1, k))
}

pub fn film(test: &crate::preview::TestHooks, config: &rsoverlay_core::Config, out: &Path) -> Result<()> {
    let clip = test.scene.as_deref().and_then(Clip::from_arg);
    anyhow::ensure!(clip.is_some() || !test.scene.as_deref().unwrap_or_default().starts_with("clip-"), "no such clip");
    let (w, h) = (OUT.0 * SUPER, OUT.1 * SUPER);
    let gpu = pollster::block_on(GpuCtx::new(RuntimeMode::Preview))?;
    let target = OverlayTarget::new(&gpu, w, h);
    let mut stage = Stage::new(gpu, target.format, test, config)?;
    stage.dress();
    stage.hand = RIGHT;
    stage.sky = true;
    if let Some((c, _)) = clip {
        stage.set_up(c);
    }
    // A picture is the scene after everything has settled.
    let frames = (clip.map_or(4.0, |c| c.1) * f64::from(FPS)) as u32;
    let size = format!("{w}x{h}");
    let scale = format!("scale={}:{}:flags=lanczos:out_color_matrix=bt709", OUT.0, OUT.1);
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &size, "-r", &FPS.to_string(), "-i", "-", "-vf", &scale]);
    match clip {
        Some(_) => cmd.args(["-c:v", "libx264", "-crf", "12", "-preset", "fast", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]),
        None => cmd.args(["-frames:v", "1", "-pix_fmt", "rgb24"]),
    };
    let mut ffmpeg = cmd.arg(out).stdin(Stdio::piped()).spawn().context("starting ffmpeg")?;
    let mut pipe = ffmpeg.stdin.take().context("ffmpeg's input")?;
    let aspect = w as f32 / h as f32;
    for i in 0..frames {
        let t = f64::from(i) / f64::from(FPS);
        rsoverlay_ui::newyear::pretend(EVENING_MS + (t * 1000.0) as i64);
        stage.sing(t);
        if let Some((c, _)) = clip {
            stage.act(c, t);
        }
        stage.draw(t, 1.0 / FPS as f32, aspect, &target.view);
        if clip.is_some() || i + 1 == frames {
            pipe.write_all(&read_bgra(&stage.gpu, &target)?).context("writing to ffmpeg")?;
        }
    }
    drop(pipe);
    anyhow::ensure!(ffmpeg.wait()?.success(), "ffmpeg failed");
    info!("wrote {}", out.display());
    Ok(())
}

/// The unseen right controller: its beam comes in from below the view.
const RIGHT: Vec3 = Vec3::new(0.20, 1.10, -0.24);

impl Stage {
    /// What every showcase scene shows beyond the plain preview.
    fn dress(&mut self) {
        use rsoverlay_core::vrcstatus::{Level, Reading, Status};
        use rsoverlay_ui::wrist::compact as wc;
        let d = &mut self.dev_view;
        d.toasts_external = true;
        let parts = ["Authentication / Login", "Social / Friends List", "SDK Asset Uploads", "USA, West (San José)", "USA, East (Washington D.C.)", "Europe (Amsterdam)", "Japan (Tokyo)"];
        let parts = parts.map(|n| rsoverlay_core::vrcstatus::Part { name: n.into(), level: Level::Ok }).to_vec();
        d.vrchat.demo(Reading::Known(Status { level: Level::Ok, parts, incidents: Vec::new() }));
        d.wrist_compact |= wc::VRCHAT;
        d.set_demo_media("Paper Lanterns", "The Example Band");
        d.set_demo_art();
        const GB: u64 = 1 << 30;
        d.set_demo_system(rsoverlay_sysinfo::Snapshot {
            cpu_pct: Some(34.0),
            cpu_max_core_pct: Some(71.0),
            gpu_pct: Some(68.0),
            ram_used: 15 * GB,
            ram_total: 32 * GB,
            vram_used: Some(9 * GB),
            vram_total: Some(16 * GB),
            gpu_temp: Some(62.0),
            ..Default::default()
        });
        d.vr_perf = Some(rsoverlay_core::perf::VrPerf { hz: 90.0, fps: 90.0, gpu_ms: 7.4, cpu_ms: 4.1, budget_ms: 11.1, headroom_ms: 3.7, reprojected_pct: 0.4, dropped: 2 });
        d.set_session_age(std::time::Duration::from_secs(4_520));
        for (title, text, app) in [("Jun is online", "In Midnight Lake, 7 people", "VRChat"), ("World invite", "Mika invited you to Midnight Lake", "VRChat"), ("Ren", "saved you both a spot on the jetty", "Chat")] {
            d.push_notification(rsoverlay_notify::Notification { title: title.into(), content: text.into(), source_app: app.into(), timeout: 0.0, ..Default::default() });
        }
        // Only for the history.
        d.dismiss_toasts();
    }

    /// The song's line at `t`.
    fn sing(&mut self, t: f64) {
        let n = (t / LINE_S) as usize;
        let line = |n: usize| SONG.get(n).copied().unwrap_or_default().to_owned();
        let prev = if n > 0 { line(n - 1) } else { String::new() };
        self.dev_view.set_demo_lyrics(Some(Lyrics { prev, now: line(n), next: line(n + 1), after: line(n + 2), index: n, into: (t % LINE_S) as f32 as _, lasts: LINE_S as _ }));
    }

    fn set_up(&mut self, c: Clip) {
        // The full keyboard types too: its layout comes with this preset.
        self.switch(if c == Clip::Wrist { Preset::WristCompact } else { Preset::Work });
        match c {
            Clip::Windows | Clip::Game => self.panels.retain(|p| !matches!(p.spec.content, Content::Keyboard)),
            Clip::Chat => {
                self.keyboard.layout = rsoverlay_ui::vrkeyboard::KbLayout::Full;
                self.keyboard.vrchat = true;
                self.panels[1].spec.laser = None;
            }
            Clip::Wrist | Clip::Reopen => {}
        }
        if c == Clip::Game {
            self.panels[1].spec.laser = None;
            let spec = Spec { content: Content::Toasts, size: TOAST, width_m: 0.44, pose: face_head(arc(0.0, 0.80, 1.30)), laser: None, edge: None };
            self.panels.push(panel(&self.gpu, &self.scene, spec));
        }
    }

    fn act(&mut self, c: Clip, t: f64) {
        match c {
            Clip::Windows => self.act_windows(t),
            Clip::Wrist => self.act_wrist(t),
            Clip::Chat => self.act_chat(t),
            Clip::Game => self.act_game(t),
            Clip::Reopen => self.act_reopen(t),
        }
    }

    /// Both monitors open around you; one is pulled bigger by its corner.
    fn act_windows(&mut self, t: f64) {
        self.camera = OrbitCamera { yaw: mix(-0.04, 0.05, ease(t, 0.0, 7.5)), pitch: -0.10, dolly: mix(-0.34, -0.42, ease(t, 0.0, 7.0)) };
        let size = mix(0.76, 1.0, ease(t, 3.1, 4.9));
        // The far corner follows the hand, the near edge stays.
        for (p, (yaw, start)) in self.panels.iter_mut().zip([(-25.5, 0.2), (mix(21.5, 27.0, ease(t, 3.1, 4.9)), 0.6)]) {
            let k = ease(t, start, start + 0.7);
            p.alpha = k;
            p.spec.pose = face_head(arc(yaw, 1.1 + 0.25 * (1.0 - k), 1.62));
        }
        let p = &mut self.panels[1];
        p.spec.width_m = size;
        p.pressed = (3.0..5.1).contains(&t);
        if (2.7..6.0).contains(&t) {
            let pressed = p.pressed;
            with_handle(&mut p.spec, 1, 1, pressed);
        } else {
            p.spec.edge = None;
            const CORNER: (f32, f32) = (1.0, 0.0);
            p.spec.laser = (t > 1.5).then(|| if t < 3.0 { lerp2((0.44, 0.52), CORNER, ease(t, 1.9, 2.7)) } else { lerp2(CORNER, (0.48, 0.46), ease(t, 6.0, 6.8)) });
        }
    }

    /// Windows and keyboard closed, you turn around, and opened again they
    /// are in front of you.
    fn act_reopen(&mut self, t: f64) {
        const TURN_DEG: f32 = 130.0;
        let turn = TURN_DEG * ease(t, 2.3, 4.2);
        self.camera = OrbitCamera { yaw: turn.to_radians(), pitch: -0.30, dolly: -0.50 };
        let (shown, at) = if t < 4.0 { (1.0 - ease(t, 1.5, 2.0), 0.0) } else { (ease(t, 4.7, 5.2), TURN_DEG) };
        for (p, yaw) in self.panels.iter_mut().zip([-25.5, 23.0]) {
            p.alpha = shown;
            p.spec.pose = face_head(arc(yaw + at, 1.1, 1.62));
            p.spec.laser = None;
            p.spec.edge = None;
        }
        for p in self.panels.iter_mut().filter(|p| matches!(p.spec.content, Content::Keyboard)) {
            p.alpha = shown;
            p.spec.laser = None;
            p.spec.pose = Mat4::from_rotation_y(-at.to_radians()) * tilted(Vec3::new(0.0, 0.90, -0.76), -40.0);
        }
    }

    /// Lyrics roll along on the wrist, then More opens everything else.
    fn act_wrist(&mut self, t: f64) {
        const MORE: (f32, f32) = (0.90, 0.07);
        let open = t >= 5.6;
        let k = ease(t, 5.5, 6.6);
        self.camera.yaw = mix(-0.44, -0.42, k) + 0.02 * (t * 0.6).sin() as f32;
        self.camera.pitch = mix(-0.67, -0.72, k);
        self.camera.dolly = mix(mix(0.15, 0.20, ease(t, 0.0, 5.0)), 0.18, k);
        // The right hand comes up to point, and leaves again.
        let up = ease(t, 3.2, 4.3) * (1.0 - ease(t, 7.9, 8.8));
        self.hand = RIGHT + Vec3::new(0.10, -0.30, 0.06) * (1.0 - up);
        let p = &mut self.panels[0];
        p.spec.content = Content::Wrist { expanded: open };
        p.pressed = (5.5..5.7).contains(&t);
        p.spec.laser = (4.1..8.1).contains(&t).then(|| if t < 7.0 { lerp2((1.05, 0.55), MORE, ease(t, 4.1, 5.2)) } else { lerp2(MORE, (1.05, 0.5), ease(t, 7.0, 8.0)) });
    }

    /// A message typed for VRChat's chatbox.
    fn act_chat(&mut self, t: f64) {
        const TEXT: &str = "meet me on the rooftop";
        const START: f64 = 0.9;
        const KEY_S: f64 = 0.24;
        self.camera = OrbitCamera { yaw: 0.02 * (t * 0.5).sin() as f32 - 0.02, pitch: -0.41, dolly: mix(-0.40, -0.34, ease(t, 0.0, 7.0)) };
        let keys: Vec<(f32, f32)> = TEXT.chars().filter_map(key_uv).collect();
        let at = (t - START) / KEY_S;
        let n = (at.max(0.0) as usize).min(keys.len() - 1);
        let f = at - n as f64;
        let Some(kb) = self.panels.iter_mut().find(|p| matches!(p.spec.content, Content::Keyboard)) else { return };
        let from = if n == 0 { (0.40, 0.95) } else { keys[n - 1] };
        kb.spec.laser = Some(lerp2(from, keys[n], if at < 0.0 { 0.0 } else { ease(f, 0.0, 0.55) }));
        kb.pressed = at >= 0.0 && (0.6..0.9).contains(&f);
    }

    /// An invite pops up, and a monitor turns see-through.
    fn act_game(&mut self, t: f64) {
        self.camera = OrbitCamera { yaw: mix(-0.03, 0.03, ease(t, 0.0, 7.5)), pitch: -0.12, dolly: -0.36 };
        if (0.9..0.9 + 1.0 / f64::from(FPS)).contains(&t) {
            self.dev_view.push_notification(invite());
        }
        let g = &mut self.panels[1];
        g.alpha = mix(1.0, 0.5, ease(t, 4.0, 5.4));
        let knob = (mix(SLIDER.0, SLIDER.1, (g.alpha - 0.2) / 0.8), SLIDER.2);
        g.spec.laser = (t > 2.4).then(|| if t < 6.0 { lerp2((0.45, 0.5), knob, ease(t, 2.6, 3.6)) } else { lerp2(knob, (0.5, 0.5), ease(t, 6.0, 6.8)) });
        g.pressed = (3.8..5.6).contains(&t);
    }
}

/// The window toolbar's opacity slider: left, right, height (uv).
const SLIDER: (f32, f32, f32) = (0.385, 0.47, 0.965);

fn invite() -> rsoverlay_notify::Notification {
    rsoverlay_notify::Notification { title: "World invite".into(), content: "A friend invited you to a world".into(), source_app: "VRChat".into(), timeout: 60.0, ..Default::default() }
}

/// Where a key is on the full-size keyboard (uv): lowercase letters, space.
fn key_uv(c: char) -> Option<(f32, f32)> {
    let (x, row) = if c == ' ' {
        (6.5, 5)
    } else {
        [("qwertyuiop", 1.5, 2), ("asdfghjkl", 1.75, 3), ("zxcvbnm", 2.25, 4)].into_iter().find_map(|(keys, x, row)| keys.find(c).map(|i| (x + i as f32 + 0.5, row)))?
    };
    let (sx, sy) = rsoverlay_ui::vrkeyboard::panel_scale(rsoverlay_ui::vrkeyboard::KbLayout::Full, true);
    let unit = (KB.tex.0 as f32 / KB.ppp - 32.0) / 15.0;
    let (w, h) = (KB.tex.0 as f32 / KB.ppp * sx, KB.tex.1 as f32 / KB.ppp * sy);
    let (top, bottom) = (10.0 + rsoverlay_ui::vrkeyboard::TOP_BAR + 4.0, h - 16.0);
    Some(((16.0 + x * unit) / w, (top + (row as f32 + 0.5) * (bottom - top) / 6.0) / h))
}

fn read_bgra(gpu: &GpuCtx, target: &OverlayTarget) -> Result<Vec<u8>> {
    let row = target.width * 4;
    let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("film"),
        size: u64::from(padded) * u64::from(target.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("film") });
    enc.copy_texture_to_buffer(
        target.texture.as_image_copy(),
        wgpu::ImageCopyBuffer { buffer: &buffer, layout: wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: None } },
        wgpu::Extent3d { width: target.width, height: target.height, depth_or_array_layers: 1 },
    );
    gpu.queue.submit(Some(enc.finish()));
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device.poll(wgpu::Maintain::Wait);
    rx.recv().context("reading the frame")?.context("reading the frame")?;
    let data = buffer.slice(..).get_mapped_range();
    Ok(data.chunks(padded as usize).flat_map(|r| &r[..row as usize]).copied().collect())
}
