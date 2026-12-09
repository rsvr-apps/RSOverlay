//! Joysticks, HOTAS throttles, pedals and button boxes (anything Windows
//! lists as a game controller): their buttons, read-only, for shortcuts
//! in sims where your hands are on the stick, not on VR controllers.
//!
//! Windows: the WinMM joystick API (`joyGetPosEx`, up to 16 devices, the
//! first 32 buttons and the first hat). Linux: `/dev/input/js*`. Each
//! device is known by its USB vendor and product id, which stays the
//! same across reboots and USB ports (the slot number doesn't).
//!
//! A hat (POV) shows up as four extra buttons, see [`HAT_UP`].

/// Hat directions as button bits above the 32 real buttons.
pub const HAT_UP: u64 = 1 << 32;
pub const HAT_RIGHT: u64 = 1 << 33;
pub const HAT_DOWN: u64 = 1 << 34;
pub const HAT_LEFT: u64 = 1 << 35;

/// One connected device and what is held on it now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoyState {
    pub vid: u16,
    pub pid: u16,
    /// The device's name as Windows / Linux reports it.
    pub name: String,
    /// Bit n = button n+1; hat directions from bit 32.
    pub buttons: u64,
}

/// "Button 3 + Hat up" for a mask; "" for 0.
pub fn buttons_name(mask: u64) -> String {
    let mut parts: Vec<String> = (0..32).filter(|b| mask & (1 << b) != 0).map(|b| format!("{}", b + 1)).collect();
    for (bit, name) in [(HAT_UP, "Hat ↑"), (HAT_RIGHT, "Hat →"), (HAT_DOWN, "Hat ↓"), (HAT_LEFT, "Hat ←")] {
        if mask & bit != 0 {
            parts.push(name.into());
        }
    }
    parts.join(" + ")
}

/// Hat angle (hundredths of a degree, clockwise from up; anything over
/// 35999 = centred) to hat bits. Diagonals light both neighbours.
pub fn hat_bits(centi_deg: u32) -> u64 {
    if centi_deg > 35_999 {
        return 0;
    }
    let d = centi_deg / 100;
    let mut b = 0;
    if !(68..=292).contains(&d) {
        b |= HAT_UP;
    }
    if (23..=157).contains(&d) {
        b |= HAT_RIGHT;
    }
    if (113..=247).contains(&d) {
        b |= HAT_DOWN;
    }
    if (203..=337).contains(&d) {
        b |= HAT_LEFT;
    }
    b
}

/// Polls every connected device. Empty slots are looked at again only
/// every 2 s (asking an empty WinMM slot is slow).
#[derive(Default)]
pub struct Joysticks {
    #[cfg(windows)]
    win: win::Slots,
    #[cfg(target_os = "linux")]
    lin: linux::Devices,
}

impl Joysticks {
    #[cfg(windows)]
    pub fn poll(&mut self) -> Vec<JoyState> {
        self.win.poll()
    }

