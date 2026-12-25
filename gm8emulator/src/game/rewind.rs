//! Keeps the states of the last frames in memory, to be able to go back to them.
//!
//! This happens on every frame, for which a SaveState is far too slow and too big. Most of it are assets and textures
//! which almost never change though, so here they're shared between the states. The rest is serialized and compressed.
//! The states are never written to files, so there's no need to keep their format compatible.

use crate::{
    asset::sound::FileType,
    game::{external::ExternalState, includedfile::IncludedFile, Assets, Game},
    gml::Compiler,
    render::{RendererState, SavedTexture},
    shared::Shared,
};
use lzzzz::lz4;
use std::{collections::VecDeque, mem::size_of, rc::Rc};

/// Passes the names of all fields of Game which are contained in the serialized part of a state to a macro.
/// These are the ones from SaveState, except for the ones which are handled separately, and the ones it's missing.
macro_rules! with_game_fields {
    ($macro:ident) => {
        $macro! {
            rand, input, custom_draw_objects, background_colour, surface_fix, view_current, last_instance_id,
            last_tile_id, particles, room, stored_rooms, room_order, user_transitions, globals, globalvars, game_start,
            stacks, queues, lists, maps, priority_queues, grids, mpgrids, ds_precision, draw_font_id, draw_colour,
            draw_alpha, draw_halign, draw_valign, surfaces, surface_target, models, model_matrix_stack, auto_draw,
            uninit_fields_are_zero, uninit_args_are_zero, potential_step_settings, fps, frame_counter, transition_kind,
            transition_steps, cursor_sprite, cursor_sprite_frame, score, score_capt, score_capt_d, has_set_show_score,
            lives, lives_capt, lives_capt_d, health, health_capt, health_capt_d, error_occurred, error_last, game_id,
            program_directory, clock, scaling, unscaled_width, unscaled_height,
        }
    };
}

/// LZ4-compressed data
struct Packed {
    data: Box<[u8]>,
    unpacked_size: usize,
}

impl Packed {
    fn new(bytes: &[u8]) -> Result<Self, String> {
        let mut data = Vec::new();
        lz4::compress_to_vec(bytes, &mut data, lz4::ACC_LEVEL_DEFAULT).map_err(|e| e.to_string())?;
        Ok(Self { data: data.into(), unpacked_size: bytes.len() })
    }

    fn from_floats(floats: &[f32]) -> Result<Self, String> {
        // SAFETY: There's no padding in a slice of floats and any alignment is valid for bytes
        Self::new(unsafe { std::slice::from_raw_parts(floats.as_ptr().cast(), std::mem::size_of_val(floats)) })
    }

    fn unpack(&self) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0; self.unpacked_size];
        let size = lz4::decompress(&self.data, &mut bytes).map_err(|e| e.to_string())?;
        if size == bytes.len() { Ok(bytes) } else { Err("compressed data is incomplete".into()) }
    }

    fn unpack_floats(&self) -> Result<Box<[f32]>, String> {
        let bytes = self.unpack()?;
        Ok(bytes.chunks_exact(size_of::<f32>()).map(|b| f32::from_ne_bytes(b.try_into().unwrap())).collect())
    }

    fn size(&self) -> usize {
        self.data.len()
    }
}

struct PackedTexture {
    version: u64,
    width: i32,
    height: i32,
    pixels: Packed,
    zbuf: Option<Packed>,
}

impl PackedTexture {
    fn new(texture: SavedTexture, version: u64) -> Result<Self, String> {
        Ok(Self {
            version,
            width: texture.width,
            height: texture.height,
            pixels: Packed::new(&texture.pixels)?,
            zbuf: texture.zbuf.map(|z| Packed::from_floats(&z)).transpose()?,
        })
    }

    fn unpack(&self) -> Result<SavedTexture, String> {
        Ok(SavedTexture {
            width: self.width,
            height: self.height,
            pixels: self.pixels.unpack()?.into(),
            zbuf: self.zbuf.as_ref().map(Packed::unpack_floats).transpose()?,
        })
    }

    fn size(&self) -> usize {
        self.pixels.size() + self.zbuf.as_ref().map_or(0, Packed::size)
    }
}

/// The assets as they were in a state. Objects and timelines contain things which can be modified without making a copy
/// of them, so for those the assets are only used to know if they have been modified, and object_data is what counts.
struct KeptAssets {
    assets: Assets,
    object_data: Rc<Packed>,
}

/// Whether both lists contain the same assets, and none of them were modified in only one of them.
fn is_same<T>(a: &[Option<Shared<T>>], b: &[Option<Shared<T>>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|assets| match assets {
            (Some(a), Some(b)) => a.ptr_eq(b),
            (None, None) => true,
            _ => false,
        })
}

