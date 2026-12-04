//! Looking at the garment: how it is shown, maps of how it fits, measures on it, where its pieces
//! stand round the mannequin, and pictures of it.
//!
//! The fitting room and the engine's own pictures draw what `drawn_cloth`, `room_lines` and `look` say, so
//! they show the same.

mod arrange;
mod measures;
mod pictures;
mod preferences;

use super::{ray, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::look::{self, Look, Map, FIT, GARMENT, MAPS, STEPS};
use crate::render::Camera;
pub use arrange::ORIENTATIONS;
use cc_core::doc::{Avatar, Fabric, Id, Solver};
use cc_core::json::Json;
use cc_core::math::{v3, Vec2, Vec3};
use cc_core::project::color_from_hex;
use cc_sim::maps::{self, Maps};
use cc_sim::surface::Landmarks;
use cc_sim::tape::Spot;
pub(in crate::session) use measures::cloth_spot;
pub use measures::{HOW as TAPES, ON as MEASURED};
pub use pictures::with_ppi;
pub use pictures::{SIDES as PICTURE_SIDES, TURNS};
pub use preferences::{AXES, GIZMOS, NAVIGATION, THEMES};

use measures::Measure;
use preferences::Preferences;

/// What the session keeps for looking at the garment; none of it is part of the garment.
#[derive(Default)]
pub(super) struct Seeing {
    pub look: Look,
    measures: Vec<Measure>,
    /// Pieces cut in two and the new piece of each: what is measured on one may now be on the other.
    pub heirs: Vec<(Id, Id)>,
    /// The mannequin's landmarks with its arm followed to the wrist, and the mannequin they are of.
    body: Option<(Avatar, Landmarks, [f32; 3])>,
    /// When the cloth was last settled finely, by its own time: the maps are fair while it has not
    /// been simulated since.
    settled: Option<f32>,
    /// The lines inside the pieces as places on the cloth, for the garment and the mesh they were made of.
    lines: Option<InnerLines>,
    /// Where the edges lie on the cloth. See `picking`.
    pub edges: super::picking::Edges,
    /// Seams that are not drawn, on the table or in the room.
    pub hidden_seams: Vec<Id>,
    /// The sewing tool is in hand: every edge is drawn in the room.
    pub sewing: bool,
    pub preferences: Preferences,
    /// The last change made on its own, to be made again: its command and arguments.
    pub last: Option<(&'static str, Json)>,
}

impl Seeing {
    /// Another garment: what named the pieces of the old one goes.
    pub fn forget(&mut self) {
        self.look.hidden.clear();
        self.look.alone = None;
        self.hidden_seams.clear();
        self.edges = Default::default();
        self.look.limits.clear();
        self.measures.clear();
        self.heirs.clear();
        self.lines = None;
        self.settled = None;
        self.last = None;
    }
}

/// The revision and the triangles they are of, and then each stretch: its piece, whether it is a guide,
/// and its two ends.
type InnerLines = (u64, usize, Vec<(Id, bool, [Spot; 2])>);

/// The cloth as it is to be drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dressed {
    /// Millimetres.
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// Where each point lies on its pattern.
    pub flat: Vec<Vec2>,
    /// An sRGB colour per point, or nothing when the fabrics are drawn as they look.
    pub colors: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub runs: Vec<Run>,
}

/// The triangles of one piece in a `Dressed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub pattern: Id,
    pub fabric: Id,
    pub first_triangle: u32,
    pub triangles: u32,
    /// From which of its triangles on they are of the back, and from which of the cut edge: past the end
    /// unless the cloth is drawn with its thickness.
    pub parts: [u32; 2],
}

/// Passes of the solver in a frame while the cloth is settled to be read. With the dozen it is draped
/// with, the quick simulator leaves the cloth stretched by a few per cent under its own weight, far
/// more than it would be; with these it agrees with the measured one.
const FINE: u32 = 48;

/// Colours far from each other for things in a row.
fn apart(index: usize) -> [f32; 3] {
    let hue = (index as f32 * 0.618_034).fract() * 6.0;
    let (low, high) = (0.38, 0.88 - 0.12 * (index % 3) as f32);
    let ramp = |shift: f32| {
        let d = ((hue + shift).rem_euclid(6.0) - 3.0).abs() - 1.0;
        low + (high - low) * d.clamp(0.0, 1.0)
    };
    [ramp(0.0), ramp(4.0), ramp(2.0)]
}

impl Session {
    pub fn look(&self) -> &Look {
        &self.seeing.look
    }

    /// The settings of the fitting room for the interface: what is chosen, and what that means when
    /// it is drawn.
    pub(super) fn look_json(&self) -> Json {
        let look = &self.seeing.look;
        let alone = look.alone.as_ref().map(|l| Json::Arr(l.iter().map(|&i| i.into()).collect()));
        let limits = self
            .doc
            .fabrics
            .iter()
            .map(|f| {
                let (limit, chosen) = self.limit(f);
                Json::obj()
                    .with("fabric", f.id.into())
                    .with("stretch", limit.map_or(1.0, |l| l).into())
                    .with("chosen", chosen.into())
            })
            .collect();
        let hidden = self.seeing.hidden_seams.iter().filter(|id| self.doc.seam(**id).is_some());
        look.to_json()
            .with("hiddenSeams", Json::Arr(hidden.map(|&id| id.into()).collect()))
            .with("alone", alone.unwrap_or(Json::Null))
            .with("limits", Json::Arr(limits))
            .with("draw", look.drawing_json())
    }

