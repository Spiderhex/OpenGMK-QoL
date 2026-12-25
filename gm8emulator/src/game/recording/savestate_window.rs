use imgui::{ItemHoveredFlags, StyleColor};
use std::path::{Path, PathBuf};

use crate::{
    game::recording::{
        keybinds::Binding,
        popup_dialog::{savestate_file::SavestateFileDialog, Dialog, DialogState},
        window::{EmulatorContext, Window},
    },
    imgui_utils::*,
    types::Colour,
};

/// Number of slots that every project has
const DEFAULT_SLOTS: usize = 16;
const MAX_SLOTS: usize = 999;

pub fn slot_path(project_path: &Path, slot: usize) -> PathBuf {
    project_path.join(format!("save{}.bin", slot + 1))
}

/// Gets the number of slots of a project. There's always enough of them for all existing files and the selected slot.
pub fn count_slots(project_path: &Path, quicksave_slot: usize) -> usize {
    let last_used = std::fs::read_dir(project_path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| slot_number(entry.file_name().to_str()?))
        .max()
        .unwrap_or(0);
    last_used.max(quicksave_slot + 1).max(DEFAULT_SLOTS)
}

/// Gets the number of the slot (starting at 1) that a file belongs to, if any
fn slot_number(file_name: &str) -> Option<usize> {
    let number = file_name.strip_prefix("save")?.strip_suffix(".bin")?;
    number.parse().ok().filter(|n: &usize| (1..=MAX_SLOTS).contains(n) && n.to_string() == number)
}

// Savestates window
pub struct SaveStateWindow {
    save_dialog: SavestateFileDialog,
    load_dialog: SavestateFileDialog,
}

impl Window for SaveStateWindow {
    fn name(&self) -> String {
        "Savestates".to_owned()
    }

    fn show_window(&mut self, info: &mut EmulatorContext) {
        info.frame
            .window("Savestates")
            .position([306.0, 8.0], imgui::Condition::FirstUseEver)
            .size([225.0, 330.0], imgui::Condition::FirstUseEver)
            .build(|| {
                let slot_count = info.save_paths.len();
                if info.keybind_pressed(Binding::SelectNext) {
                    let mut slot = info.config.quicksave_slot;
                    if slot == slot_count - 1 {
                        slot = 0;
                    } else {
                        slot += 1;
                    }
                    while slot != info.config.quicksave_slot && !info.savestate_set_quicksave_slot(slot) {
                        if slot == slot_count - 1 {
                            slot = 0;
                        } else {
                            slot += 1;
                        }
                    }
                }
                if info.keybind_pressed(Binding::SelectPrevious) {
                    let mut slot = info.config.quicksave_slot;
                    if slot == 0 {
                        slot = slot_count - 1;
                    } else {
                        slot -= 1;
                    }
                    while slot != info.config.quicksave_slot && !info.savestate_set_quicksave_slot(slot) {
                        if slot == 0 {
                            slot = slot_count - 1;
                        } else {
                            slot -= 1;
                        }
                    }
                }

                let rect_size = Vec2(info.frame.window_size()[0], 24.0);
                let pos = Vec2::<f32>::from(info.frame.window_pos())
                    + Vec2::<f32>::from(info.frame.window_content_region_min())
                    - Vec2(8.0, 8.0);
                for i in 0..(slot_count / 2) {
                    let min = Vec2(0.0, ((i * 2 + 1) * 24) as f32);
                    info.frame.rect(min + pos, min + rect_size + pos, Colour::new(1.0, 1.0, 1.0), 15);
                }
                for i in 0..slot_count {
                    // Is this really the way to handle multiple values pushed on the stack in this lib?
                    let button_color = info.frame.push_style_color(StyleColor::Button, [0.98, 0.59, 0.26, 0.4]);
                    let button_hovered_color =
                        info.frame.push_style_color(StyleColor::ButtonHovered, [0.98, 0.59, 0.26, 1.0]);
                    let button_active_color =
                        info.frame.push_style_color(StyleColor::ButtonActive, [0.98, 0.53, 0.06, 1.0]);

                    let y = (24 * i + 21) as f32;
                    if i == info.config.quicksave_slot {
                        let min = Vec2(0.0, (i * 24) as f32);
                        info.frame.rect(min + pos, min + rect_size + pos, Colour::new(0.1, 0.4, 0.2), 255);
                    }
                    if info.frame.button_with_size_and_pos(&format!("Save {}", i + 1), Vec2(60.0, 20.0), Vec2(4.0, y))
                        && *info.game_running
                    {
                        info.savestate_save(i);
                    }

                    button_active_color.end();
                    button_hovered_color.end();
                    button_color.end();

                    if info.savestate_exists(i) {
                        let load_text = format!("Load {}", i + 1);
                        if info.frame.button_with_size_and_pos(&load_text, Vec2(60.0, 20.0), Vec2(75.0, y))
                            && *info.startup_successful
                        {
                            info.savestate_load(i);
                        }

                        let select_text = format!("Select###Select{}", i + 1);
                        if info.frame.button_with_size_and_pos(&select_text, Vec2(60.0, 20.0), Vec2(146.0, y))
                            && info.config.quicksave_slot != i
                        {
                            info.savestate_set_quicksave_slot(i);
                        }
                    }
                }

                self.show_buttons(info, (24 * slot_count + 27) as f32);
            });
    }