fn is_same_objects(a: &Assets, b: &Assets) -> bool {
    is_same(&a.objects, &b.objects) && is_same(&a.timelines, &b.timelines)
}

fn is_same_assets(a: &Assets, b: &Assets) -> bool {
    is_same_objects(a, b)
        && is_same(&a.backgrounds, &b.backgrounds)
        && is_same(&a.fonts, &b.fonts)
        && is_same(&a.paths, &b.paths)
        && is_same(&a.rooms, &b.rooms)
        && is_same(&a.scripts, &b.scripts)
        && is_same(&a.sounds, &b.sounds)
        && is_same(&a.sprites, &b.sprites)
        && is_same(&a.triggers, &b.triggers)
}

impl KeptAssets {
    fn new(assets: &Assets, previous: Option<&Rc<Self>>) -> Result<Rc<Self>, String> {
        let object_data = match previous {
            Some(previous) if is_same_assets(assets, &previous.assets) => return Ok(previous.clone()),
            Some(previous) if is_same_objects(assets, &previous.assets) => previous.object_data.clone(),
            _ => {
                let data = bincode::serialize(&(&assets.objects, &assets.timelines)).map_err(|e| e.to_string())?;
                Rc::new(Packed::new(&data)?)
            },
        };
        Ok(Rc::new(Self { assets: assets.clone(), object_data }))
    }

    fn restore(&self, assets: &mut Assets) -> Result<(), String> {
        let (objects, timelines) = if is_same_objects(assets, &self.assets) {
            (std::mem::take(&mut assets.objects), std::mem::take(&mut assets.timelines))
        } else {
            bincode::deserialize(&self.object_data.unpack()?).map_err(|e| e.to_string())?
        };
        *assets = Assets { objects, timelines, ..self.assets.clone() };
        Ok(())
    }
}

/// The state at the beginning of a frame
struct State {
    frame: usize,
    clean_state: bool,

    /// All the fields from with_game_fields!, followed by the other things in save_fields()
    fields: Packed,
    /// Which objects have which events, serialized
    event_holders: Rc<[u8]>,
    /// Signatures of the external functions, serialized
    externals: Rc<[u8]>,
    /// Shared with other states, unless new variable names were registered in the meantime
    compiler: Rc<Compiler>,
    /// Shared with other states, unless the data of any file was freed in the meantime
    included_files: Rc<Vec<IncludedFile>>,
    assets: Rc<KeptAssets>,
    textures: Vec<Option<Rc<PackedTexture>>>,

    window_size: (u32, u32),
    screenshot: Packed,
    /// None if nothing was ever drawn to it, which is the case for all games that are only using 2D
    zbuffer: Option<Packed>,

    /// How much memory this state added to the ones before it
    size: usize,
}

/// Uses the previous data if it's still the same
fn share_bytes(bytes: Vec<u8>, previous: Option<&Rc<[u8]>>) -> Rc<[u8]> {
    match previous {
        Some(previous) if **previous == *bytes => previous.clone(),
        _ => bytes.into(),
    }
}

fn is_same_files(a: &[IncludedFile], b: &[IncludedFile]) -> bool {
    // Freeing the data is the only thing that ever gets changed about them
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.data.is_some() == b.data.is_some())
}

fn save_fields(game: &Game, renderer_state: &RendererState) -> bincode::Result<Vec<u8>> {
    let mut data = Vec::new();
    macro_rules! write_fields {
        ($($field:ident),* $(,)?) => {
            $(bincode::serialize_into(&mut data, &game.$field)?;)*
        };
    }
    with_game_fields!(write_fields);

    // The volume isn't a part of the sound asset itself, so changing it doesn't make a copy of it
    let volumes = game.assets.sounds.iter().map(|sound| match sound.as_ref().map(|s| &s.handle) {
        Some(FileType::Wav(handle)) => handle.volume_bits(),
        _ => 0,
    });
    bincode::serialize_into(&mut data, &volumes.collect::<Vec<u32>>())?;
    bincode::serialize_into(&mut data, &game.audio.state())?;
    bincode::serialize_into(&mut data, renderer_state)?;
    Ok(data)
}

/// Expects that the assets have already been restored
fn load_fields(game: &mut Game, mut data: &[u8]) -> bincode::Result<RendererState> {
    macro_rules! read_fields {
        ($($field:ident),* $(,)?) => {
            $(game.$field = bincode::deserialize_from(&mut data)?;)*
        };
    }
    with_game_fields!(read_fields);

    let volumes: Vec<u32> = bincode::deserialize_from(&mut data)?;
    for (sound, volume) in game.assets.sounds.iter().zip(volumes) {
        if let Some(FileType::Wav(handle)) = sound.as_ref().map(|s| &s.handle) {
            handle.set_volume_bits(volume);
        }
    }
    game.audio.set_state(bincode::deserialize_from(&mut data)?);
    bincode::deserialize_from(&mut data)
}

