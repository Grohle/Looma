//! The engine as a WebAssembly module.
//!
//! No binding generator is used: the module exports a handful of plain functions and its memory,
//! and imports nothing, so it loads anywhere with `WebAssembly.instantiate(bytes, {})`.
//!
//! Text crosses as UTF-8 in the module's memory. The page allocates with `cc_alloc`, writes a
//! command, calls `cc_execute`, reads the answer at `cc_result_ptr` / `cc_result_len` (valid
//! until the next call) and frees what it allocated with `cc_free`. Meshes are read in place as
//! typed arrays over the memory, after the `*_update` call that refreshes them.
//!
//! All the logic is in `Engine`, which is safe Rust and is what the tests exercise; `ffi` only
//! moves bytes across the boundary.

use cc_core::math::Vec2;
use cc_engine::trace::film::{Develop, Film};
use cc_engine::trace::{Frame, Scene};
use cc_engine::video::Video;
use cc_engine::{Json, Session};

/// The session and the buffers the page reads from.
#[derive(Default)]
struct Studio {
    /// What is being rendered, and what its tiles gave last.
    scene: Option<Scene>,
    tile: Vec<f32>,
    film: Option<Film>,
    develop: Develop,
    pixels: Vec<u8>,
    video: Option<Video>,
}

pub struct Engine {
    studio: Studio,
    session: Session,
    result: Vec<u8>,
    cloth_positions: Vec<f32>,
    cloth_normals: Vec<f32>,
    cloth_flat: Vec<f32>,
    /// A colour for each point, or nothing when the fabrics are drawn as they look.
    cloth_colors: Vec<f32>,
    cloth_triangles: Vec<u32>,
    /// Counts cloth rebuilds, so the page knows when the triangles changed and not only the positions.
    cloth_version: u32,
    cloth_points_seen: usize,
    cloth_time_seen: f32,
    line_positions: Vec<f32>,
    prop_positions: Vec<f32>,
    prop_normals: Vec<f32>,
    prop_triangles: Vec<u32>,
    trim_positions: Vec<f32>,
    trim_normals: Vec<f32>,
    trim_triangles: Vec<u32>,
    body_positions: Vec<f32>,
    body_normals: Vec<f32>,
    body_triangles: Vec<u32>,
    body_version: u32,
    /// Which of the session's meshes the buffers hold.
    body_stamp: Option<u32>,
    /// The picture asked for last, and how wide and high it is.
    sheet: Vec<u8>,
    sheet_size: [u32; 2],
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new()
    }
}

impl Engine {
    pub fn new() -> Engine {
        let mut session = Session::new();
        // A slightly coarser mannequin than the command line's: it is rebuilt while a person
        // drags a measurement, so it has to be quick.
        session.body_cell = 12.0;
        Engine {
            studio: Studio::default(),
            session,
            result: Vec::new(),
            cloth_positions: Vec::new(),
            cloth_normals: Vec::new(),
            cloth_flat: Vec::new(),
            cloth_colors: Vec::new(),
            cloth_triangles: Vec::new(),
            cloth_version: 0,
            cloth_points_seen: usize::MAX,
            cloth_time_seen: -1.0,
            line_positions: Vec::new(),
            prop_positions: Vec::new(),
            prop_normals: Vec::new(),
            prop_triangles: Vec::new(),
            trim_positions: Vec::new(),
            trim_normals: Vec::new(),
            trim_triangles: Vec::new(),
            body_positions: Vec::new(),
            body_normals: Vec::new(),
            body_triangles: Vec::new(),
            body_version: 0,
            body_stamp: None,
            sheet: Vec::new(),
            sheet_size: [0; 2],
        }
    }

    /// Makes a picture that `fabric.drawing` or `fabric.design` named, four bytes a pixel. Returns whether
    /// there is one; the page copies it and lets it go with an empty key.
    pub fn sheet(&mut self, key: &str) -> bool {
        let made = if key.is_empty() { None } else { self.session.sheet(key) };
        self.sheet = Vec::new();
        self.sheet_size = [0; 2];
        let Some(p) = made else { return false };
        self.sheet_size = [p.width, p.height];
        self.sheet = p.rgba;
        true
    }

    /// Runs `{"command": id, "args": {...}}`. The result buffer then holds
    /// `{"ok": true, "result": ...}` or `{"ok": false, "error": {"code", "message"}}`.
    /// Returns whether the command succeeded.
    pub fn execute(&mut self, request: &str) -> bool {
        let answer = match Json::parse(request) {
            Err(e) => Err(cc_engine::CommandError::bad(format!("the request is not JSON: {e}"))),
            Ok(json) => {
                let command = json.get("command").and_then(Json::as_str).unwrap_or("");
                let args = json.get("args").cloned().unwrap_or(Json::obj());
                self.session.execute(command, &args)
            }
        };
        let ok = answer.is_ok();
        let json = match answer {
            Ok(result) => Json::obj().with("ok", true.into()).with("result", result),
            Err(e) => Json::obj().with("ok", false.into()).with("error", e.to_json()),
        };
        self.result = json.to_compact().into_bytes();
        ok
    }