    /// The stretch a person set as a fabric's limit along its threads; failing that, its own, in the
    /// direction that gives more.
    fn limit(&self, f: &Fabric) -> (Option<f32>, bool) {
        match self.seeing.look.limits.iter().find(|l| l.0 == f.id) {
            Some(l) => (Some(l.1), true),
            None => {
                let [weft, warp, _] = maps::fibres(f).limits();
                (Some(weft.max(warp)), false)
            }
        }
    }

    /// The comfortable stretch of a fabric across, along and on the bias.
    fn limits(&self, f: &Fabric) -> [f32; 3] {
        let own = maps::fibres(f).limits();
        match self.seeing.look.limits.iter().find(|l| l.0 == f.id) {
            // One number for the fabric: the threads that give more get it, and the other directions
            // keep their share of it.
            Some(&(_, chosen)) => {
                let along = own[0].max(own[1]);
                own.map(|l| (l * chosen / along).max(1e-3))
            }
            None => own,
        }
    }

    fn maps(&mut self) -> Result<Maps, CommandError> {
        self.ensure_cloth()?;
        self.ensure_body();
        let (Some(cloth), Some(body)) = (self.cloth.as_ref(), self.body.as_ref()) else {
            return Err(CommandError::refused("there is no cloth"));
        };
        Ok(maps::read(&self.doc, cloth, Some(&body.grid)))
    }

    /// The fit class of a point: 0 loose, 1 tight, 2 very tight, 3 cannot be worn.
    fn fit_class(&self, maps: &Maps, i: usize, limits: [f32; 3]) -> usize {
        // Cloth that hangs free may stretch under its own weight without being tight on anybody.
        if maps.distance.get(i).is_some_and(|&d| d > self.doc.sim.collision_gap + 5.0) {
            return 0;
        }
        let force = maps.strain[i].force(limits).into_iter().fold(0.0, f32::max);
        FIT.iter().filter(|&&f| force >= f).count()
    }

    /// The value of the map in use at a point, as its scale counts it, and its share of the scale.
    fn map_value(&self, maps: &Maps, i: usize, fabric: &Fabric, limits: [f32; 3]) -> (f32, f32) {
        let map = &self.seeing.look.map;
        let top = map.top();
        let one = |v: [f32; 3]| match map.direction {
            0 => v.into_iter().fold(f32::NEG_INFINITY, f32::max),
            d => v[d - 1],
        };
        match MAPS[map.kind] {
            "strain" if map.scale == 1 => {
                let v = one(maps.strain[i].force(limits)).max(0.0);
                (v * 100.0, v)
            }
            "strain" => {
                let s = maps.strain[i];
                let v = 100.0 * (1.0 + one([s.weft, s.warp, s.bias]));
                (v, (v - 100.0) / (top - 100.0))
            }
            "stress" => {
                // Newtons per metre of width over millimetres of thickness are kilopascals.
                let t = maps.tension[i] * (1.0 / fabric.thickness.max(0.05));
                let v = match map.direction {
                    1 => t.x,
                    2 => t.y,
                    _ => t.x.max(t.y),
                };
                (v, v / top)
            }
            "pressure" => (maps.pressure[i], maps.pressure[i] / top),
            // The nearer the body the further up the scale.
            "distance" => (maps.distance[i], 1.0 - maps.distance[i] / top),
            "fit" => {
                let class = self.fit_class(maps, i, limits);
                (class as f32, class as f32 / 3.0)
            }
            _ => (0.0, 0.0),
        }
    }

    /// Values of the map at every point, and the colours they are drawn in.
    fn map_colors(&mut self) -> Result<Vec<[f32; 3]>, CommandError> {
        let maps = self.maps()?;
        let (Some(cloth), map) = (self.cloth.as_ref(), &self.seeing.look.map) else {
            return Ok(Vec::new());
        };
        // The points of the pieces follow one another, in the order of the pieces.
        let mut out = Vec::with_capacity(cloth.point_count());
        let fallback = Fabric::new(0, "");
        for piece in &cloth.pieces {
            let fabric = self.doc.fabric(piece.fabric).unwrap_or(&fallback);
            let limits = self.limits(fabric);
            out.extend((0..piece.point_count).map(|k| {
                let (value, share) = self.map_value(&maps, (piece.first_point + k) as usize, fabric, limits);
                if MAPS[map.kind] == "fit" {
                    map.fit_color(value as usize)
                } else {
                    map.color(share)
                }
            }));
        }
        Ok(out)
    }