impl State {
    fn new(
        game: &Game,
        renderer_state: &RendererState,
        frame: usize,
        clean_state: bool,
        previous: Option<&State>,
        compiler: Option<&Rc<Compiler>>,
    ) -> Result<Self, String> {
        let externals = bincode::serialize(&game.externals.save_state()).map_err(|e| e.to_string())?;
        let event_holders = bincode::serialize(&game.event_holders).map_err(|e| e.to_string())?;
        let textures = game
            .renderer
            .dynamic_texture_versions()
            .iter()
            .enumerate()
            .map(|(i, version)| {
                let Some(version) = *version else { return Ok(None) };
                match previous.and_then(|p| p.textures.get(i)?.as_ref()) {
                    Some(texture) if texture.version == version => Ok(Some(texture.clone())),
                    _ => match game.renderer.dump_dynamic_texture(i) {
                        Some(texture) => Ok(Some(Rc::new(PackedTexture::new(texture, version)?))),
                        None => Ok(None),
                    },
                }
            })
            .collect::<Result<Vec<_>, String>>()?;

        let mut state = Self {
            frame,
            clean_state,
            fields: Packed::new(&save_fields(game, renderer_state).map_err(|e| e.to_string())?)?,
            event_holders: share_bytes(event_holders, previous.map(|p| &p.event_holders)),
            externals: share_bytes(externals, previous.map(|p| &p.externals)),
            compiler: match compiler {
                Some(compiler) if compiler.field_count() == game.compiler.field_count() => compiler.clone(),
                _ => Rc::new(game.compiler.clone()),
            },
            included_files: match previous {
                Some(p) if is_same_files(&p.included_files, &game.included_files) => p.included_files.clone(),
                _ => Rc::new(game.included_files.clone()),
            },
            assets: KeptAssets::new(&game.assets, previous.map(|p| &p.assets))?,
            textures,
            window_size: game.renderer.stored_size(),
            screenshot: Packed::new(&game.renderer.stored_pixels())?,
            zbuffer: match game.renderer.is_depth_used() {
                true => Some(Packed::from_floats(&game.renderer.stored_zbuffer())?),
                false => None,
            },
            size: 0,
        };
        state.size = state.added_size(previous);
        Ok(state)
    }

    fn added_size(&self, previous: Option<&State>) -> usize {
        fn unless_shared<T: ?Sized>(value: &Rc<T>, previous: Option<&Rc<T>>, size: usize) -> usize {
            if previous.map_or(false, |previous| Rc::ptr_eq(value, previous)) { 0 } else { size }
        }

        let mut size = self.fields.size() + self.screenshot.size() + self.zbuffer.as_ref().map_or(0, Packed::size);
        size += unless_shared(&self.event_holders, previous.map(|p| &p.event_holders), self.event_holders.len());
        size += unless_shared(&self.externals, previous.map(|p| &p.externals), self.externals.len());
        let object_data = &self.assets.object_data;
        size += unless_shared(object_data, previous.map(|p| &p.assets.object_data), object_data.size());
        let files_size = self.included_files.iter().flat_map(|f| &f.data).map(|data| data.len()).sum();
        size += unless_shared(&self.included_files, previous.map(|p| &p.included_files), files_size);
        for (i, texture) in self.textures.iter().enumerate() {
            if let Some(texture) = texture {
                let previous = previous.and_then(|p| p.textures.get(i)?.as_ref());
                size += unless_shared(texture, previous, texture.size());
            }
        }
        size
    }

