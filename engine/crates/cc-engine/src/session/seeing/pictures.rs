//! Pictures of the fitting room as PNG files: one, several views in one go, or a turn all round.
//! They show what the fitting room shows: the same pieces, styles, maps, lights and marks.

use super::{grid_lines, scale, unit, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::look::{GARMENT, MANNEQUIN, MAPS};
use crate::png;
use crate::render::{self, Camera, Faces, Lines, Paint, RenderOptions, Surface, STUDIO};
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::math::{v3, Vec3};
use cc_core::project::color_from_hex;

pub const SIDES: &[&str] = &["current", "front", "back", "left", "right", "three-quarter", "top"];
pub const TURNS: &[&str] = &["counterclockwise", "clockwise"];
/// The most pixels in a picture and the most pictures in a turn.
const MAX_PIXELS: u64 = 40_000_000;
const MAX_TURN: i64 = 360;

struct Shot {
    width: u32,
    height: u32,
    /// None is see-through.
    background: Option<([f32; 3], [f32; 3])>,
    /// Without the grid, the pins and the other marks that only help to work.
    clean: bool,
    ppi: Option<f32>,
}

fn angles(side: &str) -> Option<(f32, f32)> {
    Some(match side {
        "front" => (0.0, 4.0),
        "back" => (180.0, 4.0),
        "left" => (90.0, 4.0),
        "right" => (-90.0, 4.0),
        "three-quarter" => (32.0, 10.0),
        "top" => (0.0, 90.0),
        _ => return None,
    })
}

/// A PNG that says how many pixels go in an inch when it is printed.
pub fn with_ppi(png: Vec<u8>, ppi: Option<f32>) -> Vec<u8> {
    let Some(ppi) = ppi else { return png };
    let per_metre = (ppi / 0.0254).round() as u32;
    let mut chunk = b"pHYs".to_vec();
    chunk.extend(per_metre.to_be_bytes());
    chunk.extend(per_metre.to_be_bytes());
    chunk.push(1);
    let crc = png::crc32(&chunk);
    // Right after the signature and the header chunk.
    let (head, rest) = png.split_at(33);
    let mut out = head.to_vec();
    out.extend(9u32.to_be_bytes());
    out.extend(chunk);
    out.extend(crc.to_be_bytes());
    out.extend_from_slice(rest);
    out
}

impl Session {
    /// A picture of the fitting room as PNG bytes. `view` is front, back, left, right, top or
    /// three-quarter; anything else gives the three-quarter view.
    pub fn snapshot(&mut self, view: &str, width: u32, height: u32, wireframe: bool) -> Vec<u8> {
        let (width, height) = (width.clamp(16, 4096), height.clamp(16, 4096));
        png::encode(width, height, 3, &self.snapshot_pixels(view, width, height, wireframe))
    }

    /// The same picture as rows of RGB bytes.
    pub(in crate::session) fn snapshot_pixels(
        &mut self,
        view: &str,
        width: u32,
        height: u32,
        wireframe: bool,
    ) -> Vec<u8> {
        let (garment, mannequin) = (self.seeing.look.garment, self.seeing.look.mannequin);
        if wireframe {
            let mesh = |list: &[&str], now| list.iter().position(|w| *w == "mesh").unwrap_or(now);
            self.seeing.look.garment = mesh(GARMENT, garment);
            self.seeing.look.mannequin = mesh(MANNEQUIN, mannequin);
        }
        let (width, height) = (width.clamp(16, 4096), height.clamp(16, 4096));
        let background = Some(self.seeing.look.background.unwrap_or(STUDIO));
        let shot = Shot { width, height, background, clean: false, ppi: None };
        let (yaw, pitch) = angles(view).unwrap_or((32.0, 10.0));
        let camera = self.framed(yaw, pitch, &shot);
        let pixels = self.draw(&camera, &shot);
        (self.seeing.look.garment, self.seeing.look.mannequin) = (garment, mannequin);
        render::opaque(&pixels)
    }

    /// One picture of the room turning, for a film: RGBA, on its background or see-through.
    pub(in crate::session) fn turn_frame(
        &mut self,
        yaw: f32,
        width: u32,
        height: u32,
        clear: bool,
    ) -> Vec<u8> {
        let (width, height) = (width.clamp(16, 4096), height.clamp(16, 4096));
        let background = if clear { None } else { Some(self.seeing.look.background.unwrap_or(STUDIO)) };
        let shot = Shot { width, height, background, clean: true, ppi: None };
        let camera = self.framed(yaw, 4.0, &shot);
        self.draw(&camera, &shot)
    }

    /// The room as a camera sees it, on its background and without the marks that help to work: RGBA.
    pub fn room_picture(&mut self, camera: &Camera, width: u32, height: u32) -> Vec<u8> {
        let background = Some(self.seeing.look.background.unwrap_or(STUDIO));
        self.draw(camera, &Shot { width, height, background, clean: true, ppi: None })
    }

    /// The room from a direction, all of what is shown in the picture.
    fn framed(&mut self, yaw: f32, pitch: f32, shot: &Shot) -> Camera {
        let (lo, hi) = self.room_box(&[], &[]).unwrap_or((v3(-500.0, 0.0, -500.0), v3(500.0, 1000.0, 500.0)));
        let lens = Camera { yaw, pitch, ..self.seeing.look.camera };
        lens.framed(lo, hi, shot.width as f32 / shot.height as f32)
    }

    fn draw(&mut self, camera: &Camera, shot: &Shot) -> Vec<u8> {
        let _ = self.ensure_cloth();
        let dressed = self.drawn_cloth();
        // What is sewn on goes with the whole garment: looked at piece by piece, it would hang in the air.
        let trims = if self.seeing.look.alone.is_none() && dressed.is_some() {
            self.trim_parts(true)
        } else {
            Vec::new()
        };
        let mut lines = self.room_lines();
        // Seams and the lines of the pieces are part of the garment; the rest only helps to work.
        lines.retain(|l| !shot.clean || matches!(l.0, "seams" | "lines" | "baselines"));
        let readings = if self.seeing.look.shows("measures") { self.readings() } else { Vec::new() };
        let legend =
            if self.seeing.look.shows("legend") && dressed.is_some() { self.read_map().ok() } else { None };
        let body_shown = self.body_shown();
        self.ensure_shape();
        let mut worn: Vec<render::Worn> = match &dressed {
            Some(d) if d.colors.is_empty() => d.runs.iter().map(|r| self.worn(r, true)).collect(),
            _ => Vec::new(),
        };
        // Fabrics with a height map have their relief raised (session/fabrics/relief.rs).
        let raised = match &dressed {
            Some(d) if d.colors.is_empty() => self.raised(d, &mut worn),
            _ => None,
        };
        let (look, body) = (&self.seeing.look, {
            let b = self.body.as_ref().expect("the body was just built");
            b.drawn.as_ref().unwrap_or(&b.mesh)
        });
        let mut surfaces: Vec<Surface<'_>> = Vec::new();
        if body_shown {
            surfaces.push(Surface {
                alpha: look.body_alpha(),
                mesh: MANNEQUIN[look.mannequin] == "mesh",
                behind: 4.0,
                ..Surface::plain(
                    &body.positions,
                    &body.normals,
                    &body.triangles,
                    self.doc.avatar.figure.skin.color.unwrap_or([0.62; 3]),
                )
            });
        }
        if let Some(d) = &dressed {
            let (positions, normals, triangles, flat) = match &raised {
                Some(r) => (&r.positions, &r.normals, &r.triangles, &r.flat),
                None => (&d.positions, &d.normals, &d.triangles, &d.flat),
            };
            let paint =
                if d.colors.is_empty() { Paint::Fabrics(&worn, flat) } else { Paint::Points(&d.colors) };
            surfaces.push(Surface {
                positions,
                normals,
                triangles,
                paint,
                faces: look.cloth_faces(),
                back: look.back(),
                alpha: look.cloth_alpha(),
                mesh: GARMENT[look.garment] == "mesh",
                behind: 0.0,
            });
        }
        let props =
            if look.shows("objects") && look.alone.is_none() { self.prop_surfaces() } else { Vec::new() };
        for t in &trims {
            let plain =
                Surface::plain(&t.surface.positions, &t.surface.normals, &t.surface.triangles, t.color);
            surfaces.push(Surface { faces: Faces::Both, ..plain });
        }
        for (_, color, s) in &props {
            // Objects made elsewhere may be wound either way: both sides are drawn.
            let plain = Surface::plain(&s.positions, &s.normals, &s.triangles, *color);
            surfaces.push(Surface { faces: Faces::Both, ..plain });
        }

        let (top, bottom) = shot.background.unwrap_or(STUDIO);
        let light = top.iter().chain(&bottom).sum::<f32>() > 3.0;
        let ink = if light { [0.0; 3] } else { [1.0; 3] };
        let faint = [0, 1, 2].map(|k| bottom[k] + (ink[k] - bottom[k]) * 0.16);
        let (grid, pins): (Vec<Vec3>, Vec<Vec3>);
        let mut drawn: Vec<Lines<'_>> = Vec::new();
        if !shot.clean {
            if look.shows("grid") {
                grid = grid_lines();
                drawn.push(Lines { points: &grid, color: faint, width: 1.0, over: false });
            }
            if look.shows("pins") {
                pins = self.doc.pins.iter().flat_map(|p| [p.to, p.to]).collect();
                drawn.push(Lines { points: &pins, color: ink, width: 7.0, over: true });
            }
        }
        for (kind, points) in &lines {
            let (color, width) = if matches!(*kind, "seams" | "lines" | "baselines") {
                ([0.05; 3], 2.0)
            } else {
                (faint, 1.2)
            };
            drawn.push(Lines { points, color, width, over: false });
        }
        // Pictures of any size have lines and numbers one can read.
        let unit_px = (shot.height.min(shot.width * 4 / 3) as f32 / 900.0).max(0.6);
        let taped: Vec<(&super::Measure, f32, Vec<Vec3>, Vec3)> = readings
            .iter()
            .filter(|(m, _)| m.is_shown())
            .filter_map(|(m, r)| {
                let (value, path) = r.as_ref()?;
                let pairs = path.windows(2).flat_map(|w| [w[0], w[1]]).collect();
                let label = if path.len() == 2 { path[0].lerp(path[1], 0.5) } else { path[path.len() / 2] };
                Some((m, *value, pairs, label))
            })
            .collect();
        let marks: Vec<(&super::Measure, Vec<Vec3>)> = taped
            .iter()
            .filter(|(m, _, points, _)| m.marker() > 0.0 && m.has_ends() && !points.is_empty())
            .map(|(m, _, p, _)| (*m, vec![p[0], p[0], p[p.len() - 1], p[p.len() - 1]]))
            .collect();
        for (_, _, points, _) in &taped {
            drawn.push(Lines { points, color: ink, width: 2.0 * unit_px, over: true });
        }
        for (m, ends) in &marks {
            drawn.push(Lines { points: ends, color: ink, width: m.marker() * unit_px, over: true });
        }
        let section = look.section.on.then(|| (look.section.at, look.section.axes().2));
        let options = RenderOptions {
            width: shot.width,
            height: shot.height,
            background: shot.background,
            lights: look.lights(),
            section,
        };
        let mut pixels = render::render(&surfaces, &drawn, camera, &options);

        let dots = (unit_px * 1.6).round().max(1.0) as i32;
        let byte = |c: [f32; 3]| c.map(|v| (v * 255.0).round() as u8);
        let (text_color, paper) = (byte(ink), byte(if light { [1.0; 3] } else { [0.0; 3] }));
        let mut tag = |x: i32, y: i32, text: &str| {
            let (w, h) = render::text_size(text, dots);
            let at = (x - w / 2 - 2 * dots, y - h / 2 - 2 * dots);
            render::rectangle(&mut pixels, shot.width as usize, at, (w + 4 * dots, h + 4 * dots), paper);
            render::write(&mut pixels, shot.width as usize, (x - w / 2, y - h / 2), dots, text_color, text);
        };
        if look.shows("lengths") {
            for (_, value, _, at) in taped.iter().filter(|(m, ..)| m.is_labelled()) {
                let (x, y, z) = camera.project(*at, shot.width as f32, shot.height as f32);
                if z > 0.0 {
                    tag(x as i32, y as i32, &self.length_text(*value));
                }
            }
        }
        if let Some(legend) = legend {
            self.draw_legend(&mut pixels, shot, &legend, dots * 2, (text_color, paper));
        }
        pixels
    }

    /// A length as the person reads it, in the garment's unit.
    fn length_text(&self, mm: f32) -> String {
        let u = self.doc.unit;
        let decimals = self.seeing.preferences.decimals(u);
        let name = if u == cc_core::doc::Unit::Inch { "in" } else { u.key() };
        format!("{:.decimals$} {name}", mm / u.mm())
    }

    /// The scale of the map down the left side: each step's colour and what it stands for. The fit
    /// map has the share of the garment in each class instead, from loose at the bottom up.
    fn draw_legend(
        &self,
        pixels: &mut [u8],
        shot: &Shot,
        legend: &Json,
        dots: i32,
        (ink, paper): ([u8; 3], [u8; 3]),
    ) {
        let map = &self.seeing.look.map;
        let mut rows: Vec<(String, [f32; 3])> = scale(map)
            .into_iter()
            .map(|(v, c)| {
                (
                    format!(
                        "{} {}",
                        if v.abs() < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") },
                        unit(map)
                    ),
                    c,
                )
            })
            .collect();
        if MAPS[map.kind] == "fit" {
            let steps = legend.get("steps").and_then(Json::as_array).unwrap_or(&[]);
            rows = (0..4)
                .rev()
                .filter_map(|k| {
                    let share = steps.get(k)?.get("share")?.as_f32()?;
                    Some((format!("{share:.1} %"), map.fit_color(k)))
                })
                .collect();
        }
        let (width, side) = (shot.width as usize, 11 * dots / 2);
        let widest = rows.iter().map(|r| render::text_size(&r.0, dots / 2).0).max().unwrap_or(0);
        let (x, y) = (3 * dots, 3 * dots);
        let box_size = (side + widest + 4 * dots, side * rows.len() as i32 + 2 * dots);
        render::rectangle(pixels, width, (x, y), box_size, paper);
        for (k, (text, color)) in rows.iter().enumerate() {
            let top = y + dots + side * k as i32;
            let c = color.map(|v| (v * 255.0).round() as u8);
            render::rectangle(pixels, width, (x + dots, top), (side, side), c);
            let middle = top + (side - render::text_size(text, dots / 2).1) / 2;
            render::write(pixels, width, (x + side + 2 * dots, middle), dots / 2, ink, text);
        }
    }

    fn shot(&self, a: &Args<'_>) -> Result<Shot, CommandError> {
        let width = a.integer("width", 16, 8192)?.unwrap_or(1200) as u32;
        let height = a.integer("height", 16, 8192)?.unwrap_or(1600) as u32;
        if width as u64 * height as u64 > MAX_PIXELS {
            return Err(CommandError::refused("that picture is too large; keep it under 40 million pixels"));
        }
        let color = |name| match a.text(name)? {
            Some(hex) => color_from_hex(hex)
                .map(Some)
                .ok_or_else(|| CommandError::bad(format!("'{name}' must be a colour such as #a1b2c3"))),
            None => Ok(None),
        };
        let chosen = match (color("top")?, color("bottom")?) {
            (None, None) => self.seeing.look.background.unwrap_or(STUDIO),
            (Some(c), None) | (None, Some(c)) => (c, c),
            (Some(t), Some(b)) => (t, b),
        };
        let see_through = a.flag("transparent")?.unwrap_or(false);
        Ok(Shot {
            width,
            height,
            background: (!see_through).then_some(chosen),
            clean: a.flag("clean")?.unwrap_or(true),
            ppi: a.number("ppi", 10.0, 2400.0)?,
        })
    }

    fn camera_of(&mut self, view: Id) -> Result<(String, Camera, Option<Json>), CommandError> {
        let found = self.seeing.look.views.iter().find(|v| v.id == view);
        let v = found.ok_or_else(|| CommandError::not_found("saved view", view))?;
        Ok((v.name.clone(), v.camera, v.display.clone()))
    }

    fn file(&self, name: String, shot: &Shot, width: u32, height: u32, pixels: &[u8]) -> Json {
        let png = match shot.background {
            None => png::encode(width, height, 4, pixels),
            Some(_) => png::encode(width, height, 3, &render::opaque(pixels)),
        };
        let data = cc_core::base64::encode(&with_ppi(png, shot.ppi));
        Json::obj().with("name", Json::str(name)).with("data", Json::str(data))
    }

    fn one_picture(&mut self, a: &Args<'_>) -> CommandResult {
        let shot = self.shot(a)?;
        let side = a.choice("side")?.unwrap_or("current");
        let camera = match angles(side) {
            Some((yaw, pitch)) => self.framed(yaw, pitch, &shot),
            None => self.seeing.look.camera,
        };
        let pixels = self.draw(&camera, &shot);
        let file = self.file(format!("{side}.png"), &shot, shot.width, shot.height, &pixels);
        Ok(Json::obj().with("files", Json::Arr(vec![file])))
    }

    /// A picture of each saved view, or of the four sides when none is saved or asked for, and on
    /// request one more with all of them in a row.
    fn many_views(&mut self, a: &Args<'_>) -> CommandResult {
        let shot = self.shot(a)?;
        let mut wanted = a.ids("views", 200)?;
        let strip = a.flag("strip")?.unwrap_or(false);
        if wanted.is_empty() && !a.flag("sides")?.unwrap_or(false) {
            wanted = self.seeing.look.views.iter().map(|v| v.id).collect();
        }
        let mut shots: Vec<(String, Camera, Option<Json>)> = Vec::new();
        for id in wanted {
            shots.push(self.camera_of(id)?);
        }
        if shots.is_empty() {
            for side in ["front", "right", "back", "left"] {
                let (yaw, pitch) = angles(side).expect("a side that is known");
                shots.push((side.to_string(), self.framed(yaw, pitch, &shot), None));
            }
        }
        let layout = a.choice("layout")?.unwrap_or("horizontal");
        let n = shots.len();
        let (columns, rows) = match layout {
            "vertical" => (1, n),
            "box" => {
                let columns = (n as f64).sqrt().ceil() as usize;
                (columns.max(1), n.div_ceil(columns.max(1)))
            }
            _ => (n.max(1), 1),
        };
        let wide = shot.width as u64 * columns as u64;
        let high = shot.height as u64 * rows as u64;
        if strip && (wide > 60_000 || wide * high > 4 * MAX_PIXELS) {
            return Err(CommandError::refused("the views on one sheet would make too large a picture"));
        }
        let before = self.seeing.look.clone();
        let (mut files, mut sheet) = (Vec::new(), Vec::new());
        for (k, (name, camera, display)) in shots.iter().enumerate() {
            if let Some(d) = display {
                self.seeing.look.read_display(d).map_err(CommandError::refused)?;
            }
            let pixels = self.draw(camera, &shot);
            self.seeing.look = before.clone();
            let safe: String = name
                .chars()
                .map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' })
                .collect();
            files.push(self.file(
                format!("{:02} {safe}.png", k + 1),
                &shot,
                shot.width,
                shot.height,
                &pixels,
            ));
            if strip {
                sheet.push(pixels);
            }
        }
        if strip {
            // The sheet, with a colour of the background in the cells no view covers.
            let empty = match shot.background {
                Some((top, _)) => {
                    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    [c(top[0]), c(top[1]), c(top[2]), 255]
                }
                None => [0, 0, 0, 0],
            };
            let (w, h) = (shot.width as usize, shot.height as usize);
            let stride = w * 4;
            let mut all = vec![0u8; (wide * high * 4) as usize];
            for p in all.chunks_exact_mut(4) {
                p.copy_from_slice(&empty);
            }
            for (k, pixels) in sheet.iter().enumerate() {
                let (column, row) = (k % columns, k / columns);
                for y in 0..h {
                    let to = ((row * h + y) * wide as usize + column * w) * 4;
                    all[to..to + stride].copy_from_slice(&pixels[y * stride..(y + 1) * stride]);
                }
            }
            files.push(self.file("all.png".to_string(), &shot, wide as u32, high as u32, &all));
        }
        Ok(Json::obj().with("files", Json::Arr(files)))
    }

    /// A turn round the garment as numbered pictures, or only one of them.
    fn turntable(&mut self, a: &Args<'_>) -> CommandResult {
        let shot = self.shot(a)?;
        let count = a.integer("count", 2, MAX_TURN)?.unwrap_or(36);
        let from = a.number("from", -360.0, 360.0)?.unwrap_or(0.0);
        let pitch = a.number("pitch", -80.0, 80.0)?.unwrap_or(4.0);
        // The garment turns: seen from above, a counterclockwise turn brings its right side first.
        let sign = if a.choice("direction")? == Some("clockwise") { 1.0 } else { -1.0 };
        let frames: Vec<i64> = match a.integer("frame", 1, count)? {
            Some(k) => vec![k],
            None => (1..=count).collect(),
        };
        if frames.len() as u64 * shot.width as u64 * shot.height as u64 > 8 * MAX_PIXELS {
            return Err(CommandError::refused(
                "that is too much for one go; ask for its pictures one by one",
            ));
        }
        let mut files = Vec::new();
        for k in frames {
            let yaw = (from + sign * 360.0 * (k - 1) as f32 / count as f32).rem_euclid(360.0);
            let camera = self.framed(yaw, pitch, &shot);
            let pixels = self.draw(&camera, &shot);
            files.push(self.file(format!("turntable-{k:03}.png"), &shot, shot.width, shot.height, &pixels));
        }
        Ok(Json::obj().with("count", (count as u32).into()).with("files", Json::Arr(files)))
    }

    pub(super) fn query_pictures(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "picture.render" => self.one_picture(a),
            "picture.views" => self.many_views(a),
            "picture.turntable" => self.turntable(a),
            _ => return None,
        })
    }
}