    fn is_open(&self) -> bool {
        true
    }

    fn handle_modal(&mut self, info: &mut EmulatorContext) -> bool {
        let save_state = self.save_dialog.show(info);
        if let (DialogState::Submit, Some(path)) = (&save_state, self.save_dialog.take_result()) {
            info.savestate_save_to_file(&path);
        }
        let load_state = self.load_dialog.show(info);
        if let (DialogState::Submit, Some(path)) = (&load_state, self.load_dialog.take_result()) {
            info.savestate_load_from_file(&path);
        }
        matches!(save_state, DialogState::Open) || matches!(load_state, DialogState::Open)
    }
}

impl SaveStateWindow {
    pub fn new() -> Self {
        SaveStateWindow {
            save_dialog: SavestateFileDialog::new("Save savestate to file", true),
            load_dialog: SavestateFileDialog::new("Load savestate from file", false),
        }
    }

    /// Shows the buttons below the slots
    fn show_buttons(&mut self, info: &mut EmulatorContext, y: f32) {
        const SIZE: Vec2<f32> = Vec2(98.0, 20.0);
        let frame = info.frame;

        let can_add = info.save_paths.len() < MAX_SLOTS;
        let disabled = frame.begin_disabled(!can_add);
        if frame.button_with_size_and_pos("Add slot", SIZE, Vec2(4.0, y)) {
            let path = slot_path(info.project_path, info.save_paths.len());
            info.save_paths.push(path);
        }
        disabled.end();

        // Only empty slots can be removed. Otherwise it would just be back the next time the project is opened,
        // and deleting savestates here would make it too easy to lose them by accident.
        let last_slot = info.save_paths.len() - 1;
        let reason = if last_slot < DEFAULT_SLOTS {
            Some(format!("There are always at least {} slots", DEFAULT_SLOTS))
        } else if info.savestate_exists(last_slot) {
            Some(format!("Slot {} is not empty", last_slot + 1))
        } else if last_slot == info.config.quicksave_slot {
            Some(format!("Slot {} is currently selected", last_slot + 1))
        } else {
            None
        };
        let disabled = frame.begin_disabled(reason.is_some());
        if frame.button_with_size_and_pos("Remove slot", SIZE, Vec2(106.0, y)) {
            info.save_paths.pop();
        }
        disabled.end();
        if let Some(reason) = reason {
            if frame.is_item_hovered_with_flags(ItemHoveredFlags::ALLOW_WHEN_DISABLED) {
                frame.tooltip_text(reason);
            }
        }

        if frame.button_with_size_and_pos("Save file...", SIZE, Vec2(4.0, y + 24.0)) && *info.game_running {
            info.request_modal(&mut self.save_dialog);
        }
        if frame.button_with_size_and_pos("Load file...", SIZE, Vec2(106.0, y + 24.0)) && *info.startup_successful {
            info.request_modal(&mut self.load_dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::slot_number;

    #[test]
    fn slot_numbers() {
        assert_eq!(slot_number("save1.bin"), Some(1));
        assert_eq!(slot_number("save20.bin"), Some(20));
        for name in ["save.bin", "save0.bin", "save01.bin", "save+1.bin", "save1000.bin", "save1.gmtas", "a.bin"] {
            assert_eq!(slot_number(name), None, "{}", name);
        }
    }
}
