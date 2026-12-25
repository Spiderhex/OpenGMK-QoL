use crate::{
    game::{
        recording::{
            instance_report::InstanceReport,
            window::{EmulatorContext, Openable, Window},
        },
        GetAsset,
    },
    instancelist::InstanceList,
    types::ID,
};
use imgui::{Condition, ListClipper};
use std::collections::HashMap;

/// Lists every object in the game with its number of instances, and the instances of the selected object.
/// Clicking on an instance opens its instance report, like picking it from the game window's context menu does.
pub struct ObjectsWindow {
    is_open: bool,
    search: String,
    show_unused: bool,
    selected_object: Option<ID>,
}

impl Openable<Self> for ObjectsWindow {
    fn window_name() -> &'static str {
        "Objects"
    }

    fn open(_id: usize) -> Self {
        Self::new()
    }
}

// Note: this window doesn't have a stored_kind() on purpose. Versions which don't know about a WindowKind can't parse
// a project.cfg that contains it and would reset the whole file, including the re-record count.
impl Window for ObjectsWindow {
    fn name(&self) -> String {
        Self::window_name().to_owned()
    }

    fn show_window(&mut self, info: &mut EmulatorContext) {
        let mut is_open = self.is_open;
        info.frame
            .window(Self::window_name())
            .opened(&mut is_open)
            .position([500.0, 120.0], Condition::FirstUseEver)
            .size([520.0, 420.0], Condition::FirstUseEver)
            .build(|| {
                info.frame.set_next_item_width(Self::SEARCH_WIDTH);
                info.frame.input_text("##objectsearch", &mut self.search).hint("Search objects").build();
                if info.frame.is_item_active() {
                    info.keybindings.disable_bindings();
                }
                info.frame.same_line();
                info.frame.checkbox("Show objects without instances", &mut self.show_unused);

                let list_width = info.frame.content_region_avail()[0] * 0.5;
                info.frame
                    .child_window("##objects")
                    .size([list_width, 0.0])
                    .border(true)
                    .horizontal_scrollbar(true)
                    .build(|| self.show_objects(info));
                info.frame.same_line();
                info.frame
                    .child_window("##instances")
                    .size([0.0, 0.0])
                    .border(true)
                    .horizontal_scrollbar(true)
                    .build(|| self.show_instances(info));
            });
        self.is_open = is_open;
    }

    fn is_open(&self) -> bool {
        self.is_open
    }
}

impl ObjectsWindow {
    const SEARCH_WIDTH: f32 = 220.0;

    fn new() -> Self {
        Self { is_open: true, search: String::new(), show_unused: false, selected_object: None }
    }

    /// All instances in the room which haven't been destroyed, including deactivated ones
    fn instance_handles(list: &InstanceList) -> impl Iterator<Item = usize> + '_ {
        let mut active = list.iter_by_drawing();
        let mut inactive = list.iter_inactive();
        std::iter::from_fn(move || active.next(list)).chain(std::iter::from_fn(move || inactive.next(list)))
    }

    fn show_objects(&mut self, info: &EmulatorContext) {
        let search = self.search.to_lowercase();
        let instance_list = &info.game.room.instance_list;
        let mut counts: HashMap<ID, usize> = HashMap::new();
        for handle in Self::instance_handles(instance_list) {
            *counts.entry(instance_list.get(handle).object_index.get()).or_default() += 1;
        }

        for (index, object) in info.game.assets.objects.iter().enumerate() {
            let Some(object) = object else { continue };
            let index = index as ID;
            let count = counts.get(&index).copied().unwrap_or(0);
            if count == 0 && !self.show_unused {
                continue;
            }

            let name = object.name.decode(info.game.encoding);
            if !name.to_lowercase().contains(&search) {
                continue;
            }

            if info
                .frame
                .selectable_config(format!("{} ({})###object{}", name, count, index))
                .selected(self.selected_object == Some(index))
                .build()
            {
                self.selected_object = Some(index);
            }
        }
    }

    fn show_instances(&self, info: &mut EmulatorContext) {
        let frame = info.frame;
        let Some((object_index, object)) =
            self.selected_object.and_then(|index| info.game.assets.objects.get_asset(index).map(|object| (index, object)))
        else {
            frame.text_disabled("No object selected");
            return;
        };

        frame.text(object.name.decode(info.game.encoding));
        frame.separator();

        let instance_list = &info.game.room.instance_list;
        let mut handles: Vec<usize> = Self::instance_handles(instance_list)
            .filter(|&handle| instance_list.get(handle).object_index.get() == object_index)
            .collect();
        // Sort by creation order, otherwise the list would get shuffled around whenever the drawing order changes
        handles.sort_by_key(|&handle| instance_list.get(handle).id.get());
        if handles.is_empty() {
            frame.text_disabled("No instances");
            return;
        }

        let mut clicked_id = None;
        // Some objects have thousands of instances, only the visible ones need to be drawn
        for row in ListClipper::new(handles.len() as _).begin(frame).iter() {
            let instance = instance_list.get(handles[row as usize]);
            let id = instance.id.get();
            let is_active = instance.is_active();
            let is_watched = info.config.watched_ids.contains(&id);

            let label = format!(
                "{} ({}, {}){}###instance{}",
                id,
                instance.x.get(),
                instance.y.get(),
                if is_active { "" } else { " [deactivated]" },
                id,
            );
            if frame.selectable_config(label).selected(is_watched).build() {
                clicked_id = Some(id);
            }
            if frame.is_item_hovered() {
                frame.tooltip_text(match (is_watched, is_active) {
                    (true, _) => "Already open as an instance report",
                    (false, true) => "Click to open an instance report",
                    (false, false) => {
                        "Click to open an instance report\nIts values will show once the instance is activated again"
                    },
                });
            }
        }

        if let Some(id) = clicked_id {
            if !info.config.watched_ids.contains(&id) {
                info.config.watched_ids.push(id);
                info.instance_reports.push((id, InstanceReport::new(info.game, id)));
                info.config.save();
            }
        }
    }
}
