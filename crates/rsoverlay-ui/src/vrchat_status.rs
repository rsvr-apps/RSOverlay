//! VRChat's server status: the Home card / pop-out widget, and the words
//! and colours the wrist chip shares with it.

#[allow(unused_imports)]
use crate::i18n::{tf, tr};
use crate::theme;
use rsoverlay_core::vrcstatus::{Level, News, Reading, PAGE};
use rsoverlay_notify::Notification;

const AMBER: egui::Color32 = egui::Color32::from_rgb(0xF2, 0xA9, 0x3B);

fn level_color(l: Level) -> egui::Color32 {
    match l {
        Level::Ok => theme::CHARGING,
        Level::Maintenance | Level::Issues => AMBER,
        Level::Down => theme::DANGER,
    }
}

/// The wrist chip: short text and its colour.
pub fn chip(r: &Reading) -> (&'static str, egui::Color32) {
    match r {
        Reading::Checking => (tr("VRChat --"), theme::fg_muted()),
        Reading::NoAnswer => (tr("VRChat: no answer"), theme::fg_muted()),
        Reading::Known(s) => (
            match s.level {
                Level::Ok => tr("VRChat OK"),
                Level::Maintenance => tr("VRChat upkeep"),
                Level::Issues => tr("VRChat issues"),
                Level::Down => tr("VRChat down"),
            },
            level_color(s.level),
        ),
    }
}

fn part_word(l: Level) -> &'static str {
    match l {
        Level::Ok => tr("Working"),
        Level::Maintenance => tr("Maintenance"),
        Level::Issues => tr("Problems"),
        Level::Down => tr("Down"),
    }
}

/// VRChat's own words, cut to fit.
fn short(text: &str) -> String {
    const MAX: usize = 180;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= MAX {
        return text;
    }
    let cut: String = text.chars().take(MAX).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a))
}

/// The toast for a piece of news.
pub fn toast(n: &News) -> Notification {
    let words = |i: &rsoverlay_core::vrcstatus::Incident| match (i.name.is_empty(), i.update.is_empty()) {
        (true, _) => tr("Its status page marks servers as failing.").to_owned(),
        (_, true) => i.name.clone(),
        _ => format!("{}: {}", i.name, short(&i.update)),
    };
    let (title, content, sound) = match n {
        News::Problem { level, incident } => {
            (if *level == Level::Down { tr("VRChat is down") } else { tr("VRChat has server problems") }, words(incident), "warning")
        }
        News::Fixed(i) => (tr("VRChat says a fix is in"), words(i), "default"),
        News::Over => (tr("VRChat's servers are fine again"), tr("All servers are working").to_owned(), "default"),
    };
    Notification { message_type: 1, title: title.into(), content, audio_path: sound.into(), source_app: "VRChat status".into(), timeout: 10.0, ..Default::default() }
}

pub fn card(ui: &mut egui::Ui, r: &Reading, accent: egui::Color32) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        crate::views::card_header(ui, crate::icons::SERVER, "VRChat status", accent);
        ui.add_space(6.0);
        let (headline, color) = match r {
            Reading::Checking => (tr("Checking…"), theme::fg_muted()),
            Reading::NoAnswer => (tr("VRChat's status page doesn't answer. Is your internet working?"), theme::fg_muted()),
            Reading::Known(s) => (
                match s.level {
                    Level::Ok => tr("All servers are working"),
                    Level::Maintenance => tr("Maintenance right now"),
                    Level::Issues => tr("Some servers have problems"),
                    Level::Down => tr("VRChat is down"),
                },
                level_color(s.level),
            ),
        };
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, color);
            ui.add(egui::Label::new(egui::RichText::new(headline).font(theme::medium(theme::SIZE_BODY)).color(theme::fg_primary())).wrap(true));
        });
        if let Reading::Known(s) = r {
            for i in &s.incidents {
                ui.add(egui::Label::new(egui::RichText::new(&i.name).size(theme::SIZE_CAPTION + 1.0).color(level_color(s.level.max(Level::Issues)))).wrap(true));
                if !i.update.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(short(&i.update)).size(theme::SIZE_CAPTION).color(theme::fg_muted())).wrap(true));
                }
            }
            ui.add_space(6.0);
            for p in &s.parts {
                ui.horizontal(|ui| {
                    ui.label(theme::body_muted(&p.name));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let c = if p.level == Level::Ok { theme::fg_muted() } else { level_color(p.level) };
                        ui.label(egui::RichText::new(part_word(p.level)).size(theme::SIZE_CAPTION + 1.0).color(c));
                    });
                });
            }
        }
        ui.add_space(6.0);
        if ui.small_button(tr("Open status page")).clicked() {
            rsoverlay_core::update::open_path(PAGE);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsoverlay_core::vrcstatus::Status;

    #[test]
    fn the_chip_only_says_ok_when_it_knows() {
        let known = |level| Reading::Known(Status { level, parts: vec![], incidents: vec![] });
        assert_eq!(chip(&known(Level::Ok)).0, "VRChat OK");
        assert_eq!(chip(&known(Level::Down)), ("VRChat down", theme::DANGER));
        assert_eq!(chip(&Reading::Checking).0, "VRChat --");
        assert_eq!(chip(&Reading::NoAnswer).0, "VRChat: no answer");
    }

    #[test]
    fn toasts_say_what_vrchat_says() {
        let i = rsoverlay_core::vrcstatus::Incident { id: "a".into(), name: "API Performance Issues".into(), update: "word ".repeat(80), fixed: false };
        let t = toast(&News::Problem { level: Level::Issues, incident: i });
        assert_eq!(t.title, "VRChat has server problems");
        assert!(t.content.starts_with("API Performance Issues: word word") && t.content.ends_with('…') && t.content.len() < 230, "{}", t.content);
        assert_eq!(toast(&News::Problem { level: Level::Down, incident: Default::default() }).title, "VRChat is down");
    }
}
