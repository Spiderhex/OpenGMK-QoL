use crate::{
    game::{
        recording::window::{EmulatorContext, Openable, Window},
        Game,
    },
    gml::{mappings, Context, Value},
    instance::Field,
    types::ID,
};
use imgui::{Condition, MouseButton, TableFlags, TreeNodeFlags};
use std::{collections::HashMap, fmt, fs, io, path::PathBuf};

#[derive(Clone, PartialEq)]
pub enum WatchTarget {
    /// Every instance of the object with this name and of its children
    Object(String),
    /// The instance with this ID
    Instance(ID),
}

/// A variable the user wants to keep an eye on. Displayed, typed in and saved as `object.variable` or `id.variable`.
#[derive(Clone, PartialEq)]
pub struct WatchExpression {
    pub target: WatchTarget,
    pub variable: String,
}

impl WatchExpression {
    fn parse(text: &str) -> Option<Self> {
        let (target, variable) = text.rsplit_once('.')?;
        let (target, variable) = (target.trim(), variable.trim());
        if target.is_empty() || split_index(variable).is_none() {
            return None;
        }
        Some(Self {
            target: match target.parse() {
                Ok(id) => WatchTarget::Instance(id),
                Err(_) => WatchTarget::Object(target.to_owned()),
            },
            variable: variable.to_owned(),
        })
    }
}

impl fmt::Display for WatchExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.target {
            WatchTarget::Object(name) => write!(f, "{}.{}", name, self.variable),
            WatchTarget::Instance(id) => write!(f, "{}.{}", id, self.variable),
        }
    }
}

/// Splits a variable into its name and array index, if it has one. Returns None if it isn't valid.
/// Two-dimensional indices are converted to the one-dimensional index that GM8 stores them at.
fn split_index(variable: &str) -> Option<(&str, Option<u32>)> {
    let (name, index) = match variable.split_once('[') {
        Some((name, rest)) => {
            let index = rest.trim_end().strip_suffix(']')?;
            let index = match index.split_once(',') {
                Some((i, j)) => {
                    let (i, j) = (i.trim().parse::<u32>().ok()?, j.trim().parse::<u32>().ok()?);
                    if i >= 32000 || j >= 32000 {
                        return None;
                    }
                    i * 32000 + j
                },
                None => index.trim().parse().ok()?,
            };
            (name.trim_end(), Some(index))
        },
        None => (variable, None),
    };
    let is_valid = !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    if is_valid { Some((name, index)) } else { None }
}

/// The value of a watched variable in one instance
struct WatchValue {
    id: ID,
    label: String,
    /// None if the variable isn't set
    value: Option<String>,
    changed: bool,
}

struct Watch {
    expression: WatchExpression,
    values: Vec<WatchValue>,
}

impl Watch {
    fn refresh(&mut self, game: &Game) {
        let old_values: HashMap<ID, Option<String>> = self.values.drain(..).map(|v| (v.id, v.value)).collect();

        let object_index = match &self.expression.target {
            WatchTarget::Object(name) => {
                let index = game
                    .assets
                    .objects
                    .iter()
                    .position(|o| o.as_ref().map_or(false, |o| o.name.decode(game.encoding) == name.as_str()));
                match index {
                    Some(index) => Some(index as ID),
                    None => return,
                }
            },
            WatchTarget::Instance(_) => None,
        };

        let list = &game.room.instance_list;
        let mut active = list.iter_by_drawing();
        let mut inactive = list.iter_inactive();
        while let Some(handle) = active.next(list).or_else(|| inactive.next(list)) {
            let instance = list.get(handle);
            let id = instance.id.get();
            let is_watched = match (&self.expression.target, object_index) {
                (WatchTarget::Instance(target), _) => *target == id,
                (_, Some(index)) => instance.parents.borrow().contains(&index),
                _ => false,
            };
            if !is_watched {
                continue;
            }

            let mut label = id.to_string();
            if object_index != Some(instance.object_index.get()) {
                // Only show the name if it's not already clear from the watched object
                use crate::game::GetAsset;
                if let Some(object) = game.assets.objects.get_asset(instance.object_index.get()) {
                    label = format!("{} ({})", label, object.name.decode(game.encoding));
                }
            }
            if !instance.is_active() {
                label.push_str(" [deactivated]");
            }

            let value = read_variable(game, handle, &self.expression.variable);
            let changed = old_values.get(&id).map_or(false, |old| *old != value);
            self.values.push(WatchValue { id, label, value, changed });
        }
        // Sort by creation order, otherwise the values would get shuffled around whenever the drawing order changes
        self.values.sort_by_key(|v| v.id);
    }
}

