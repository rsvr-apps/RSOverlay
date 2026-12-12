//! Diagnostic: does desktop duplication ever bake the mouse pointer into
//! the image (e.g. while the monitor is powered off)? Captures monitor
//! `[index]` for `[seconds]` and writes a 160x160 crop around the pointer
//! once a second as `probe_<n>.ppm` into `[dir]`.
//!
//! cargo run -p rsoverlay-capture --example cursor_probe -- 0 60 out

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use rsoverlay_capture::{enumerate_monitors, window::cursor_pos, DxgiDuplication};
    use std::time::{Duration, Instant};
    let args: Vec<String> = std::env::args().collect();
    let index: u32 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0);
    let secs: u64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(60);
    let dir = std::path::PathBuf::from(args.get(3).cloned().unwrap_or_else(|| "probe".into()));
    std::fs::create_dir_all(&dir)?;
    let mon = enumerate_monitors()?.into_iter().find(|m| m.index == index).ok_or_else(|| anyhow::anyhow!("no monitor {index}"))?;
    println!("monitor {index}: {} {}x{} at ({}, {})", mon.name, mon.width, mon.height, mon.origin_x, mon.origin_y);
    let start = Instant::now();
    let mut dup: Option<DxgiDuplication> = None;
    let (mut n, mut last_shot) = (0u32, Instant::now() - Duration::from_secs(2));
    let mut last: Option<rsoverlay_capture::Frame> = None;
    while start.elapsed() < Duration::from_secs(secs) {
        let t = start.elapsed().as_secs_f32();
        if dup.is_none() {
            match DxgiDuplication::new(index) {
                Ok(d) => {
                    println!("{t:6.1}s duplication (re)created");
                    dup = Some(d);
                }
                Err(e) => {
                    println!("{t:6.1}s create failed: {e:#}");
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        }
        match dup.as_mut().map(|d| d.next_frame(200)) {
            Some(Ok(Some(f))) => last = Some(f),
            Some(Ok(None)) => {}
            Some(Err(e)) => {
                println!("{t:6.1}s lost: {e:#}");
                dup = None;
                continue;
            }
            None => {}
        }
        if last_shot.elapsed() >= Duration::from_secs(1) {
            last_shot = Instant::now();
            let (Some(f), Some((cx, cy))) = (&last, cursor_pos()) else {
                println!("{t:6.1}s no frame / no pointer");
                continue;
            };
            let (lx, ly) = (cx - mon.origin_x, cy - mon.origin_y);
            let (x0, y0) = ((lx - 40).max(0) as u32, (ly - 40).max(0) as u32);
            let (w, h) = (160u32.min(f.width.saturating_sub(x0)), 160u32.min(f.height.saturating_sub(y0)));
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let i = (y * f.row_pitch + x * 4) as usize;
                    ppm.extend([f.bgra[i + 2], f.bgra[i + 1], f.bgra[i]]);
                }
            }
            std::fs::write(dir.join(format!("probe_{n:03}.ppm")), ppm)?;
            let (vis, ups) = dup.as_ref().map(|d| (d.pointer_visible, d.mouse_updates)).unwrap_or((None, 0));
            println!("{t:6.1}s shot {n:03} pointer ({lx}, {ly}) frame {}x{} dxgi visible {vis:?} ({ups} mouse updates)", f.width, f.height);
            n += 1;
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