    /// Puts the session's state (garment, history, cloth summary) in the result buffer.
    pub fn state(&mut self) {
        let pieces = match self.session.cloth() {
            None => Vec::new(),
            Some(c) => c
                .pieces
                .iter()
                .map(|p| {
                    Json::obj()
                        .with("pattern", p.pattern.into())
                        .with("fabric", p.fabric.into())
                        .with("firstPoint", p.first_point.into())
                        .with("points", p.point_count.into())
                        .with("firstTriangle", p.first_triangle.into())
                        .with("triangles", p.triangle_count.into())
                })
                .collect(),
        };
        // Every edge of every outline as a polyline, in its pattern's own coordinates: the page
        // draws and hit-tests these, so the shape of a curve is decided in one place only.
        let shapes = self
            .session
            .doc()
            .patterns
            .iter()
            .map(|p| {
                let flat = |line: Vec<Vec2>| {
                    Json::Arr(line.iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect())
                };
                // The same edges also as Bézier handles, whichever way each is stored: what the pen's
                // tools show and drag.
                let edges = (0..p.points.len()).map(|i| flat(p.edge_polyline(i))).collect();
                let controls = (0..p.points.len()).map(|i| flat(p.edge_controls(i))).collect();
                let inner = p
                    .inner
                    .iter()
                    .map(|l| {
                        let n = l.points.len();
                        let controls = |i: usize| l.points[i].controls_to(l.points[(i + 1) % n].p);
                        let edges = (0..l.edge_count()).map(|i| flat(l.edge_polyline(i))).collect();
                        let controls = (0..l.edge_count()).map(|i| flat(controls(i))).collect();
                        Json::obj()
                            .with("line", l.id.into())
                            .with("edges", Json::Arr(edges))
                            .with("controls", Json::Arr(controls))
                    })
                    .collect();
                Json::obj()
                    .with("pattern", p.id.into())
                    .with("edges", Json::Arr(edges))
                    .with("controls", Json::Arr(controls))
                    .with("inner", Json::Arr(inner))
                    .with(
                        "cut",
                        Json::Arr(if p.cutting.allowances.is_empty() {
                            Vec::new()
                        } else {
                            p.cut_line().iter().flat_map(|q| [Json::f32(q.x), Json::f32(q.y)]).collect()
                        }),
                    )
            })
            .collect();
        let state = self
            .session
            .state()
            .with("pieces", Json::Arr(pieces))
            .with("shapes", Json::Arr(shapes))
            .with("trimLines", cc_engine::trims::lines_json(self.session.doc()))
            .with("detailLines", cc_engine::details::lines_json(self.session.doc()))
            .with("version", Json::str(cc_engine::VERSION));
        self.result = state.to_compact().into_bytes();
    }

    /// The list of commands, as data, in the result buffer.
    pub fn commands(&mut self) {
        let list = cc_engine::registry::COMMANDS.iter().map(cc_engine::CommandSpec::to_json).collect();
        self.result = Json::Arr(list).to_compact().into_bytes();
    }

    pub fn result(&self) -> &[u8] {
        &self.result
    }

    /// Refreshes the cloth buffers from the session, as the cloth is to be drawn. The result buffer then
    /// lists which triangles belong to which piece. Returns the cloth's version, which changes
    /// whenever its triangles do; 0 means there is no cloth.
    pub fn cloth_update(&mut self) -> u32 {
        let Some(drawn) = self.session.drawn_cloth() else {
            self.result = b"[]".to_vec();
            if self.cloth_points_seen != 0 {
                self.cloth_points_seen = 0;
                self.cloth_positions.clear();
                self.cloth_normals.clear();
                self.cloth_flat.clear();
                self.cloth_triangles.clear();
                self.cloth_colors.clear();
            }
            return 0;
        };
        let time = self.session.cloth().map_or(0.0, |c| c.time);
        // A cloth that went back in time was rebuilt; hiding a piece or giving it thickness changes
        // its triangles too.
        let rebuilt = drawn.positions.len() != self.cloth_points_seen
            || time < self.cloth_time_seen
            || !drawn.triangles.iter().flatten().eq(&self.cloth_triangles);
        if rebuilt {
            self.cloth_version = self.cloth_version.wrapping_add(1).max(1);
            self.cloth_triangles.clear();
            self.cloth_triangles.extend(drawn.triangles.iter().flatten());
            self.cloth_flat.clear();
            self.cloth_flat.extend(drawn.flat.iter().flat_map(|p| [p.x, p.y]));
        }
        self.cloth_points_seen = drawn.positions.len();
        self.cloth_time_seen = time;
        self.cloth_positions.clear();
        self.cloth_positions.extend(drawn.positions.iter().flat_map(|p| [p.x, p.y, p.z]));
        self.cloth_normals.clear();
        self.cloth_normals.extend(drawn.normals.iter().flat_map(|n| [n.x, n.y, n.z]));
        self.cloth_colors.clear();
        self.cloth_colors.extend(drawn.colors.iter().flatten());
        let runs = drawn.runs.iter().map(|r| {
            Json::obj()
                .with("pattern", r.pattern.into())
                .with("fabric", r.fabric.into())
                .with("firstTriangle", r.first_triangle.into())
                .with("triangles", r.triangles.into())
                .with(
                    "parts",
                    if r.parts[0] == u32::MAX {
                        Json::Null
                    } else {
                        Json::Arr(r.parts.iter().map(|&p| p.into()).collect())
                    },
                )
        });
        self.result = Json::Arr(runs.collect()).to_compact().into_bytes();
        self.cloth_version
    }