/// Reads a variable of an instance without modifying anything about the game. Returns None if it isn't set.
fn read_variable(game: &Game, handle: usize, variable: &str) -> Option<String> {
    let (name, index) = split_index(variable)?;

    let value = if let Some((_, var)) = mappings::INSTANCE_VARIABLES.iter().find(|(n, _)| *n == name) {
        let context = Context::with_single_instance(handle);
        game.get_instance_var(handle, var, index.unwrap_or(0), &context).ok()?
    } else {
        // Don't use get_field_id() here as that registers unknown names, which would end up in savestates
        let field_id = game.compiler.find_field_id(name.as_bytes())?;
        let fields = game.room.instance_list.get(handle).fields.borrow();
        match (fields.get(&field_id)?, index) {
            (Field::Array(values), None) => return Some(format!("<array with {} values>", values.len())),
            (field, index) => field.get(index.unwrap_or(0))?,
        }
    };

    Some(match value {
        Value::Real(real) => real.to_string(),
        Value::Str(string) => format!("\"{}\"", string.decode(game.encoding)),
    })
}

/// The watched variables of a project. This is separate from the window so that they're kept while it's closed.
pub struct WatchList {
    path: PathBuf,
    watches: Vec<Watch>,
    /// Set to request opening the watch window, if it isn't open already
    pub open_window: bool,
}

impl WatchList {
    // This is a separate file since adding anything to project.cfg would make it unreadable for other versions
    const FILE_NAME: &'static str = "watches.txt";

    /// Loads the watched variables of a project. The file contains one of them per line.
    pub fn load(project_path: &PathBuf, game: &Game) -> Self {
        let path = project_path.join(Self::FILE_NAME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    println!("Warning: Couldn't read {}: {}", Self::FILE_NAME, e);
                }
                String::new()
            },
        };

        let mut watches: Vec<Watch> = Vec::new();
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            match WatchExpression::parse(line) {
                Some(expression) => {
                    if !watches.iter().any(|w| w.expression == expression) {
                        watches.push(Watch { expression, values: Vec::new() });
                    }
                },
                None => println!("Warning: Ignoring invalid line in {}: {}", Self::FILE_NAME, line),
            }
        }

        let mut list = Self { path, watches, open_window: false };
        list.refresh(game);
        list
    }

    /// Saves the watched variables. If that failed it will return a description of the error, otherwise None
    fn save(&self) -> Option<String> {
        let text: String = self.watches.iter().map(|w| format!("{}\n", w.expression)).collect();
        fs::write(&self.path, text).err().map(|e| format!("{} was not saved because of an error: {}", Self::FILE_NAME, e))
    }

    /// Updates all values and marks the ones which are different from the last time this was called
    pub fn refresh(&mut self, game: &Game) {
        for watch in &mut self.watches {
            watch.refresh(game);
        }
    }

    /// Adds a variable to the end of the list, unless it's already on there.
    /// If saving the list failed it will return a description of the error, otherwise None
    pub fn add(&mut self, expression: WatchExpression, game: &Game) -> Option<String> {
        if self.watches.iter().any(|w| w.expression == expression) {
            return None;
        }
        let mut watch = Watch { expression, values: Vec::new() };
        watch.refresh(game);
        self.watches.push(watch);
        self.save()
    }
}

/// Shows the current values of the watched variables
pub struct WatchWindow {
    is_open: bool,
    input: String,
    input_error: Option<String>,
}

impl Openable<Self> for WatchWindow {
    fn window_name() -> &'static str {
        "Watch"
    }

    fn open(_id: usize) -> Self {
        Self { is_open: true, input: String::new(), input_error: None }
    }
}

// Note: this window doesn't have a stored_kind() on purpose. Versions which don't know about a WindowKind can't parse
// a project.cfg that contains it and would reset the whole file, including the re-record count.
impl Window for WatchWindow {
    fn name(&self) -> String {
        Self::window_name().to_owned()
    }

    fn show_window(&mut self, info: &mut EmulatorContext) {
        let mut is_open = self.is_open;
        info.frame
            .window(Self::window_name())
            .opened(&mut is_open)
            .position([930.0, 120.0], Condition::FirstUseEver)
            .size([340.0, 360.0], Condition::FirstUseEver)
            .build(|| {
                self.show_input(info);
                info.frame.separator();
                info.frame.child_window("##watches").build(|| Self::show_watches(info));
            });
        self.is_open = is_open;
    }

    fn is_open(&self) -> bool {
        self.is_open
    }
}

impl WatchWindow {
    const ADD_BUTTON_WIDTH: f32 = 50.0;
    const CHANGED_COLOUR: [f32; 4] = [1.0, 0.85, 0.3, 1.0];
    const ERROR_COLOUR: [f32; 4] = [1.0, 0.5, 0.5, 1.0];

