//! How terminals set their text: the face ordinary text is drawn in, the row height, the
//! space between characters and whether bold and italic are drawn. All of it is local and
//! applies at once; the family and its fallbacks are `Settings::font_family` and
//! `Settings::font_fallbacks`, which also apply live.
use serde::{Deserialize, Serialize};

/// The face of the terminal family that ordinary text is drawn in. A value this version
/// doesn't know reads as Regular.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontStyle {
    Italic,
    Bold,
    BoldItalic,
    #[default]
    #[serde(other)]
    Regular,
}
impl FontStyle {
    /// The four styles understood by older settings files.
    pub const ALL: [FontStyle; 4] = [
        FontStyle::Regular,
        FontStyle::Italic,
        FontStyle::Bold,
        FontStyle::BoldItalic,
    ];
    pub fn name(self) -> &'static str {
        match self {
            FontStyle::Regular => "Regular",
            FontStyle::Italic => "Italic",
            FontStyle::Bold => "Bold",
            FontStyle::BoldItalic => "Bold Italic",
        }
    }
    pub fn bold(self) -> bool {
        matches!(self, FontStyle::Bold | FontStyle::BoldItalic)
    }
    pub fn italic(self) -> bool {
        matches!(self, FontStyle::Italic | FontStyle::BoldItalic)
    }
}

/// Which of the bold and italic attributes programs set are drawn. One that isn't drawn
/// shows in the family's ordinary face. A value this version doesn't know reads as Both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoldItalic {
    BoldOnly,
    ItalicOnly,
    Neither,
    #[default]
    #[serde(other)]
    Both,
}
impl BoldItalic {
    /// In the order the control lists them.
    pub const ALL: [BoldItalic; 4] = [
        BoldItalic::Both,
        BoldItalic::BoldOnly,
        BoldItalic::ItalicOnly,
        BoldItalic::Neither,
    ];
    pub fn name(self) -> &'static str {
        match self {
            BoldItalic::Both => "Both",
            BoldItalic::BoldOnly => "Bold only",
            BoldItalic::ItalicOnly => "Italic only",
            BoldItalic::Neither => "Neither",
        }
    }
    pub fn bold(self) -> bool {
        matches!(self, BoldItalic::Both | BoldItalic::BoldOnly)
    }
    pub fn italic(self) -> bool {
        matches!(self, BoldItalic::Both | BoldItalic::ItalicOnly)
    }
}

/// New settings always use percentages. Older clients saved points as "px".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpacingUnit {
    Px,
    #[default]
    #[serde(other)]
    Percent,
}

/// Allowed adjustments relative to the natural row height and glyph advance.
const LINE_HEIGHT: (i16, i16) = (-20, 100);
const SPACING: (i16, i16) = (-30, 100);

/// Settings shared by the terminal grid and its preview.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Typography {
    pub style: FontStyle,
    /// OpenType weights for the regular and bold faces, including their italic styles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal_weight: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold_weight: Option<u16>,
    /// Percent added to the row height the font size gives; 0 is that height.
    pub line_height: i16,
    /// Percent added to each character width after migration at startup.
    pub spacing: i16,
    pub spacing_unit: SpacingUnit,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ligatures: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kerning: bool,
    pub bold_italic: BoldItalic,
}
impl Typography {
    pub fn normal_weight(&self) -> u16 {
        // Old settings chose Bold and Bold Italic as the base style.
        if self.style.bold() {
            return self.bold_weight();
        }
        self.normal_weight
            .filter(|w| (1..=1000).contains(w))
            .unwrap_or(400)
    }

    /// Keep a legacy bold style looking the same until the user picks a new weight.
    pub fn set_normal_weight(&mut self, weight: u16) {
        self.style = if self.style.italic() {
            FontStyle::Italic
        } else {
            FontStyle::Regular
        };
        self.normal_weight = (weight != 400).then_some(weight);
    }

    pub fn set_bold_weight(&mut self, weight: u16) {
        if self.style.bold() {
            self.set_normal_weight(self.normal_weight());
        }
        self.bold_weight = (weight != 700).then_some(weight);
    }

    pub fn toggle_italic(&mut self) {
        self.set_normal_weight(self.normal_weight());
        self.style = if self.style.italic() {
            FontStyle::Regular
        } else {
            FontStyle::Italic
        };
    }

    pub fn bold_weight(&self) -> u16 {
        self.bold_weight
            .filter(|w| (1..=1000).contains(w))
            .unwrap_or(700)
    }

    /// Shaping a run assumes the font's natural advance. With extra or reduced
    /// spacing, draw each cell separately and keep both choices for the return to 0%.
    pub fn shaping_available(&self) -> bool {
        self.spacing() == 0
    }

    pub fn kerning_effective(&self) -> bool {
        self.kerning && self.shaping_available()
    }

    pub fn ligatures_effective(&self) -> bool {
        self.ligatures && self.shaping_available()
    }