    /// Makes sure the cloth exists (meshing the patterns if needed), then refreshes its buffers.
    /// Returns the cloth's version, or 0 with the reason in the result buffer.
    pub fn cloth_build(&mut self) -> u32 {
        if let Err(e) = self.session.ensure_cloth() {
            self.result =
                Json::obj().with("ok", false.into()).with("error", e.to_json()).to_compact().into_bytes();
            return 0;
        }
        self.cloth_update()
    }

    /// Refreshes the lines drawn in the room besides the surfaces, as pairs of points. The result
    /// buffer then lists which are of which kind: `[{"kind", "first", "points"}]`. Returns the number
    /// of points.
    pub fn lines_update(&mut self) -> u32 {
        self.line_positions.clear();
        let mut ranges = Vec::new();
        for (kind, points) in self.session.room_lines() {
            ranges.push(
                Json::obj()
                    .with("kind", Json::str(kind))
                    .with("first", (self.line_positions.len() / 3).into())
                    .with("points", points.len().into()),
            );
            self.line_positions.extend(points.iter().flat_map(|p| [p.x, p.y, p.z]));
        }
        self.result = Json::Arr(ranges).to_compact().into_bytes();
        (self.line_positions.len() / 3) as u32
    }

    /// Refreshes the buffers of the imported objects, all in one mesh, where they are in the room
    /// right now. The result buffer then lists which triangles belong to which object:
    /// `[{"prop", "firstTriangle", "triangles", "color"}]`. Returns the number of triangles.
    pub fn props_update(&mut self) -> u32 {
        self.prop_positions.clear();
        self.prop_normals.clear();
        self.prop_triangles.clear();
        let mut ranges = Vec::new();
        for (id, color, surface) in self.session.prop_surfaces() {
            let base = (self.prop_positions.len() / 3) as u32;
            let first = self.prop_triangles.len() / 3;
            self.prop_positions.extend(surface.positions.iter().flat_map(|p| [p.x, p.y, p.z]));
            self.prop_normals.extend(surface.normals.iter().flat_map(|n| [n.x, n.y, n.z]));
            self.prop_triangles.extend(surface.triangles.iter().flatten().map(|i| i + base));
            ranges.push(
                Json::obj()
                    .with("prop", id.into())
                    .with("firstTriangle", first.into())
                    .with("triangles", surface.triangles.len().into())
                    .with("color", Json::str(cc_core::project::color_to_hex(color))),
            );
        }
        self.result = Json::Arr(ranges).to_compact().into_bytes();
        (self.prop_triangles.len() / 3) as u32
    }

    /// Refreshes the buffers of the trims where they are on the cloth right now, like `props_update`:
    /// the result lists `[{"kind", "id", "firstTriangle", "triangles", "color", "shine"}]`. Without
    /// `threads` the stitching is left out, which is how a garment is shown while it moves.
    pub fn trims_update(&mut self, threads: bool) -> u32 {
        self.trim_positions.clear();
        self.trim_normals.clear();
        self.trim_triangles.clear();
        let mut ranges = Vec::new();
        for t in self.session.trim_parts(threads) {
            let base = (self.trim_positions.len() / 3) as u32;
            let first = self.trim_triangles.len() / 3;
            self.trim_positions.extend(t.surface.positions.iter().flat_map(|p| [p.x, p.y, p.z]));
            self.trim_normals.extend(t.surface.normals.iter().flat_map(|n| [n.x, n.y, n.z]));
            self.trim_triangles.extend(t.surface.triangles.iter().flatten().map(|i| i + base));
            ranges.push(
                Json::obj()
                    .with("kind", Json::str(t.kind))
                    .with("id", t.id.into())
                    .with("firstTriangle", first.into())
                    .with("triangles", t.surface.triangles.len().into())
                    .with("color", Json::str(cc_core::project::color_to_hex(t.color)))
                    .with("shine", t.shine.into())
                    .with("item", t.look.0.into())
                    .with("slot", u32::from(t.look.1).into()),
            );
        }
        // Edge paint is drawn on the cloth too, in the same buffers.
        for t in self.session.paint_parts() {
            let base = (self.trim_positions.len() / 3) as u32;
            let first = self.trim_triangles.len() / 3;
            self.trim_positions.extend(t.surface.positions.iter().flat_map(|p| [p.x, p.y, p.z]));
            self.trim_normals.extend(t.surface.normals.iter().flat_map(|n| [n.x, n.y, n.z]));
            self.trim_triangles.extend(t.surface.triangles.iter().flatten().map(|i| i + base));
            ranges.push(
                Json::obj()
                    .with("kind", Json::str(t.kind))
                    .with("id", t.id.into())
                    .with("firstTriangle", first.into())
                    .with("triangles", t.surface.triangles.len().into())
                    .with("color", Json::str(cc_core::project::color_to_hex(t.color)))
                    .with("shine", t.shine.into()),
            );
        }
        self.result = Json::Arr(ranges).to_compact().into_bytes();
        (self.trim_triangles.len() / 3) as u32
    }