    /// The cloth as the fitting room is to show it now: without the pieces that are hidden, with its
    /// thickness when that is asked for, in the colours of a map when there is one.
    pub fn drawn_cloth(&mut self) -> Option<Dressed> {
        self.cloth.as_ref()?;
        let map = self.seeing.look.map.kind > 0;
        let painted = if map { self.map_colors().ok()? } else { Vec::new() };
        let (cloth, look) = (self.cloth.as_ref()?, &self.seeing.look);
        let mut d = Dressed {
            positions: cloth.positions_mm(),
            normals: cloth.normals(),
            flat: cloth.flat.clone(),
            colors: painted,
            ..Dressed::default()
        };
        let style = GARMENT[look.garment];
        if !map && matches!(style, "plain" | "mesh" | "pieces") {
            d.colors = vec![if style == "mesh" { [0.88; 3] } else { [0.78; 3] }; d.positions.len()];
            if style == "pieces" {
                for (k, piece) in cloth.pieces.iter().enumerate() {
                    let first = piece.first_point as usize;
                    d.colors[first..first + piece.point_count as usize].fill(apart(k));
                }
            }
        }
        let fallback = Fabric::new(0, "");
        for piece in
            cloth.pieces.iter().filter(|p| look.shows_piece(p.pattern) && self.strip_shown(p.pattern))
        {
            let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
            let triangles = &cloth.triangles[range];
            let first_triangle = d.triangles.len() as u32;
            let mut parts = [u32::MAX; 2];
            if style == "thick" {
                let own = self.doc.artwork.piece(piece.pattern).drawn;
                let half = (self.doc.fabric(piece.fabric).unwrap_or(&fallback).thickness + own) * 0.5;
                let doubled = self.doc.details.doubled(piece.pattern);
                thicken(&mut d, triangles, piece.first_point, piece.point_count, half, look.faces, doubled);
                let sheet = triangles.len() as u32;
                let sides = [sheet * u32::from(look.faces != 2), sheet * u32::from(look.faces != 1)];
                parts = [sides[0], sides[0] + sides[1]];
            } else {
                d.triangles.extend_from_slice(triangles);
            }
            d.runs.push(Run {
                pattern: piece.pattern,
                fabric: piece.fabric,
                first_triangle,
                triangles: d.triangles.len() as u32 - first_triangle,
                parts,
            });
        }
        Some(d)
    }

    /// The lines drawn in the room besides the surfaces, each kind as pairs of points.
    pub fn room_lines(&mut self) -> Vec<(&'static str, Vec<Vec3>)> {
        let mut out = Vec::new();
        let (seams, sewing) = (self.seeing.look.shows("seams"), self.seeing.sewing);
        if seams || sewing {
            let edges = self.laid_edges();
            let pairs = |line: &[Vec3]| line.windows(2).flat_map(|w| [w[0], w[1]]).collect::<Vec<_>>();
            let hidden = &self.seeing.hidden_seams;
            let sewn = self.doc.seams.iter().filter(|s| s.active && !hidden.contains(&s.id));
            let sides = sewn.flat_map(|s| s.sides());
            let line = |(e, span): (cc_core::doc::EdgeRef, [f32; 2])| {
                edges.iter().find(|l| l.0 == e).map(|l| pairs(&super::picking::part(&l.1, span)))
            };
            out.push(("seams", sides.filter_map(line).flatten().collect()));
            if sewing {
                out.push(("edges", edges.iter().flat_map(|l| pairs(&l.1)).collect()));
            }
        }
        let look = &self.seeing.look;
        if let Some(cloth) = self.cloth.as_ref().filter(|_| look.shows("threads")) {
            // From each point of a seam to the one it is drawn to, until they meet.
            let pos = cloth.positions_mm();
            let shown = |i: u32| {
                let piece =
                    cloth.pieces.iter().find(|p| (p.first_point..p.first_point + p.point_count).contains(&i));
                piece.is_some_and(|p| look.shows_piece(p.pattern))
            };
            let pairs = cloth.seams().iter().filter(|s| shown(s.0) && shown(s.1));
            let ends =
                pairs.map(|s| [pos[s.0 as usize], pos[s.1 as usize]]).filter(|e| e[0].distance(e[1]) > 2.0);
            out.push(("threads", ends.flatten().collect()));
        }
        if self.seeing.look.shows("lines") {
            out.push(("lines", self.inner_lines(false)));
            let guides = self.guide_lines();
            if !guides.is_empty() {
                out.push(("guides", guides));
            }
        }
        if self.seeing.look.shows("baselines") {
            out.push(("baselines", self.inner_lines(true)));
        }
        out.extend(self.skin_lines());
        let look = &self.seeing.look;
        if look.section.on && look.section.frame {
            let (u, v, _) = look.section.axes();
            let mut lines = Vec::new();
            for k in -4..=4 {
                let s = k as f32 * 100.0;
                let c = look.section.at;
                lines.extend([c + u * s - v * 400.0, c + u * s + v * 400.0]);
                lines.extend([c + v * s - u * 400.0, c + v * s + u * 400.0]);
            }
            out.push(("section", lines));
        }
        if look.shows("volumes") {
            out.push(("volumes", self.volume_lines()));
        }
        out
    }