    /// The row height adjustment, within its range whatever the file said.
    pub fn line_height(&self) -> i16 {
        self.line_height.clamp(LINE_HEIGHT.0, LINE_HEIGHT.1)
    }

    /// Convert a legacy point value once, using the original font's advance in points.
    /// Later changes of font or size keep the resulting percentage.
    fn migrate_spacing(&mut self, advance: f32) {
        if self.spacing_unit == SpacingUnit::Px {
            let points = f32::from(self.spacing.clamp(-3, 12));
            self.spacing = ((points * 100. / advance).round() as i16).clamp(SPACING.0, SPACING.1);
            self.spacing_unit = SpacingUnit::Percent;
        }
    }

    pub fn spacing(&self) -> i16 {
        self.spacing.clamp(SPACING.0, SPACING.1)
    }

    pub fn step_line_height(&mut self, direction: i16) {
        self.line_height =
            (self.line_height() + direction.signum()).clamp(LINE_HEIGHT.0, LINE_HEIGHT.1);
    }

    pub fn step_spacing(&mut self, direction: i16) {
        self.spacing = (self.spacing() + direction.signum()).clamp(SPACING.0, SPACING.1);
    }

    /// What multiplies the row height the font size gives.
    pub fn line_scale(&self) -> f32 {
        1. + f32::from(self.line_height()) / 100.
    }
}

