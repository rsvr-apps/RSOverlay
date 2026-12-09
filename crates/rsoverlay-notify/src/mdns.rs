//! mDNS / DNS-SD advert for the notification server, so companion apps on
//! other devices (a phone forwarding its notifications, another PC) can
//! find it without typing an address. Only while network access is on.
//!
//! Service type `_rsoverlay._tcp.local.`, TXT records:
//! `path=/api/v1/send` (the XSOverlay-compatible endpoint), `api=xsoverlay`
//! and `auth=token` (the token is never advertised: the user copies it
//! from Settings into the app once).

use anyhow::{Context, Result};
use mdns_sd::{ServiceDaemon, ServiceInfo};

pub const SERVICE: &str = "_rsoverlay._tcp.local.";

/// The running advert; dropping it says goodbye on the network.
pub struct Advert(ServiceDaemon);

impl Drop for Advert {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

/// Advertise the notification server on `port`.
pub fn advertise(port: u16) -> Result<Advert> {
    let daemon = ServiceDaemon::new().context("starting mDNS")?;
    let label = host_label(std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok().as_deref());
    let host = format!("{label}.local.");
    let props: &[(&str, &str)] = &[("path", "/api/v1/send"), ("api", "xsoverlay"), ("auth", "token")];
    let info = ServiceInfo::new(SERVICE, &format!("RSOverlay {label}"), &host, "", port, props)
        .context("mDNS service record")?
        .enable_addr_auto();
    daemon.register(info).context("registering the mDNS service")?;
    tracing::info!("mDNS: advertising {SERVICE} on port {port} as {host}");
    Ok(Advert(daemon))
}

/// A DNS label from the computer's name: lowercase letters, digits and
/// hyphens, at most 63 characters; "rsoverlay" when nothing is left.
pub fn host_label(name: Option<&str>) -> String {
    let s: String = name
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(63)
        .collect();
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "rsoverlay".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_labels_are_valid_dns_labels() {
        assert_eq!(host_label(Some("DESKTOP-AB12CD")), "desktop-ab12cd");
        assert_eq!(host_label(Some("Abbey's PC")), "abbey-s-pc");
        assert_eq!(host_label(Some("--")), "rsoverlay");
        assert_eq!(host_label(None), "rsoverlay");
        assert_eq!(host_label(Some("ä")), "rsoverlay");
        assert_eq!(host_label(Some(&"x".repeat(80))).len(), 63);
    }

    /// Advertises for real and finds itself (needs a network; run by hand:
    /// `cargo test -p rsoverlay-notify mdns -- --ignored`).
    #[test]
    #[ignore]
    fn the_advert_is_found_on_this_machine() {
        let _a = advertise(42099).unwrap();
        let browser = ServiceDaemon::new().unwrap();
        let rx = browser.browse(SERVICE).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = ev {
                assert_eq!(info.get_port(), 42099);
                assert_eq!(info.get_property_val_str("path"), Some("/api/v1/send"));
                return;
            }
        }
        panic!("advert not seen");
    }
}