    /// The lines inside the pieces, or the guides among them, where they lie on the cloth.
    fn inner_lines(&mut self, guides: bool) -> Vec<Vec3> {
        let Some(cloth) = &self.cloth else { return Vec::new() };
        let made_of = (self.revision, cloth.triangles.len());
        if self.seeing.lines.as_ref().is_none_or(|l| (l.0, l.1) != made_of) {
            let mut found = Vec::new();
            // The cloth is cut in the size that is worn.
            for p in &self.doc.as_worn().patterns {
                let step = p.particle_distance.unwrap_or(self.doc.sim.particle_distance);
                for line in &p.inner {
                    for edge in (0..line.edge_count()).map(|i| line.edge_polyline(i)) {
                        let parts = (cc_core::geom::polyline_length(&edge) / step).ceil().clamp(1.0, 500.0);
                        let spots: Vec<Option<Spot>> = (0..=parts as usize)
                            .map(|k| cc_core::geom::point_at(&edge, k as f32 / parts))
                            .map(|q| measures::cloth_spot(cloth, p.id, q).map(|s| s.0))
                            .collect();
                        found.extend(
                            spots.windows(2).filter_map(|w| Some((p.id, line.guide, [w[0]?, w[1]?]))),
                        );
                    }
                }
            }
            self.seeing.lines = Some((made_of.0, made_of.1, found));
        }
        let Some((_, _, lines)) = &self.seeing.lines else { return Vec::new() };
        if lines.is_empty() {
            return Vec::new();
        }
        let (pos, normals) = (cloth.positions_mm(), cloth.normals());
        let at = |s: &Spot| {
            let corners = cloth.triangles[s.triangle as usize];
            (0..3).fold(Vec3::ZERO, |p, c| {
                let i = corners[c] as usize;
                p + (pos[i] + normals[i] * 0.8) * s.weights[c]
            })
        };
        let shown = lines.iter().filter(|l| l.1 == guides && self.seeing.look.shows_piece(l.0));
        shown.flat_map(|(_, _, ends)| [at(&ends[0]), at(&ends[1])]).collect()
    }

    /// Lets the cloth settle where it hangs with fine steps, for the maps.
    fn settle(&mut self, a: &Args<'_>) -> CommandResult {
        let frames = a.integer("frames", 1, 600)?.unwrap_or(90) as u32;
        if self.cloth.as_ref().is_none_or(|c| c.time == 0.0) {
            return Err(CommandError::refused("there is no draped cloth to settle; drape the garment first"));
        }
        let usual = self.doc.sim.substeps;
        self.doc.sim.substeps = usual.max(FINE);
        let done = self.step(frames);
        self.doc.sim.substeps = usual;
        done?;
        self.seeing.settled = self.cloth.as_ref().map(|c| c.time);
        Ok(self.cloth_json())
    }

    /// Whether the cloth is settled finely enough for its strain to be its own and not the solver's.
    fn is_fair(&self) -> bool {
        let time = self.cloth.as_ref().map(|c| c.time);
        self.doc.sim.solver == Solver::Repackshot
            || self.doc.sim.substeps >= FINE
            || (time.is_some() && time == self.seeing.settled)
    }

    /// What the colours of the map mean, and how much of the garment is where.
    fn read_map(&mut self) -> CommandResult {
        if self.seeing.look.map.kind == 0 {
            return Err(CommandError::refused("no map is shown; choose one with view.map"));
        }
        let maps = self.maps()?;
        let cloth = self.cloth.as_ref().expect("the maps were just read from it");
        let map = &self.seeing.look.map;
        let kind = MAPS[map.kind];
        let fallback = Fabric::new(0, "");
        let (mut values, mut total, mut classes) = (Vec::new(), 0.0f32, [0.0f32; 4]);
        for piece in &cloth.pieces {
            let fabric = self.doc.fabric(piece.fabric).unwrap_or(&fallback);
            let limits = self.limits(fabric);
            for i in piece.first_point as usize..(piece.first_point + piece.point_count) as usize {
                values.push((self.map_value(&maps, i, fabric, limits).0, maps.area[i]));
                classes[self.fit_class(&maps, i, limits)] += maps.area[i];
                total += maps.area[i];
            }
        }
        let total = total.max(1e-6);
        let mean = values.iter().map(|v| v.0 * v.1).sum::<f32>() / total;
        values.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (low, high) = (values.first().map_or(0.0, |v| v.0), values.last().map_or(0.0, |v| v.0));
        let hex = |c| Json::str(cc_core::project::color_to_hex(c));
        let steps: Vec<Json> = if kind == "fit" {
            (0..4)
                .map(|k| {
                    Json::obj()
                        .with("color", hex(map.fit_color(k)))
                        .with("class", Json::str(["loose", "tight", "very-tight", "unwearable"][k]))
                        .with("share", Json::f32(100.0 * classes[k] / total))
                })
                .collect()
        } else {
            scale(map)
                .into_iter()
                .map(|(value, color)| Json::obj().with("color", hex(color)).with("value", Json::f32(value)))
                .collect()
        };
        Ok(Json::obj()
            .with("map", Json::str(kind))
            .with("unit", Json::str(unit(map)))
            .with("steps", Json::Arr(steps))
            .with("fair", (self.is_fair() || kind == "distance").into())
            .with("least", Json::f32(low))
            .with("mean", Json::f32(mean))
            .with("most", Json::f32(high)))
    }

    /// Everything the maps say about the cloth under a ray.
    fn map_at(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = ray(a)?;
        let maps = self.maps()?;
        let Some((point, hit, piece)) = self.pick_shown(origin, direction) else {
            return Ok(Json::obj().with("hit", false.into()));
        };
        let cloth = self.cloth.as_ref().expect("it was just picked");
        let (i, fallback) = (point as usize, Fabric::new(0, ""));
        let fabric = self.doc.fabric(cloth.pieces[piece].fabric).unwrap_or(&fallback);
        let (limits, s) = (self.limits(fabric), maps.strain[i]);
        let force = s.force(limits);
        let dominant = (0..3).max_by(|&x, &y| force[x].total_cmp(&force[y])).unwrap_or(0);
        let kpa = maps.tension[i] * (1.0 / fabric.thickness.max(0.05));
        Ok(super::pick_json(point, cloth.flat[i], hit, cloth.pieces[piece].pattern)
            .with("direction", Json::str(look::DIRECTIONS[dominant + 1]))
            .with("stretch", Json::f32(100.0 * [s.weft, s.warp, s.bias][dominant]))
            .with("force", Json::f32(100.0 * force[dominant]))
            .with("weft", Json::f32(100.0 * s.weft))
            .with("warp", Json::f32(100.0 * s.warp))
            .with("bias", Json::f32(100.0 * s.bias))
            .with("stress", Json::f32(kpa.x.max(kpa.y)))
            .with("tension", Json::f32(maps.tension[i].x.max(maps.tension[i].y)))
            .with("pressure", Json::f32(maps.pressure[i]))
            .with("distance", Json::f32(maps.distance[i])))
    }