    fn show_input(&mut self, info: &mut EmulatorContext) {
        let frame = info.frame;
        frame.set_next_item_width(-(Self::ADD_BUTTON_WIDTH + 8.0));
        let mut submitted = frame
            .input_text("##watchinput", &mut self.input)
            .hint("object.variable or id.variable")
            .enter_returns_true(true)
            .build();
        if frame.is_item_active() {
            info.keybindings.disable_bindings();
        }
        frame.same_line();
        submitted |= frame.button_with_size("Add", [Self::ADD_BUTTON_WIDTH, 0.0]);

        if submitted {
            match Self::parse_input(&self.input, info.game) {
                Ok(expression) => {
                    if let Some(err) = info.watch_list.add(expression, info.game) {
                        *info.err_string = Some(err);
                    }
                    self.input.clear();
                    self.input_error = None;
                },
                Err(err) => self.input_error = Some(err),
            }
        }

        if let Some(err) = &self.input_error {
            frame.text_colored(Self::ERROR_COLOUR, err);
        }
    }

    fn parse_input(input: &str, game: &Game) -> Result<WatchExpression, String> {
        let expression = WatchExpression::parse(input)
            .ok_or_else(|| "Expected object.variable or id.variable".to_owned())?;
        if let WatchTarget::Object(name) = &expression.target {
            if !game.assets.objects.iter().flatten().any(|o| o.name.decode(game.encoding) == name.as_str()) {
                return Err(format!("There is no object called {}", name));
            }
        }
        Ok(expression)
    }

    fn show_watches(info: &mut EmulatorContext) {
        let frame = info.frame;
        let watches = &mut info.watch_list.watches;
        if watches.is_empty() {
            let _wrap = frame.push_text_wrap_pos();
            frame.text_disabled("You can also right-click a variable in an instance report to watch it.");
            return;
        }

        let count = watches.len();
        let mut swap = None;
        let mut remove = None;
        for (i, watch) in watches.iter().enumerate() {
            // Use the watch itself as the ID (not its index) so that it stays collapsed when moving it
            let title = watch.expression.to_string();
            let _id = frame.push_id(&title);
            let is_expanded = frame.collapsing_header(
                &title,
                TreeNodeFlags::DEFAULT_OPEN | TreeNodeFlags::ALLOW_ITEM_OVERLAP,
            );

            frame.same_line_with_pos(frame.window_content_region_max()[0] - 62.0);
            if frame.small_button("^") && i > 0 {
                swap = Some((i - 1, i));
            }
            frame.same_line();
            if frame.small_button("v") && i + 1 < count {
                swap = Some((i, i + 1));
            }
            frame.same_line();
            if frame.small_button("x") {
                remove = Some(i);
            }

            if is_expanded {
                Self::show_values(frame, watch);
            }
        }

        if let Some((a, b)) = swap {
            watches.swap(a, b);
        }
        if let Some(i) = remove {
            watches.remove(i);
        }
        if swap.is_some() || remove.is_some() {
            if let Some(err) = info.watch_list.save() {
                *info.err_string = Some(err);
            }
        }
    }

    fn show_values(frame: &imgui::Ui, watch: &Watch) {
        if watch.values.is_empty() {
            frame.text_disabled(match watch.expression.target {
                WatchTarget::Object(_) => "No instances",
                WatchTarget::Instance(_) => "This instance doesn't exist",
            });
            return;
        }

        if let Some(_table) =
            frame.begin_table_with_flags("##values", 2, TableFlags::SIZING_FIXED_FIT | TableFlags::ROW_BG)
        {
            for value in &watch.values {
                let text = value.value.as_deref().unwrap_or("<not set>");
                frame.table_next_row();
                frame.table_next_column();
                frame.text_disabled(&value.label);
                frame.table_next_column();
                if value.changed {
                    frame.text_colored(Self::CHANGED_COLOUR, text);
                } else {
                    frame.text(text);
                }
                // Same as in the instance reports
                if frame.is_item_hovered() && frame.is_mouse_clicked(MouseButton::Middle) {
                    frame.set_clipboard_text(text);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_expressions() {
        for text in ["player.vspeed", "100004.x", "player.alarm[0]", "world.arr[3]"] {
            assert_eq!(WatchExpression::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(WatchExpression::parse(" player . x ").unwrap().to_string(), "player.x");
        assert!(WatchExpression::parse("100004.x").unwrap().target == WatchTarget::Instance(100004));
        for text in ["", "player", ".x", "player.", "player.a b", "player.a[", "player.a[x]", "player.[0]"] {
            assert!(WatchExpression::parse(text).is_none(), "{}", text);
        }
    }

    #[test]
    fn array_indices() {
        assert_eq!(split_index("a"), Some(("a", None)));
        assert_eq!(split_index("a[5]"), Some(("a", Some(5))));
        assert_eq!(split_index("a[1, 2]"), Some(("a", Some(32002))));
        assert_eq!(split_index("a[1,32000]"), None);
    }
}
