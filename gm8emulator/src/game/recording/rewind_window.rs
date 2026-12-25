use crate::game::{
    recording::window::{EmulatorContext, Openable, Window},
    rewind::DEFAULT_LIMIT,
};
use ini::Ini;
use std::path::{Path, PathBuf};

// These settings are stored separately, since project.cfg can't be changed without breaking existing projects
const SETTINGS_FILENAME: &str = "settings.ini";
const SECTION: &str = "Rewind";
const LIMIT_KEY: &str = "Frames";
const MAX_LIMIT: usize = 100_000;

/// Gets how many frames can be rewound from the settings of the project.
pub fn load_limit(project_path: &Path) -> usize {
    let settings = Ini::load_from_file(settings_path(project_path)).unwrap_or_default();
    let limit = settings.get_from(Some(SECTION), LIMIT_KEY).and_then(|value| value.trim().parse::<usize>().ok());
    limit.map_or(DEFAULT_LIMIT, |limit| limit.min(MAX_LIMIT))
}

fn save_limit(project_path: &Path, limit: usize) -> Result<(), String> {
    let path = settings_path(project_path);
    let mut settings = if path.exists() { Ini::load_from_file(&path).map_err(|e| e.to_string())? } else { Ini::new() };
    settings.with_section(Some(SECTION)).set(LIMIT_KEY, limit.to_string());
    settings.write_to_file(&path).map_err(|e| e.to_string())
}

fn settings_path(project_path: &Path) -> PathBuf {
    project_path.join(SETTINGS_FILENAME)
}

pub struct RewindWindow {
    /// What's currently entered as the limit, if it's being edited
    new_limit: Option<i32>,
    is_open: bool,
}

impl Openable<Self> for RewindWindow {
    fn window_name() -> &'static str {
        "Rewind"
    }

    fn open(_id: usize) -> Self {
        Self { new_limit: None, is_open: true }
    }
}

impl Window for RewindWindow {
    fn name(&self) -> String {
        Self::window_name().to_owned()
    }

    fn show_window(&mut self, info: &mut EmulatorContext) {
        let mut is_open = self.is_open;
        info.frame.window(self.name()).size([250.0, 135.0], imgui::Condition::FirstUseEver).opened(&mut is_open).build(
            || {
                let available_frames = info.rewind.available_frames(info.config.current_frame);
                let content_width = info.frame.content_region_avail()[0];
                info.frame.disabled(available_frames == 0, || {
                    if info.frame.button_with_size("Rewind Frame", [content_width, 20.0]) {
                        info.rewind_frame();
                    }
                });

                let mut limit = self.new_limit.unwrap_or(info.rewind.limit() as i32);
                info.frame.set_next_item_width(110.0);
                if info.frame.input_int("Frames to keep", &mut limit).step(10).step_fast(100).build() {
                    self.new_limit = Some(limit);
                }
                if info.frame.is_item_active() {
                    info.keybindings.disable_bindings();
                }
                if info.frame.is_item_hovered() {
                    info.frame.tooltip_text(format!("0 turns it off, the maximum is {}", MAX_LIMIT));
                }
                // Don't throw away any states before the whole number was entered
                if !info.frame.is_item_active() {
                    if let Some(limit) = self.new_limit.take() {
                        let limit = limit.clamp(0, MAX_LIMIT as i32) as usize;
                        info.rewind.set_limit(limit);
                        if let Err(error) = save_limit(info.project_path, limit) {
                            *info.err_string = Some(format!("Failed to write {}: {}", SETTINGS_FILENAME, error));
                        }
                    }
                }

                info.frame.text(format!("Available: {} frames", available_frames));
                info.frame.text(format!("Memory: {:.1} MB", info.rewind.size() as f64 / 1_000_000.0));
            },
        );
        self.is_open = is_open;
    }

    fn is_open(&self) -> bool {
        self.is_open
    }
}
