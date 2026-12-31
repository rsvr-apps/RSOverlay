//! VRChat's server status: the Home card / pop-out widget, and the words
//! and colours the wrist chip shares with it.

#[allow(unused_imports)]
use crate::i18n::{tf, tr};
use crate::theme;
use rsoverlay_core::vrcstatus::{Level, Reading, PAGE};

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
                ui.add(egui::Label::new(egui::RichText::new(i).size(theme::SIZE_CAPTION + 1.0).color(level_color(s.level.max(Level::Issues)))).wrap(true));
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
}