    /// Refreshes the mannequin's buffers if its measurements or its pose changed. Returns its version.
    pub fn body_update(&mut self) -> u32 {
        let stamp = self.session.body_stamp();
        if self.body_stamp != Some(stamp) {
            let mesh = self.session.drawn_body();
            self.body_positions.clear();
            self.body_positions.extend(mesh.positions.iter().flat_map(|p| [p.x, p.y, p.z]));
            self.body_normals.clear();
            self.body_normals.extend(mesh.normals.iter().flat_map(|n| [n.x, n.y, n.z]));
            self.body_triangles.clear();
            self.body_triangles.extend(mesh.triangles.iter().flatten());
            self.body_version = self.body_version.wrapping_add(1).max(1);
            self.body_stamp = Some(stamp);
        }
        self.body_version
    }
}

impl Engine {
    fn fail(&mut self, message: impl Into<String>) -> u32 {
        let error = cc_engine::CommandError::refused(message);
        let answer = Json::obj().with("ok", false.into()).with("error", error.to_json());
        self.result = answer.to_compact().into_bytes();
        0
    }

    /// Gets a render ready: `{"width", "height", "x", "y", "w", "h", "camera", "focus"}`, the last five the
    /// part of the picture that is drawn and from where, or all of it as the fitting room looks. Then
    /// `trace_tile` draws any rectangle. Returns 0 with the reason in the result buffer, or 1.
    pub fn trace_begin(&mut self, request: &str) -> u32 {
        let Ok(json) = Json::parse(request) else { return self.fail("the request is not JSON") };
        let n = |k: &str, or: u32| json.get(k).and_then(Json::as_u32).unwrap_or(or);
        let (width, height) = (n("width", 0), n("height", 0));
        let (x, y) = (n("x", 0), n("y", 0));
        let (w, h) = (n("w", width), n("h", height));
        let inside =
            |from: u32, size: u32, all: u32| size > 0 && from.checked_add(size).is_some_and(|e| e <= all);
        if width > 16_384 || height > 16_384 || !inside(x, w, width) || !inside(y, h, height) {
            return self.fail("that is no part of a picture");
        }
        let mut camera = self.session.look().camera;
        if let Some(c) = json.get("camera").filter(|c| !c.is_null()) {
            match cc_engine::look::read_camera(c, camera) {
                Ok(c) => camera = c,
                Err(e) => return self.fail(e),
            }
        }
        let focus = json.get("focus").and_then(Json::as_f32);
        let frame = Frame { width, height, x, y, w, h };
        self.studio.scene = Some(self.session.trace_scene(camera, frame, focus));
        self.studio.develop = self.session.developing();
        1
    }

    /// Draws the samples `from..from + count` of a rectangle. Returns how many numbers there are.
    pub fn trace_tile(&mut self, tile: (u32, u32, u32, u32), from: u32, count: u32) -> usize {
        self.studio.tile.clear();
        if let Some(s) = &self.studio.scene {
            if tile.0 + tile.2 <= s.frame.w && tile.1 + tile.3 <= s.frame.h {
                s.tile(tile, from, count, &mut self.studio.tile);
            }
        }
        self.studio.tile.len()
    }

    pub fn film_begin(&mut self, width: u32, height: u32) -> bool {
        // As large as the settings let a render be.
        let fits = width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 24_000_000;
        self.studio.film = fits.then(|| Film::new(width, height));
        self.studio.develop = self.session.developing();
        fits
    }

    pub fn film_add(&mut self, tile: (u32, u32, u32, u32), count: u32, numbers: &[f32]) -> bool {
        self.studio.film.as_mut().is_some_and(|f| f.add(tile, count, numbers))
    }