impl super::Settings {
    /// Only a nonzero point value needs the launch font. Save the conversion
    /// before another window can measure it at a different size. A read-only
    /// file still works in memory, just as it does for the font size migration.
    pub fn migrate_character_spacing(
        &mut self,
        path: &std::path::Path,
        advance_in_points: impl FnOnce(&Typography) -> f32,
    ) {
        let font = &mut self.terminal.font;
        if font.spacing_unit != SpacingUnit::Px {
            return;
        }
        if font.spacing == 0 {
            font.spacing_unit = SpacingUnit::Percent;
            return;
        }
        font.migrate_spacing(advance_in_points(font));
        if let Err(error) = self.save_merged(path) {
            eprintln!("Could not save terminal spacing as a percentage: {error:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn a_file_from_before_these_settings_loads_with_their_defaults() {
        let old: Settings =
            serde_json::from_str(r#"{"font_family": "Hack", "terminal": {"cursor_style": "bar"}}"#)
                .unwrap();
        let font = old.terminal.font;
        assert_eq!(font, Typography::default());
        assert_eq!(font.style, FontStyle::Regular);
        assert_eq!((font.normal_weight(), font.bold_weight()), (400, 700));
        assert_eq!((font.line_height, font.spacing), (0, 0));
        assert_eq!(font.spacing_unit, SpacingUnit::Percent);
        assert_eq!(font.bold_italic, BoldItalic::Both);
        assert_eq!(font.line_scale(), 1.);
    }

    #[test]
    fn a_partial_font_group_preserves_cursor_selection_and_top_level_keys() {
        let settings: Settings = serde_json::from_str(
            r#"{
            "font_family":"Joe's Mono", "font_fallbacks":["Fallback One","Fallback Two"],
            "font_size":17, "generated_titles":true,
            "terminal":{"font":{"line_height":20}, "cursor_style":"bar",
                "cursor_force":true, "primary_selection":true, "copy_on_selection":true}
        }"#,
        )
        .unwrap();
        let font = &settings.terminal.font;
        assert_eq!(font.line_height, 20);
        assert_eq!(font.style, FontStyle::Regular);
        assert_eq!(font.bold_italic, BoldItalic::Both);
        assert_eq!(font.spacing, 0);
        assert!(
            settings.terminal.cursor_force
                && settings.terminal.primary_selection
                && settings.terminal.copy_on_selection
        );
        let value = serde_json::to_value(settings).unwrap();
        assert_eq!(value["font_family"], "Joe's Mono");
        assert_eq!(
            value["font_fallbacks"],
            serde_json::json!(["Fallback One", "Fallback Two"])
        );
        assert_eq!(value["font_size"], 17.);
        assert_eq!(value["generated_titles"], true);
        assert!(value["terminal"].get("font_family").is_none());
    }

    #[test]
    fn unknown_values_and_numbers_out_of_range_still_load() {
        let newer: Settings = serde_json::from_str(
            r#"{"terminal": {"font": {"style": "condensed", "bold_italic": "underline",
                "normal_weight": 0, "bold_weight": 1001,
                "spacing_unit": "em", "line_height": 900, "spacing": -40}}}"#,
        )
        .unwrap();
        let font = newer.terminal.font;
        assert_eq!(font.style, FontStyle::Regular);
        assert_eq!(font.bold_italic, BoldItalic::Both);
        assert_eq!(font.spacing_unit, SpacingUnit::Percent);
        // The file's numbers are kept as written and read within range.
        assert_eq!((font.line_height(), font.spacing()), (100, -30));
        assert_eq!((font.normal_weight(), font.bold_weight()), (400, 700));
        assert_eq!(font.line_scale(), 2.);
    }

    #[test]
    fn each_step_is_one_percent_within_the_allowed_ranges() {
        let mut font = Typography::default();
        for n in 1..=105 {
            font.step_line_height(1);
            font.step_spacing(1);
            assert_eq!((font.line_height, font.spacing), (n.min(100), n.min(100)));
        }
        for n in (-35..100).rev() {
            font.step_line_height(-1);
            font.step_spacing(-1);
            assert_eq!((font.line_height, font.spacing), (n.max(-20), n.max(-30)));
        }
    }

    #[test]
    fn old_point_spacing_converts_once_and_rounds_to_the_nearest_percent() {
        for (points, width, percent) in [
            (0, 7., 0),
            (1, 7., 14),
            (-2, 7., -29),
            (-3, 6., -30),
            (12, 8., 100),
        ] {
            let mut font: Typography = serde_json::from_value(serde_json::json!({
                "spacing": points, "spacing_unit": "px"
            }))
            .unwrap();
            font.migrate_spacing(width);
            assert_eq!(
                (font.spacing, font.spacing_unit),
                (percent, SpacingUnit::Percent)
            );
            font.migrate_spacing(width * 2.);
            assert_eq!(font.spacing, percent);
            assert_eq!(
                serde_json::to_value(font).unwrap()["spacing_unit"],
                "percent"
            );
        }
    }

    #[test]
    fn ligatures_require_both_the_preference_and_zero_spacing() {
        for ligatures in [true, false] {
            for spacing in [-1, 0, 1] {
                let font = Typography {
                    ligatures,
                    spacing,
                    ..Default::default()
                };
                assert_eq!(font.ligatures_effective(), ligatures && spacing == 0);
            }
        }
    }

    #[test]
    fn old_bold_styles_keep_their_weight_when_adjusting_other_controls() {
        let mut font = Typography {
            style: FontStyle::BoldItalic,
            bold_weight: Some(800),
            ..Default::default()
        };
        assert_eq!(font.normal_weight(), 800);
        font.set_bold_weight(600);
        assert_eq!((font.style, font.normal_weight()), (FontStyle::Italic, 800));
        font.toggle_italic();
        assert_eq!(
            (font.style, font.normal_weight()),
            (FontStyle::Regular, 800)
        );
        font.set_normal_weight(400);
        assert_eq!((font.normal_weight, font.bold_weight), (None, Some(600)));
    }

    #[test]
    fn unmarked_point_spacing_converts_once_and_survives_a_second_window() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        std::fs::write(&path, r#"{"terminal":{"font":{"spacing":1,"future":42}}}"#).unwrap();

        let mut first = Settings::load(&path).unwrap();
        assert_eq!(first.terminal.font.spacing_unit, SpacingUnit::Px);
        first.migrate_character_spacing(&path, |_| 8.);
        assert_eq!(first.terminal.font.spacing, 13);

        let mut peer = Settings::load(&path).unwrap();
        peer.migrate_character_spacing(&path, |_| panic!("already converted"));
        first.terminal.font.step_spacing(1);
        first.save_merged(&path).unwrap();
        peer.terminal.font.step_line_height(1);
        peer.save_merged(&path).unwrap();

        let disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let font = &disk["terminal"]["font"];
        assert_eq!(font["spacing_unit"], "percent");
        assert_eq!(font["spacing"], 14);
        assert_eq!(font["line_height"], 1);
        assert_eq!(font["future"], 42);
    }

    #[test]
    fn merged_saves_keep_the_unit_with_the_spacing_for_older_clients() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        std::fs::write(&path, r#"{"terminal":{"font":{"line_height":2}}}"#).unwrap();
        let mut spacing = Settings::load(&path).unwrap();
        let mut height = Settings::load(&path).unwrap();
        spacing.terminal.font.step_spacing(1);
        spacing.save_merged(&path).unwrap();
        height.terminal.font.step_line_height(1);
        height.save_merged(&path).unwrap();
        let disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let font = &disk["terminal"]["font"];
        assert_eq!(font["line_height"], 3);
        assert_eq!(font["spacing"], 1);
        assert_eq!(font["spacing_unit"], "percent");
    }

    #[test]
    fn every_choice_round_trips_through_a_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rex-typography.json");
        for style in FontStyle::ALL {
            for bold_italic in BoldItalic::ALL {
                let font = Typography {
                    style,
                    normal_weight: Some(350),
                    bold_weight: Some(800),
                    line_height: 20,
                    spacing: -2,
                    spacing_unit: SpacingUnit::Percent,
                    ligatures: true,
                    kerning: true,
                    bold_italic,
                };
                let mut settings = Settings::default();
                settings.terminal.font = font.clone();
                settings.save(&path).unwrap();
                assert_eq!(Settings::load(&path).unwrap().terminal.font, font);
            }
        }
    }
}