    #[cfg(target_os = "linux")]
    pub fn poll(&mut self) -> Vec<JoyState> {
        self.lin.poll()
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    pub fn poll(&mut self) -> Vec<JoyState> {
        Vec::new()
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Multimedia::{joyGetDevCapsW, joyGetPosEx, JOYCAPSW, JOYINFOEX};

    const SLOTS: usize = 16;
    const JOY_RETURNPOV: u32 = 0x40;
    const JOY_RETURNBUTTONS: u32 = 0x80;

    #[derive(Default)]
    pub struct Slots {
        /// Per WinMM slot: the device seen there (vid, pid, name).
        seen: [Option<(u16, u16, String)>; SLOTS],
        rescan: Option<Instant>,
    }

    impl Slots {
        pub fn poll(&mut self) -> Vec<JoyState> {
            let now = Instant::now();
            let rescan = self.rescan.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(2));
            if rescan {
                self.rescan = Some(now);
            }
            let mut out = Vec::new();
            for (slot, seen) in self.seen.iter_mut().enumerate() {
                if seen.is_none() && !rescan {
                    continue;
                }
                let mut info = JOYINFOEX { dwSize: std::mem::size_of::<JOYINFOEX>() as u32, dwFlags: JOY_RETURNBUTTONS | JOY_RETURNPOV, ..Default::default() };
                // SAFETY: valid, sized out-struct.
                if unsafe { joyGetPosEx(slot as u32, &mut info) } != 0 {
                    *seen = None;
                    continue;
                }
                let (vid, pid, name) = seen.get_or_insert_with(|| caps(slot)).clone();
                out.push(JoyState { vid, pid, name, buttons: u64::from(info.dwButtons) | hat_bits(info.dwPOV) });
            }
            out
        }
    }

    fn caps(slot: usize) -> (u16, u16, String) {
        let mut c = JOYCAPSW::default();
        // SAFETY: valid, sized out-struct.
        if unsafe { joyGetDevCapsW(slot, &mut c, std::mem::size_of::<JOYCAPSW>() as u32) } != 0 {
            return (0, 0, String::new());
        }
        // Copy out first: the struct is packed.
        let (mid, pid, pname) = (c.wMid, c.wPid, c.szPname);
        let generic = String::from_utf16_lossy(&pname).trim_end_matches('\0').to_string();
        // WinMM's own name is often generic; the driver's product name
        // is under the device's OEM key.
        let oem = reg_sz(&format!(r"System\CurrentControlSet\Control\MediaProperties\PrivateProperties\Joystick\OEM\VID_{mid:04X}&PID_{pid:04X}"), "OEMName");
        (mid, pid, oem.filter(|n| !n.trim().is_empty()).unwrap_or(generic))
    }

    /// A string value under HKEY_CURRENT_USER.
    fn reg_sz(key: &str, name: &str) -> Option<String> {
        use windows::core::HSTRING;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
        let mut buf = [0u16; 128];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: buffer and its byte length.
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
        };
        if r.is_err() {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::io::Read;
    use std::time::{Duration, Instant};

    struct Dev {
        path: std::path::PathBuf,
        file: std::fs::File,
        vid: u16,
        pid: u16,
        name: String,
        buttons: u64,
    }

    #[derive(Default)]
    pub struct Devices {
        open: Vec<Dev>,
        rescan: Option<Instant>,
    }

    fn sys_hex(js: &str, what: &str) -> u16 {
        std::fs::read_to_string(format!("/sys/class/input/{js}/device/id/{what}")).ok().and_then(|s| u16::from_str_radix(s.trim(), 16).ok()).unwrap_or(0)
    }

    impl Devices {
        pub fn poll(&mut self) -> Vec<JoyState> {
            let now = Instant::now();
            if self.rescan.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(2)) {
                self.rescan = Some(now);
                for i in 0..16 {
                    let js = format!("js{i}");
                    let path = std::path::PathBuf::from(format!("/dev/input/{js}"));
                    if self.open.iter().any(|d| d.path == path) {
                        continue;
                    }
                    use std::os::unix::fs::OpenOptionsExt;
                    let Ok(file) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&path) else { continue };
                    let name = std::fs::read_to_string(format!("/sys/class/input/{js}/device/name")).unwrap_or_default().trim().to_string();
                    self.open.push(Dev { path, file, vid: sys_hex(&js, "vendor"), pid: sys_hex(&js, "product"), name, buttons: 0 });
                }
            }
            // js_event: u32 time, i16 value, u8 type, u8 number.
            self.open.retain_mut(|d| {
                let mut ev = [0u8; 8];
                loop {
                    match d.file.read(&mut ev) {
                        Ok(8) => {
                            let value = i16::from_ne_bytes([ev[4], ev[5]]);
                            let (kind, n) = (ev[6] & !0x80, ev[7]);
                            if kind == 1 && n < 32 {
                                if value != 0 {
                                    d.buttons |= 1 << n;
                                } else {
                                    d.buttons &= !(1 << n);
                                }
                            }
                        }
                        Ok(_) => return false,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return true,
                        Err(_) => return false, // unplugged
                    }
                }
            });
            self.open.iter().map(|d| JoyState { vid: d.vid, pid: d.pid, name: d.name.clone(), buttons: d.buttons }).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hats_map_to_directions_with_diagonals() {
        assert_eq!(hat_bits(65535), 0, "centred");
        assert_eq!(hat_bits(0), HAT_UP);
        assert_eq!(hat_bits(9000), HAT_RIGHT);
        assert_eq!(hat_bits(18000), HAT_DOWN);
        assert_eq!(hat_bits(27000), HAT_LEFT);
        assert_eq!(hat_bits(4500), HAT_UP | HAT_RIGHT);
        assert_eq!(hat_bits(31500), HAT_UP | HAT_LEFT);
        assert_eq!(hat_bits(35999), HAT_UP);
    }

    #[test]
    fn button_names_count_from_one_and_name_the_hat() {
        assert_eq!(buttons_name(0), "");
        assert_eq!(buttons_name(0b101), "1 + 3");
        assert_eq!(buttons_name((1 << 31) | HAT_DOWN), "32 + Hat ↓");
    }
}

#[cfg(test)]
mod probe {
    /// Lists the game controllers connected now:
    /// `cargo test -p rsoverlay-input joystick_probe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn joystick_probe() {
        let mut j = super::Joysticks::default();
        for s in j.poll() {
            println!("{:04x}:{:04x} {:?} buttons {:#x}", s.vid, s.pid, s.name, s.buttons);
        }
    }
}