    pub fn film_noise(&self, tile: (u32, u32, u32, u32)) -> f32 {
        self.studio.film.as_ref().map_or(1.0, |f| f.noise(tile))
    }

    /// The film as a picture: RGBA bytes. With `clean` false the noise is left, which is quick.
    pub fn film_develop(&mut self, clean: bool) -> usize {
        let mut how = self.session.developing();
        if !clean {
            how.clean = 0.0;
        }
        self.studio.pixels = self.studio.film.as_ref().map_or(Vec::new(), |f| f.develop(&how));
        self.studio.pixels.len()
    }

    /// The file of a picture, as the settings ask: PNG or JPG, see-through or not. In the result buffer.
    pub fn picture_file(&mut self, rgba: &[u8], width: u32, height: u32, jpg: bool) -> bool {
        if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 || rgba.is_empty() {
            return false;
        }
        let s = &self.session.doc().stage.studio;
        self.result =
            cc_engine::session::stage::picture_file(rgba, (width, height), s.clear && !jpg, jpg, s.ppi).0;
        true
    }

    pub fn video_begin(&mut self, kind: &str, width: u32, height: u32, fps: f32) -> u32 {
        match Video::new(kind, width, height, fps) {
            Ok(v) => {
                self.studio.video = Some(v);
                1
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn video_push(&mut self, rgba: &[u8]) -> u32 {
        match self.studio.video.as_mut().map(|v| v.push(rgba)) {
            Some(Ok(())) => 1,
            Some(Err(e)) => self.fail(e),
            None => self.fail("no film was begun"),
        }
    }

    /// The film's file in the result buffer.
    pub fn video_end(&mut self) -> u32 {
        match self.studio.video.take().map(Video::finish) {
            Some(Ok((bytes, _))) => {
                self.result = bytes;
                1
            }
            Some(Err(e)) => self.fail(e),
            None => self.fail("no film was begun"),
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod ffi {
    //! The exported functions. Everything unsafe in the crate is here, and each function does
    //! one thing: turn pointers into slices, or hand out the address of a buffer.
    //!
    //! The module runs on one thread, so the single `Engine` is reached through a `static mut`
    //! that only these functions touch, never re-entrantly.

    use super::Engine;

    static mut ENGINE: Option<Engine> = None;

    fn engine() -> &'static mut Engine {
        // SAFETY: WebAssembly here is single-threaded and no exported function calls another
        // while holding this reference, so there is never a second live reference.
        unsafe { (*std::ptr::addr_of_mut!(ENGINE)).get_or_insert_with(Engine::new) }
    }

    /// Allocates `len` bytes for the page to write into. Free with `cc_free` and the same length.
    #[no_mangle]
    pub extern "C" fn cc_alloc(len: usize) -> *mut u8 {
        let mut buffer = vec![0u8; len.max(1)].into_boxed_slice();
        let ptr = buffer.as_mut_ptr();
        std::mem::forget(buffer);
        ptr
    }

    /// # Safety
    /// `ptr` and `len` must come from one `cc_alloc(len)` call, not freed before.
    #[no_mangle]
    pub unsafe extern "C" fn cc_free(ptr: *mut u8, len: usize) {
        if !ptr.is_null() {
            // SAFETY: by this function's contract the pair names a live boxed slice of that size.
            drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len.max(1))) });
        }
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn cc_execute(ptr: *const u8, len: usize) -> u32 {
        // SAFETY: by this function's contract the bytes are readable for the call.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        match std::str::from_utf8(bytes) {
            Ok(text) => u32::from(engine().execute(text)),
            Err(_) => u32::from(engine().execute("")),
        }
    }

    #[no_mangle]
    pub extern "C" fn cc_state() {
        engine().state();
    }

    #[no_mangle]
    pub extern "C" fn cc_commands() {
        engine().commands();
    }

    #[no_mangle]
    pub extern "C" fn cc_result_ptr() -> *const u8 {
        engine().result.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_result_len() -> usize {
        engine().result.len()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_build() -> u32 {
        engine().cloth_build()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_update() -> u32 {
        engine().cloth_update()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_point_count() -> usize {
        engine().cloth_positions.len() / 3
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_triangle_count() -> usize {
        engine().cloth_triangles.len() / 3
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_positions() -> *const f32 {
        engine().cloth_positions.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_normals() -> *const f32 {
        engine().cloth_normals.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_flat() -> *const f32 {
        engine().cloth_flat.as_ptr()
    }

    /// How many numbers there are: three for each point, or none.
    #[no_mangle]
    pub extern "C" fn cc_cloth_color_count() -> usize {
        engine().cloth_colors.len()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_colors() -> *const f32 {
        engine().cloth_colors.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_lines_update() -> u32 {
        engine().lines_update()
    }

    #[no_mangle]
    pub extern "C" fn cc_lines_positions() -> *const f32 {
        engine().line_positions.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_cloth_triangles() -> *const u32 {
        engine().cloth_triangles.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_props_update() -> u32 {
        engine().props_update()
    }

    #[no_mangle]
    pub extern "C" fn cc_props_point_count() -> usize {
        engine().prop_positions.len() / 3
    }

    #[no_mangle]
    pub extern "C" fn cc_props_positions() -> *const f32 {
        engine().prop_positions.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_props_normals() -> *const f32 {
        engine().prop_normals.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_props_triangles() -> *const u32 {
        engine().prop_triangles.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_trims_update(threads: u32) -> u32 {
        engine().trims_update(threads != 0)
    }

    #[no_mangle]
    pub extern "C" fn cc_trims_point_count() -> usize {
        engine().trim_positions.len() / 3
    }

    #[no_mangle]
    pub extern "C" fn cc_trims_positions() -> *const f32 {
        engine().trim_positions.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_trims_normals() -> *const f32 {
        engine().trim_normals.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_trims_triangles() -> *const u32 {
        engine().trim_triangles.as_ptr()
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn cc_sheet(ptr: *const u8, len: usize) -> u32 {
        // SAFETY: by this function's contract the bytes are readable for the call.
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        u32::from(engine().sheet(std::str::from_utf8(bytes).unwrap_or("")))
    }

    #[no_mangle]
    pub extern "C" fn cc_sheet_pixels() -> *const u8 {
        engine().sheet.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_sheet_width() -> u32 {
        engine().sheet_size[0]
    }

    #[no_mangle]
    pub extern "C" fn cc_sheet_height() -> u32 {
        engine().sheet_size[1]
    }

    #[no_mangle]
    pub extern "C" fn cc_body_update() -> u32 {
        engine().body_update()
    }

    #[no_mangle]
    pub extern "C" fn cc_body_point_count() -> usize {
        engine().body_positions.len() / 3
    }

    #[no_mangle]
    pub extern "C" fn cc_body_triangle_count() -> usize {
        engine().body_triangles.len() / 3
    }

    #[no_mangle]
    pub extern "C" fn cc_body_positions() -> *const f32 {
        engine().body_positions.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_body_normals() -> *const f32 {
        engine().body_normals.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_body_triangles() -> *const u32 {
        engine().body_triangles.as_ptr()
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    unsafe fn text<'a>(ptr: *const u8, len: usize) -> &'a str {
        // SAFETY: by this function's contract the bytes are readable for the call.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) }).unwrap_or("")
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn cc_trace_begin(ptr: *const u8, len: usize) -> u32 {
        // SAFETY: the same contract.
        engine().trace_begin(unsafe { text(ptr, len) })
    }

    #[no_mangle]
    pub extern "C" fn cc_trace_tile(x: u32, y: u32, w: u32, h: u32, from: u32, count: u32) -> usize {
        engine().trace_tile((x, y, w, h), from, count)
    }

    #[no_mangle]
    pub extern "C" fn cc_trace_numbers() -> *const f32 {
        engine().studio.tile.as_ptr()
    }

    #[no_mangle]
    pub extern "C" fn cc_film_begin(width: u32, height: u32) -> u32 {
        u32::from(engine().film_begin(width, height))
    }

    /// Adds to the film what the page wrote in the room `cc_numbers` gave.
    #[no_mangle]
    pub extern "C" fn cc_film_add(x: u32, y: u32, w: u32, h: u32, count: u32) -> u32 {
        let numbers = std::mem::take(&mut engine().studio.tile);
        u32::from(engine().film_add((x, y, w, h), count, &numbers))
    }

    #[no_mangle]
    pub extern "C" fn cc_film_noise(x: u32, y: u32, w: u32, h: u32) -> f32 {
        engine().film_noise((x, y, w, h))
    }

    #[no_mangle]
    pub extern "C" fn cc_film_develop(clean: u32) -> usize {
        engine().film_develop(clean != 0)
    }

    #[no_mangle]
    pub extern "C" fn cc_film_pixels() -> *const u8 {
        engine().studio.pixels.as_ptr()
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn cc_picture_file(
        ptr: *const u8,
        len: usize,
        width: u32,
        height: u32,
        jpg: u32,
    ) -> u32 {
        // SAFETY: by this function's contract the bytes are readable for the call.
        let rgba = unsafe { std::slice::from_raw_parts(ptr, len) };
        u32::from(engine().picture_file(rgba, width, height, jpg != 0))
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn cc_video_begin(
        ptr: *const u8,
        len: usize,
        width: u32,
        height: u32,
        fps: f32,
    ) -> u32 {
        // SAFETY: the same contract.
        engine().video_begin(unsafe { text(ptr, len) }, width, height, fps)
    }

    /// # Safety
    /// `ptr` must point to `len` readable bytes.
    #[no_mangle]
    pub unsafe extern "C" fn cc_video_push(ptr: *const u8, len: usize) -> u32 {
        // SAFETY: by this function's contract the bytes are readable for the call.
        engine().video_push(unsafe { std::slice::from_raw_parts(ptr, len) })
    }

    #[no_mangle]
    pub extern "C" fn cc_video_end() -> u32 {
        engine().video_end()
    }

    /// Room for `len` numbers the page writes a tile into; it stays until the next call.
    #[no_mangle]
    pub extern "C" fn cc_numbers(len: usize) -> *mut f32 {
        let tile = &mut engine().studio.tile;
        tile.clear();
        tile.resize(len, 0.0);
        tile.as_mut_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(e: &Engine) -> Json {
        Json::parse(std::str::from_utf8(e.result()).unwrap()).unwrap()
    }

    #[test]
    fn commands_answer_in_an_envelope() {
        let mut e = Engine::new();
        assert!(e.execute(r#"{"command":"pattern.add-rectangle","args":{"width":300,"height":400}}"#));
        let a = answer(&e);
        assert_eq!(a.get("ok").and_then(Json::as_bool), Some(true));
        assert!(a.get("result").and_then(|r| r.get("pattern")).is_some());
        assert!(!e.execute(r#"{"command":"pattern.delete","args":{"pattern":77}}"#));
        let a = answer(&e);
        assert_eq!(a.get("error").and_then(|r| r.get("code")).and_then(Json::as_str), Some("not-found"));
        assert!(!e.execute("not json"));
        assert_eq!(answer(&e).get("ok").and_then(Json::as_bool), Some(false));
        e.state();
        let s = answer(&e);
        assert_eq!(
            s.get("garment").and_then(|g| g.get("patterns")).and_then(Json::as_array).map(<[Json]>::len),
            Some(1)
        );
        e.commands();
        assert!(answer(&e).as_array().is_some_and(|c| c.len() > 30));
    }

    #[test]
    fn cloth_buffers_follow_the_session() {
        let mut e = Engine::new();
        e.session.body_cell = 30.0;
        assert_eq!(e.cloth_update(), 0);
        e.execute(r#"{"command":"sim.settings","args":{"particle_distance":40}}"#);
        e.execute(r#"{"command":"pattern.add-rectangle","args":{"width":300,"height":300}}"#);
        let v1 = e.cloth_build();
        assert!(v1 > 0);
        assert_eq!(e.cloth_positions.len(), e.cloth_normals.len());
        assert_eq!(e.cloth_flat.len() * 3, e.cloth_positions.len() * 2);
        let points = e.cloth_positions.len() / 3;
        assert!(e.cloth_triangles.iter().all(|&i| (i as usize) < points));
        // Stepping moves the points but keeps the version: the page reuses its index buffer.
        let before = e.cloth_positions.clone();
        e.execute(r#"{"command":"sim.step","args":{"frames":5}}"#);
        assert_eq!(e.cloth_update(), v1);
        assert_ne!(e.cloth_positions, before);
        // A new shape is a new mesh and a new version.
        e.execute(r#"{"command":"pattern.add-rectangle","args":{"width":200,"height":200}}"#);
        assert_eq!(e.cloth_update(), 0, "an edit that changes the shape drops the cloth");
        let v2 = e.cloth_build();
        assert!(v2 > 0 && v2 != v1);
        // Resetting the drape rebuilds the same shape: still a new version, since time went back.
        e.execute(r#"{"command":"sim.step","args":{"frames":3}}"#);
        e.cloth_update();
        e.execute(r#"{"command":"sim.reset"}"#);
        assert_ne!(e.cloth_update(), v2);
    }

    #[test]
    fn the_buffers_hold_what_is_to_be_seen() {
        let mut e = Engine::new();
        e.session.body_cell = 30.0;
        e.execute(r#"{"command":"sim.settings","args":{"particle_distance":40}}"#);
        for width in [300, 200] {
            let add =
                format!(r#"{{"command":"pattern.add-rectangle","args":{{"width":{width},"height":300}}}}"#);
            assert!(e.execute(&add));
        }
        let v1 = e.cloth_build();
        let runs = answer(&e).as_array().map(<[Json]>::len);
        let (points, triangles) = (e.cloth_positions.len(), e.cloth_triangles.len());
        assert!(runs == Some(2) && e.cloth_colors.is_empty());
        let first = e.session.doc().patterns[0].id;
        assert!(e.execute(&format!(r#"{{"command":"view.hide","args":{{"patterns":[{first}]}}}}"#)));
        let v2 = e.cloth_update();
        assert!(v2 != v1 && e.cloth_triangles.len() < triangles);
        assert_eq!(answer(&e).as_array().map(<[Json]>::len), Some(1));
        assert!(e.execute(r#"{"command":"view.reveal"}"#));
        assert!(e.execute(r#"{"command":"view.map","args":{"map":"strain"}}"#));
        e.cloth_update();
        assert_eq!((e.cloth_colors.len(), e.cloth_triangles.len()), (points, triangles));
        assert!(e.execute(r#"{"command":"view.style","args":{"garment":"thick"}}"#));
        e.cloth_update();
        assert_eq!((e.cloth_positions.len(), e.cloth_colors.len()), (2 * points, 2 * points));
        assert!(e.execute(r#"{"command":"view.show","args":{"volumes":true}}"#));
        let count = e.lines_update();
        assert!(count > 0 && e.line_positions.len() == 3 * count as usize);
        assert!(String::from_utf8_lossy(e.result()).contains("volumes"));
    }

    #[test]
    fn a_render_is_drawn_in_tiles_and_developed_and_films_are_written() {
        let mut e = Engine::new();
        e.session.body_cell = 30.0;
        assert_eq!(e.trace_begin(r#"{"width":40,"height":40,"x":30,"w":20}"#), 0);
        assert!(String::from_utf8_lossy(e.result()).contains("no part"));
        assert_eq!(e.trace_begin(r#"{"width":40,"height":60}"#), 1);
        assert!(e.film_begin(40, 60) && !e.film_begin(10_000, 10_000) && e.film_begin(40, 60));
        for y in [0, 30] {
            assert_eq!(e.trace_tile((0, y, 40, 30), 0, 2), 40 * 30 * cc_engine::trace::CHANNELS);
            let numbers = e.studio.tile.clone();
            assert!(e.film_add((0, y, 40, 30), 2, &numbers));
        }
        assert_eq!(e.trace_tile((20, 0, 40, 30), 0, 2), 0);
        assert!(e.film_noise((0, 0, 40, 60)) < 1.0 && e.film_develop(true) == 40 * 60 * 4);
        let pixels = e.studio.pixels.clone();
        assert!(e.picture_file(&pixels, 40, 60, false) && e.result().starts_with(b"\x89PNG"));
        assert!(e.picture_file(&pixels, 40, 60, true) && e.result().starts_with(&[0xff, 0xd8]));
        assert!(!e.picture_file(&pixels, 41, 60, true));
        assert_eq!((e.video_push(&pixels), e.video_begin("mp4", 40, 60, 10.0)), (0, 0));
        assert_eq!((e.video_begin("gif", 40, 60, 10.0), e.video_push(&pixels), e.video_end()), (1, 1, 1));
        assert!(e.result().starts_with(b"GIF89a"));
    }

    #[test]
    fn the_mannequin_is_rebuilt_only_when_it_changes() {
        let mut e = Engine::new();
        e.session.body_cell = 30.0;
        let v1 = e.body_update();
        assert!(v1 > 0 && !e.body_triangles.is_empty());
        assert_eq!(e.body_update(), v1);
        e.execute(r#"{"command":"avatar.set","args":{"visible":false}}"#);
        assert_eq!(e.body_update(), v1, "hiding it does not reshape it");
        e.execute(r#"{"command":"avatar.set","args":{"waist":800}}"#);
        assert_ne!(e.body_update(), v1);
    }

    #[test]
    fn imported_objects_share_one_mesh_with_a_range_each() {
        let mut e = Engine::new();
        assert_eq!(e.props_update(), 0);
        assert_eq!(answer(&e).as_array().map(<[Json]>::len), Some(0));
        let tetrahedron = "v 0 0 0\nv 20 0 0\nv 0 20 0\nv 0 0 20\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
        let data = cc_core::base64::encode(tetrahedron.as_bytes());
        for name in ["one.obj", "two.obj"] {
            let add =
                format!(r#"{{"command":"prop.add","args":{{"data":"{data}","name":"{name}","unit":"mm"}}}}"#);
            assert!(e.execute(&add), "{}", String::from_utf8_lossy(e.result()));
        }
        assert_eq!(e.props_update(), 8);
        let ranges = answer(&e);
        let ranges = ranges.as_array().unwrap();
        let field = |i: usize, name: &str| ranges[i].get(name).and_then(Json::as_f64);
        assert_eq!((field(0, "firstTriangle"), field(0, "triangles")), (Some(0.0), Some(4.0)));
        assert_eq!((field(1, "firstTriangle"), field(1, "triangles")), (Some(4.0), Some(4.0)));
        assert_ne!(field(0, "prop"), field(1, "prop"));
        assert_eq!(e.prop_positions.len(), e.prop_normals.len());
        let points = (e.prop_positions.len() / 3) as u32;
        // The second object's triangles name its own points, not the first one's.
        assert!(e.prop_triangles[12..].iter().all(|&i| i >= points / 2 && i < points));
        assert!(e.execute(r#"{"command":"edit.undo"}"#));
        assert_eq!(e.props_update(), 4);
    }
}