    /// The cloth a ray meets first, among the pieces that are shown.
    pub(super) fn pick_shown(&self, origin: Vec3, direction: Vec3) -> Option<(u32, Vec3, usize)> {
        let look = &self.seeing.look;
        self.cloth.as_ref()?.pick_among(origin, direction, |p| look.shows_piece(p.pattern))
    }

    /// The box round what is in the room: some pieces, or everything that is shown.
    fn room_box(&mut self, patterns: &[Id], props: &[Id]) -> Option<(Vec3, Vec3)> {
        let _ = self.ensure_cloth();
        let all = patterns.is_empty() && props.is_empty();
        let look = &self.seeing.look;
        let mut points: Vec<Vec3> = Vec::new();
        if let Some(cloth) = &self.cloth {
            let pos = cloth.positions_mm();
            for p in &cloth.pieces {
                if patterns.contains(&p.pattern) || (all && look.shows_piece(p.pattern)) {
                    let first = p.first_point as usize;
                    points.extend(&pos[first..first + p.point_count as usize]);
                }
            }
        }
        if props.is_empty() && !all {
            // Only pieces were asked for.
        } else if look.shows("objects") || !all {
            for (id, _, surface) in self.prop_surfaces() {
                if all || props.contains(&id) {
                    points.extend(surface.positions);
                }
            }
        }
        if all && self.body_shown() {
            let (lo, hi) = self.ensure_shape().mesh.bounds();
            points.extend([lo, hi]);
        }
        points.retain(|p| p.is_finite());
        let first = *points.first()?;
        Some(points.iter().fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p))))
    }

    /// Whether the mannequin is drawn.
    pub fn body_shown(&self) -> bool {
        let look = &self.seeing.look;
        self.doc.avatar.visible && look.shows("mannequin") && look.alone.is_none()
    }

    fn known(&self, ids: &[Id]) -> Result<(), CommandError> {
        ids.iter().try_for_each(|&id| self.pattern(id).map(|_| ()))
    }

    pub(super) fn query_seeing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "view.settings" => Ok(Json::obj()
                .with("text", Json::str(self.seeing.look.to_json().to_pretty()))
                .with("extension", Json::str("lview"))),
            "map.read" => self.read_map(),
            "map.at" => self.map_at(a),
            "room.pick" => self.room_pick(a),
            _ => {
                return self
                    .query_tape(id, a)
                    .or_else(|| self.query_arrange(id, a))
                    .or_else(|| self.query_pictures(id, a))
            }
        })
    }

    pub(super) fn edit_seeing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        self.edit_arrange(id, a)
    }

    pub(super) fn session_seeing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "view.style" => self.view_style(a),
            "view.show" => (|| {
                for (k, what) in look::SHOWN.iter().enumerate() {
                    if let Some(on) = a.flag(what)? {
                        self.seeing.look.shown[k] = on;
                    }
                }
                Ok(Json::obj())
            })(),
            "view.map" => self.view_map(a),
            "map.settle" => self.settle(a),
            "view.map-color" => self.view_map_color(a),
            "view.stretch-limit" => self.stretch_limit(a),
            "view.background" => self.view_background(a),
            "view.light" => (|| {
                let strength = a.number("strength", 0.0, 4.0)?;
                if let Some(k) = word(a, "preset", crate::render::Lights::KEYS)? {
                    self.seeing.look.light = k;
                }
                self.seeing.look.strength = strength.unwrap_or(self.seeing.look.strength);
                Ok(Json::obj())
            })(),
            "view.section" => self.view_section(a),
            "view.hide" => (|| {
                let ids = a.ids("patterns", 2000)?;
                self.known(&ids)?;
                let hidden = &mut self.seeing.look.hidden;
                hidden.extend(ids);
                hidden.sort_unstable();
                hidden.dedup();
                Ok(Json::obj())
            })(),
            "view.hide-all" => {
                self.seeing.look.hidden = self.doc.patterns.iter().map(|p| p.id).collect();
                Ok(Json::obj())
            }
            "view.reveal" => (|| {
                let ids = a.ids("patterns", 2000)?;
                self.known(&ids)?;
                self.seeing.look.hidden.retain(|h| !ids.is_empty() && !ids.contains(h));
                Ok(Json::obj())
            })(),
            "view.isolate" => (|| {
                let ids = a.ids("patterns", 2000)?;
                self.known(&ids)?;
                let look = &mut self.seeing.look;
                look.alone = if look.alone.is_some() { None } else { Some(ids) };
                Ok(Json::obj().with("on", look.alone.is_some().into()))
            })(),
            "view.camera" => self.view_camera(a),
            "view.turn-to" => (|| {
                let c = &mut self.seeing.look.camera;
                // Turns round the point that is looked at, as far from it as before.
                (c.yaw, c.pitch) = match a.choice("axis")? {
                    Some("x") => (90.0, 0.0),
                    Some("-x") => (-90.0, 0.0),
                    Some("y") => (0.0, 90.0),
                    Some("-y") => (0.0, -90.0),
                    Some("-z") => (180.0, 0.0),
                    _ => (0.0, 0.0),
                };
                Ok(look::camera_json(c))
            })(),
            "view.from" => a.choice("side").map(|side| {
                // By the mannequin's own sides: the camera goes round with it when it is turned.
                let turned = self.doc.avatar.figure.pose.turns[0][2];
                let c = &mut self.seeing.look.camera;
                let (yaw, pitch) = match side {
                    Some("back") => (180.0, 4.0),
                    Some("left") => (90.0, 4.0),
                    Some("right") => (-90.0, 4.0),
                    Some("three-quarter-left") => (32.0, 8.0),
                    Some("three-quarter-right") => (-32.0, 8.0),
                    Some("top") => (0.0, 90.0),
                    Some("bottom") => (0.0, -90.0),
                    _ => (0.0, 4.0),
                };
                (c.yaw, c.pitch) = ((yaw + turned).rem_euclid(360.0), pitch);
                look::camera_json(c)
            }),
            "view.zoom" => a.need_number("by", 0.1, 10.0).map(|by| {
                let c = &mut self.seeing.look.camera;
                c.distance = (c.distance / by).clamp(look::DISTANCE.0, look::DISTANCE.1);
                look::camera_json(c)
            }),
            "view.reset-camera" => {
                self.seeing.look.camera = Camera::default();
                Ok(look::camera_json(&self.seeing.look.camera))
            }
            "view.frame" | "view.focus" => self.view_frame(id == "view.focus", a),
            "view.save" | "view.set-focus" | "view.recall" | "view.overwrite" | "view.rename"
            | "view.delete" | "view.delete-all" => self.saved_view(id, a),
            "view.load-settings" => (|| {
                let json = Json::parse(a.text("text")?.unwrap_or(""))
                    .map_err(|e| CommandError::refused(format!("the settings are not JSON: {e}")))?;
                self.seeing.look.read(&json).map_err(CommandError::refused)?;
                Ok(Json::obj().with("views", self.seeing.look.views.len().into()))
            })(),
            _ => {
                return self
                    .session_tape(id, a)
                    .or_else(|| self.session_arrange(id, a))
                    .or_else(|| self.session_preferences(id, a))
            }
        })
    }

    fn view_style(&mut self, a: &Args<'_>) -> CommandResult {
        let (garment, mannequin) =
            (word(a, "garment", look::GARMENT)?, word(a, "mannequin", look::MANNEQUIN)?);
        let faces = word(a, "faces", look::FACES)?;
        let l = &mut self.seeing.look;
        (l.garment, l.mannequin) = (garment.unwrap_or(l.garment), mannequin.unwrap_or(l.mannequin));
        l.faces = faces.unwrap_or(l.faces);
        Ok(Json::obj())
    }

    fn view_map(&mut self, a: &Args<'_>) -> CommandResult {
        let mut map = self.seeing.look.map.clone();
        map.kind = word(a, "map", look::MAPS)?.unwrap_or(map.kind);
        map.scale = word(a, "scale", look::SCALES)?.unwrap_or(map.scale);
        map.direction = word(a, "direction", look::DIRECTIONS)?.unwrap_or(map.direction);
        map.graph = word(a, "graph", look::GRAPHS)?.unwrap_or(map.graph);
        if let Some(palette) = word(a, "palette", look::PALETTES)? {
            map.palette = palette;
            map.colors = look::palette(palette);
        }
        let (lo, hi) = look::TOP_LIMITS[map.kind];
        if a.has("max") {
            if lo == hi {
                return Err(CommandError::refused("this map has no scale to set"));
            }
            map.max[map.kind] = a.number("max", lo, hi)?;
        }
        self.seeing.look.map = map;
        Ok(Json::obj())
    }

    fn view_map_color(&mut self, a: &Args<'_>) -> CommandResult {
        let step = a.integer("step", 1, STEPS as i64)?;
        let map = &mut self.seeing.look.map;
        match (step, a.text("color")?) {
            (Some(step), Some(hex)) => {
                map.colors[step as usize - 1] = color_from_hex(hex)
                    .ok_or_else(|| CommandError::bad("the colour must be like #a1b2c3"))?;
            }
            (None, None) => map.colors = look::palette(map.palette),
            _ => return Err(CommandError::bad("give a step and its colour, or neither to go back")),
        }
        Ok(Json::obj())
    }

    fn stretch_limit(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("fabric")?;
        let limit = a.number("stretch", 0.5, 400.0)?;
        self.doc.fabric(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
        let limits = &mut self.seeing.look.limits;
        limits.retain(|l| l.0 != id);
        limits.extend(limit.map(|l| (id, l / 100.0)));
        let fabric = self.doc.fabric(id).expect("it was just found");
        Ok(Json::obj().with("stretch", Json::f32(100.0 * self.limit(fabric).0.unwrap_or(1.0))))
    }

    fn view_background(&mut self, a: &Args<'_>) -> CommandResult {
        let color = |name| match a.text(name) {
            Ok(Some(hex)) => color_from_hex(hex)
                .map(Some)
                .ok_or_else(|| CommandError::bad(format!("'{name}' must be a colour such as #a1b2c3"))),
            Ok(None) => Ok(None),
            Err(e) => Err(e),
        };
        let (top, bottom) = (color("top")?, color("bottom")?);
        self.seeing.look.background = match (top, bottom) {
            (None, None) => None,
            (Some(c), None) | (None, Some(c)) => Some((c, c)),
            (Some(t), Some(b)) => Some((t, b)),
        };
        Ok(Json::obj())
    }

    fn view_section(&mut self, a: &Args<'_>) -> CommandResult {
        let mut s = self.seeing.look.section;
        s.on = a.flag("on")?.unwrap_or(s.on);
        s.frame = a.flag("frame")?.unwrap_or(s.frame);
        for (name, into, limit) in [
            ("x", &mut s.at.x, look::ROOM),
            ("y", &mut s.at.y, look::ROOM),
            ("z", &mut s.at.z, look::ROOM),
            ("turn_x", &mut s.turn.x, 3600.0),
            ("turn_y", &mut s.turn.y, 3600.0),
            ("turn_z", &mut s.turn.z, 3600.0),
        ] {
            *into = a.number(name, -limit, limit)?.unwrap_or(*into);
        }
        self.seeing.look.section = s;
        Ok(Json::obj())
    }

    fn view_camera(&mut self, a: &Args<'_>) -> CommandResult {
        let mut c = self.seeing.look.camera;
        for (name, into, (lo, hi)) in [
            ("x", &mut c.target.x, (-look::ROOM, look::ROOM)),
            ("y", &mut c.target.y, (-look::ROOM, look::ROOM)),
            ("z", &mut c.target.z, (-look::ROOM, look::ROOM)),
            ("yaw", &mut c.yaw, (-36_000.0, 36_000.0)),
            ("pitch", &mut c.pitch, (-90.0, 90.0)),
            ("distance", &mut c.distance, look::DISTANCE),
            ("fov", &mut c.fov, look::FOV),
        ] {
            *into = a.number(name, lo, hi)?.unwrap_or(*into);
        }
        c.parallel = a.flag("parallel")?.unwrap_or(c.parallel);
        self.seeing.look.camera = c;
        Ok(look::camera_json(&c))
    }

    /// Fits some things, or everything, in the view; `focus` only turns round them from now on.
    fn view_frame(&mut self, focus: bool, a: &Args<'_>) -> CommandResult {
        let (patterns, props) = (a.ids("patterns", 2000)?, a.ids("objects", 2000)?);
        self.known(&patterns)?;
        if let Some(&p) = props.iter().find(|&&p| self.doc.prop(p).is_none()) {
            return Err(CommandError::not_found("object", p));
        }
        let aspect = if focus { 1.0 } else { a.number("aspect", 0.05, 20.0)?.unwrap_or(0.75) };
        // With nothing in the room, the middle of its floor.
        let (lo, hi) =
            self.room_box(&patterns, &props).unwrap_or((v3(-1000.0, 0.0, -1000.0), v3(1000.0, 0.0, 1000.0)));
        let c = &mut self.seeing.look.camera;
        *c = if focus { Camera { target: (lo + hi) * 0.5, ..*c } } else { c.framed(lo, hi, aspect) };
        Ok(look::camera_json(c))
    }

    fn saved_view(&mut self, id: &str, a: &Args<'_>) -> CommandResult {
        let studio = &self.doc.stage.studio;
        let focus = studio.blur.then_some(studio.focus);
        let look = &mut self.seeing.look;
        if id == "view.delete-all" {
            look.views.clear();
            return Ok(Json::obj());
        }
        if id == "view.save" {
            let display = a.flag("display")?.unwrap_or(false).then(|| look.display_json());
            let next = look.views.len() + 1;
            let name = match a.text("name")?.filter(|n| !n.trim().is_empty()) {
                Some(name) => name.to_string(),
                None => format!("{} {next}", self.language.pick("View", "Vista")),
            };
            let camera = look.camera;
            let made = look.add_view(&name, camera, display).map_err(CommandError::refused)?;
            if let Some(v) = look.views.last_mut() {
                v.focus = focus;
            }
            return Ok(Json::obj().with("view", made.into()));
        }
        let wanted = a.need_id("view")?;
        let k = look.views.iter().position(|v| v.id == wanted);
        let k = k.ok_or_else(|| CommandError::not_found("saved view", wanted))?;
        match id {
            "view.recall" => {
                let saved = look.views[k].clone();
                look.camera = saved.camera;
                if let Some(d) = &saved.display {
                    look.read_display(d).map_err(CommandError::refused)?;
                }
                return Ok(look::camera_json(&look.camera));
            }
            "view.overwrite" => {
                let display = look.views[k].display.is_some().then(|| look.display_json());
                (look.views[k].camera, look.views[k].display) = (look.camera, display);
                look.views[k].focus = focus.or(look.views[k].focus);
            }
            "view.set-focus" => look.views[k].focus = a.number("focus", 10.0, 100_000.0)?,
            "view.rename" => {
                look.views[k].name = cc_core::project::clean_name(a.text("name")?.unwrap_or(""));
            }
            _ => {
                look.views.remove(k);
            }
        }
        Ok(Json::obj())
    }
}

