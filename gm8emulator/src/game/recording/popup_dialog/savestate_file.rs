use super::{Dialog, DialogState};
use crate::game::recording::window::EmulatorContext;
use imgui::{ListBox, MouseButton};
use std::path::{Path, PathBuf};

/// Asks for the name of a savestate file, either to save to or to load from
pub struct SavestateFileDialog {
    name: &'static str,
    is_saving: bool,
    is_open: bool,
    input: String,
    /// The savestates in the project folder which don't belong to any slot
    files: Vec<String>,
    result: Option<PathBuf>,
}

impl Dialog for SavestateFileDialog {
    fn show(&mut self, info: &mut EmulatorContext) -> DialogState {
        let frame = info.frame;
        let Some(token) = frame.begin_popup(self.name) else { return DialogState::Closed };
        let mut state = DialogState::Open;

        frame.text(self.name);
        frame.text_disabled("Relative to the project folder, unless it's a full path");
        frame.set_next_item_width(Self::WIDTH);
        if !self.is_open {
            self.is_open = true;
            self.files = Self::find_files(info);
            if self.is_saving {
                self.input = format!("frame{}", info.config.current_frame);
            }
            frame.set_keyboard_focus_here(); // Auto-focus textbox if we just opened the dialog
        }
        let mut submitted = frame
            .input_text("##savestatefile", &mut self.input)
            .enter_returns_true(true)
            .auto_select_all(true)
            .build();
        if frame.is_item_focused() {
            info.keybindings.disable_bindings();
        }

        ListBox::new("##savestatefiles").size([Self::WIDTH, 120.0]).build(frame, || {
            for file in &self.files {
                if frame.selectable_config(file).selected(*file == self.input).allow_double_click(true).build() {
                    self.input = file.clone();
                    // Don't do this when saving, that should always require confirming that the file gets overwritten
                    submitted |= !self.is_saving && frame.is_mouse_double_clicked(MouseButton::Left);
                }
            }
        });

        let path = file_path(info.project_path, &self.input);
        let exists = path.as_ref().map_or(false, |path| path.is_file());
        let button_text = match (self.is_saving, exists) {
            (true, false) => "Save",
            (true, true) => {
                submitted = false; // Pressing enter is not enough to overwrite a file
                "Overwrite"
            },
            (false, _) => "Load",
        };
        let can_submit = path.is_some() && (self.is_saving || exists);

        let disabled = frame.begin_disabled(!can_submit);
        submitted |= frame.button_with_size(button_text, [80.0, 20.0]);
        disabled.end();
        if submitted && can_submit {
            self.result = path;
            frame.close_current_popup();
            state = DialogState::Submit;
        }

        frame.same_line();
        if frame.button_with_size("Cancel", [80.0, 20.0]) {
            frame.close_current_popup();
            state = DialogState::Cancelled;
        }

        if self.is_saving && exists {
            frame.text_colored([1.0, 0.5, 0.5, 1.0], "This file already exists");
        }

        token.end();
        state
    }

    fn get_name(&self) -> &'static str {
        self.name
    }

    fn reset(&mut self) {
        self.input.clear();
        self.files.clear();
        self.result = None;
        self.is_open = false;
    }
}

impl SavestateFileDialog {
    const WIDTH: f32 = 380.0;

    pub fn new(name: &'static str, is_saving: bool) -> Self {
        Self { name, is_saving, is_open: false, input: String::new(), files: Vec::new(), result: None }
    }

    /// Returns the file that was chosen, if show() returned DialogState::Submit
    pub fn take_result(&mut self) -> Option<PathBuf> {
        self.result.take()
    }

    fn find_files(info: &EmulatorContext) -> Vec<String> {
        let mut files: Vec<String> = std::fs::read_dir(info.project_path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && has_bin_extension(path) && !info.save_paths.contains(path))
            .filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .collect();
        files.sort_by_key(|name| name.to_lowercase());
        files
    }
}

fn has_bin_extension(path: &Path) -> bool {
    path.extension().map_or(false, |extension| extension.eq_ignore_ascii_case("bin"))
}

/// The file that the text entered by the user refers to, or None if nothing was entered
fn file_path(project_path: &Path, input: &str) -> Option<PathBuf> {
    // Paths copied from the Windows explorer are surrounded by quotes
    let input = input.trim().trim_matches('"');
    if input.is_empty() || input.ends_with(['/', '\\']) {
        return None;
    }
    let mut path = project_path.join(input);
    if !has_bin_extension(&path) {
        // Don't use set_extension(), it would cut off names like "boss 1.5"
        path = project_path.join(format!("{}.bin", input));
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_paths() {
        let project = Path::new("project");
        assert_eq!(file_path(project, " "), None);
        assert_eq!(file_path(project, "folder/"), None);
        for (input, name) in [("a", "a.bin"), (" a.bin ", "a.bin"), ("a.BIN", "a.BIN"), ("boss 1.5", "boss 1.5.bin")] {
            assert_eq!(file_path(project, input), Some(project.join(name)));
        }
        let absolute = std::env::temp_dir().join("a.bin");
        assert_eq!(file_path(project, &format!("\"{}\"", absolute.display())), Some(absolute));
    }
}