    /// If this fails the game is left in an unusable state
    fn restore(&self, game: &mut Game, compiler: Option<&Rc<Compiler>>) -> Result<RendererState, String> {
        self.assets.restore(&mut game.assets)?;
        let renderer_state = load_fields(game, &self.fields.unpack()?).map_err(|e| e.to_string())?;
        game.event_holders = bincode::deserialize(&self.event_holders).map_err(|e| e.to_string())?;
        game.scene_change = None;

        let is_same_compiler = compiler.map_or(false, |compiler| Rc::ptr_eq(compiler, &self.compiler));
        if !is_same_compiler || self.compiler.field_count() != game.compiler.field_count() {
            game.compiler = (*self.compiler).clone();
        }
        if !is_same_files(&self.included_files, &game.included_files) {
            game.included_files = (*self.included_files).clone();
        }

        // Loading these is slow, since every function has to be defined again
        if bincode::serialize(&game.externals.save_state()).map_or(true, |externals| *externals != *self.externals) {
            let externals: ExternalState = bincode::deserialize(&self.externals).map_err(|e| e.to_string())?;
            game.externals.load_state(externals);
        }

        let versions: Vec<_> = self.textures.iter().map(|t| t.as_ref().map(|t| t.version)).collect();
        let current_versions = game.renderer.dynamic_texture_versions();
        let mut changed = Vec::new();
        for (i, texture) in self.textures.iter().enumerate() {
            if current_versions.get(i) != Some(&versions[i]) {
                changed.push((i, texture.as_ref().map(|t| t.unpack()).transpose()?));
            }
        }
        game.renderer.restore_dynamic_textures(&versions, &changed);

        let (width, height) = self.window_size;
        let zbuffer = match &self.zbuffer {
            Some(zbuffer) => zbuffer.unpack_floats()?,
            None => vec![1.0; width as usize * height as usize].into(),
        };
        game.renderer.set_stored(self.screenshot.unpack()?.into(), zbuffer, width, height);
        game.renderer.reset_target();

        Ok(renderer_state)
    }
}

/// How many frames can be rewound if nothing else was set
pub const DEFAULT_LIMIT: usize = 100;

/// The states of the last frames. There's one for each of them without any gaps.
pub struct Rewind {
    states: VecDeque<State>,
    limit: usize,
    /// The compiler the game had when the last state was created or restored
    compiler: Option<Rc<Compiler>>,
    /// Whether the last thing that happened was going back a frame
    pub is_rewinding: bool,
}

/// What Rewind::go_back() returns
pub struct RestoredState {
    pub frame: usize,
    pub clean_state: bool,
    pub renderer_state: RendererState,
}

impl Rewind {
    pub fn new(limit: usize) -> Self {
        Self { states: VecDeque::new(), limit, compiler: None, is_rewinding: false }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        while self.states.len() > limit {
            self.states.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.states.clear();
        self.compiler = None;
    }

    /// How many frames it's possible to go back from the given frame
    pub fn available_frames(&self, frame: usize) -> usize {
        self.states.iter().filter(|state| state.frame < frame).count()
    }

    /// How much memory is used, not including assets as those exist only once
    pub fn size(&self) -> usize {
        self.states.iter().map(|state| state.size).sum()
    }

    /// Keeps the current state, has to be called right before running a frame.
    pub fn push(
        &mut self,
        game: &Game,
        renderer_state: &RendererState,
        frame: usize,
        clean_state: bool,
    ) -> Result<(), String> {
        self.is_rewinding = false;
        if self.limit == 0 {
            return Ok(());
        }

        // The last state is still useful for sharing data even if it's getting replaced
        let mut replaced = None;
        while self.states.back().map_or(false, |state| state.frame >= frame) {
            replaced = self.states.pop_back();
        }
        if self.states.back().map_or(false, |state| state.frame + 1 != frame) {
            replaced = self.states.pop_back();
            self.states.clear();
        }

        let previous = self.states.back().or(replaced.as_ref());
        let state = State::new(game, renderer_state, frame, clean_state, previous, self.compiler.as_ref())?;
        self.compiler = Some(state.compiler.clone());
        self.states.push_back(state);
        if self.states.len() > self.limit {
            self.states.pop_front();
        }
        Ok(())
    }

    /// Goes back to the frame before the given one. Returns None if there's no state for it.
    /// If this fails the game is left in an unusable state and it won't be possible to go back any further.
    pub fn go_back(&mut self, game: &mut Game, frame: usize) -> Option<Result<RestoredState, String>> {
        while self.states.back().map_or(false, |state| state.frame >= frame) {
            self.states.pop_back();
        }
        let state = self.states.back()?;
        let result = state.restore(game, self.compiler.as_ref()).map(|renderer_state| RestoredState {
            frame: state.frame,
            clean_state: state.clean_state,
            renderer_state,
        });
        match result {
            Ok(_) => {
                self.compiler = Some(state.compiler.clone());
                self.is_rewinding = true;
            },
            Err(_) => self.clear(),
        }
        Some(result)
    }

    /// Has to be called after loading a savestate. It's still possible to go back to the frames before the savestate
    /// if it's a part of the same recording.
    pub fn savestate_loaded(&mut self, frame: usize, is_same_recording: bool) {
        self.is_rewinding = false;
        self.compiler = None;
        while self.states.back().map_or(false, |state| state.frame >= frame) {
            self.states.pop_back();
        }
        if !is_same_recording || self.states.back().map_or(false, |state| state.frame + 1 != frame) {
            self.clear();
        }
    }
}
