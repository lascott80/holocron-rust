//! User preferences matching `src/shared/settings.ts`.

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub reopen_last_vault: bool,
    pub update_links_on_move: bool,
    pub update_heading_links: bool,
    pub name_notes_from_first_line: bool,
    pub auto_merge_external_changes: bool,
    pub appearance: String,
    pub accent: String,
    pub dark_theme: String,
    pub light_theme: String,
    pub show_formatting_bar: bool,
    pub formatting_bar_density: String,
    pub editor_font: String,
    pub editor_font_family: String,
    pub editor_font_size: u32,
    pub editor_line_width: u32,
    pub editor_line_height: f64,
    pub paragraph_spacing: String,
    pub reading_font: String,
    pub reading_font_family: String,
    pub ui_font_family: String,
    pub dark_images: String,
    pub code_line_numbers: bool,
    pub show_heading_trail: bool,
    pub reveal_markup: String,
    pub fetch_link_titles: bool,
    pub readable_line_length: bool,
    pub backlinks_in_note: bool,
    pub typewriter_mode: bool,
    pub word_goal: u32,
    pub attachment_folder: String,
    pub attachment_layout: String,
    pub auto_ocr_on_paste: bool,
    pub templates_folder: String,
    pub daily_note_folder: String,
    pub daily_note_format: String,
    pub daily_note_template: String,
    pub open_daily_note_on_launch: bool,
    pub check_for_updates: bool,
    pub spell_check: bool,
    pub spell_check_languages: Vec<String>,
    pub quick_capture_enabled: bool,
    pub quick_capture_shortcut: String,
    pub quick_capture_target: String,
    pub quick_capture_inbox: String,
    pub run_in_background: bool,
    pub launch_at_login: bool,
    pub editor_mode: String,
    pub last_editing_mode: String,
    pub file_sort: String,
    pub keep_history: bool,
    pub hotkeys: HashMap<String, Option<String>>,
    pub show_inspector: bool,
    pub show_sidebar: bool,
    pub inspector_tab: String,
    pub tags_expanded: bool,
    pub tag_sort: String,
    pub bookmarks_expanded: bool,
    pub properties_expanded: bool,
    pub settings_tab: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            reopen_last_vault: true,
            update_links_on_move: true,
            update_heading_links: true,
            name_notes_from_first_line: true,
            auto_merge_external_changes: true,
            appearance: "system".into(),
            accent: "kyber".into(),
            dark_theme: "holocron-dark".into(),
            light_theme: "holocron-light".into(),
            show_formatting_bar: true,
            formatting_bar_density: "full".into(),
            editor_font: "mono".into(),
            editor_font_family: String::new(),
            editor_font_size: 16,
            editor_line_width: 720,
            editor_line_height: 1.65,
            paragraph_spacing: "normal".into(),
            reading_font: "same".into(),
            reading_font_family: String::new(),
            ui_font_family: String::new(),
            dark_images: "normal".into(),
            code_line_numbers: false,
            show_heading_trail: true,
            reveal_markup: "line".into(),
            fetch_link_titles: true,
            readable_line_length: true,
            backlinks_in_note: false,
            typewriter_mode: false,
            word_goal: 0,
            attachment_folder: "Attachments".into(),
            attachment_layout: "perNote".into(),
            auto_ocr_on_paste: false,
            templates_folder: "Templates".into(),
            daily_note_folder: "Daily".into(),
            daily_note_format: "YYYY-MM-DD".into(),
            daily_note_template: String::new(),
            open_daily_note_on_launch: false,
            check_for_updates: true,
            spell_check: true,
            spell_check_languages: Vec::new(),
            quick_capture_enabled: true,
            quick_capture_shortcut: "Super+Alt+N".into(),
            quick_capture_target: "daily".into(),
            quick_capture_inbox: "Inbox.md".into(),
            run_in_background: true,
            launch_at_login: false,
            editor_mode: "livePreview".into(),
            last_editing_mode: "livePreview".into(),
            file_sort: "name".into(),
            keep_history: true,
            hotkeys: HashMap::new(),
            show_inspector: true,
            show_sidebar: true,
            inspector_tab: "outline".into(),
            tags_expanded: true,
            tag_sort: "count".into(),
            bookmarks_expanded: true,
            properties_expanded: false,
            settings_tab: "general".into(),
        }
    }
}

impl Settings {
    pub fn apply_patch(&mut self, key: &str, value: serde_json::Value) {
        if let Ok(mut map) = serde_json::to_value(&*self) {
            if let Some(obj) = map.as_object_mut() {
                obj.insert(key.to_string(), value);
                if let Ok(updated) = serde_json::from_value::<Settings>(map) {
                    *self = updated;
                }
            }
        }
    }
}