/// The place of a word among those its argument may be.
fn word(a: &Args<'_>, name: &str, words: &[&str]) -> Result<Option<usize>, CommandError> {
    Ok(a.choice(name)?.and_then(|w| words.iter().position(|x| *x == w)))
}

/// The values at the ends and steps of a map's scale, with their colours, from the top down.
pub(super) fn scale(map: &Map) -> Vec<(f32, [f32; 3])> {
    let top = if map.kind == 1 && map.scale == 1 { 100.0 } else { map.top() };
    let bottom = if map.kind == 1 && map.scale == 0 { 100.0 } else { 0.0 };
    (0..STEPS)
        .rev()
        .map(|k| {
            let share = k as f32 / (STEPS - 1) as f32;
            let from = if MAPS[map.kind] == "distance" { 1.0 - share } else { share };
            (bottom + (top - bottom) * from, map.colors[k])
        })
        .collect()
}

pub(super) fn unit(map: &Map) -> &'static str {
    match MAPS[map.kind] {
        "strain" => "%",
        "stress" | "pressure" => "kPa",
        "distance" => "mm",
        _ => "",
    }
}

/// Adds a piece with its thickness: its outside, its inside and the rim that joins them. A doubled
/// piece's rim is two: each face's edge turns in to a groove on the mid-plane, half the cloth deep,
/// so the edge reads as two layers joined face to face rather than one thick cloth.
fn thicken(
    d: &mut Dressed,
    triangles: &[[u32; 3]],
    first: u32,
    count: u32,
    half: f32,
    faces: usize,
    doubled: bool,
) {
    let (inner, colored) = (d.positions.len() as u32, !d.colors.is_empty());
    let middle: Vec<Vec3> = d.positions[first as usize..(first + count) as usize].to_vec();
    for i in first as usize..(first + count) as usize {
        let (p, n) = (d.positions[i], d.normals[i]);
        d.positions[i] = p + n * half;
        d.positions.push(p - n * half);
        d.normals.push(-n);
        d.flat.push(d.flat[i]);
        if colored {
            d.colors.push(d.colors[i]);
        }
    }
    let within = |i: u32| i - first + inner;
    if faces != 2 {
        d.triangles.extend_from_slice(triangles);
    }
    if faces != 1 {
        d.triangles.extend(triangles.iter().map(|t| [within(t[0]), within(t[2]), within(t[1])]));
    }
    // A side that only one triangle has is the edge of the piece; the third corner of that
    // triangle says which way is into the piece.
    let mut sides: Vec<(u32, u32, u32, u32, u32)> = triangles
        .iter()
        .flat_map(|t| (0..3).map(move |c| (t[c], t[(c + 1) % 3], t[(c + 2) % 3])))
        .map(|(a, b, far)| (a.min(b), a.max(b), a, b, far))
        .collect();
    sides.sort_unstable();
    let edge: Vec<(u32, u32, u32)> = sides
        .iter()
        .enumerate()
        .filter(|&(k, s)| {
            let same = |o: Option<&(u32, u32, u32, u32, u32)>| o.is_some_and(|o| (o.0, o.1) == (s.0, s.1));
            !(same(k.checked_sub(1).and_then(|k| sides.get(k))) || same(sides.get(k + 1)))
        })
        .map(|(_, s)| (s.2, s.3, s.4))
        .collect();
    if !doubled {
        for &(a, b, _) in &edge {
            d.triangles.extend([[a, within(a), within(b)], [a, within(b), b]]);
        }
        return;
    }
    // Which way is into the piece at each point of its edge, across the edge and along the cloth.
    let mid = |i: u32| middle[(i - first) as usize];
    let mut inward = vec![Vec3::ZERO; count as usize];
    for &(a, b, far) in &edge {
        let along = mid(b) - mid(a);
        let n = (d.normals[a as usize] + d.normals[b as usize]).normalized();
        let to = mid(far) - mid(a);
        let across = to - along * (to.dot(along) / along.length_sq().max(1e-12)) - n * to.dot(n);
        for i in [a, b] {
            inward[(i - first) as usize] += across.normalized();
        }
    }
    // The bottom of the groove: one point for each point of the piece, on its mid-plane.
    let groove = d.positions.len() as u32;
    for (k, i) in (first..first + count).enumerate() {
        let into = inward[k].normalized();
        d.positions.push(middle[k] + into * half);
        d.normals.push(-into);
        d.flat.push(d.flat[i as usize]);
        if colored {
            let c = d.colors[i as usize];
            d.colors.push(c);
        }
    }
    let g = |i: u32| groove + i - first;
    for &(a, b, _) in &edge {
        d.triangles.extend([
            [a, g(a), g(b)],
            [a, g(b), b],
            [g(a), within(a), within(b)],
            [g(a), within(b), g(b)],
        ]);
    }
}

/// A point of the floor's grid: a line every 100 mm, two metres across.
fn grid_lines() -> Vec<Vec3> {
    (-10..=10)
        .flat_map(|i| {
            let s = i as f32 * 100.0;
            [v3(s, 0.0, -1000.0), v3(s, 0.0, 1000.0), v3(-1000.0, 0.0, s), v3(1000.0, 0.0, s)]
        })
        .collect()
}

fn vec3_json(p: Vec3) -> Json {
    Json::Arr(vec![Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)])
}

#[cfg(test)]
mod tests;
