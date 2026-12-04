//! Trims as real geometry on the hanging cloth: buttons, buttonholes, stitches, piping, binding and
//! zippers.
//!
//! A `Plan` is made once for a mesh and what is on it: which solids, and at which places of the cloth.
//! `Plan::parts` then builds what is seen from where the cloth is now, so that following it costs no
//! searching.

pub(crate) mod flat;
pub(crate) mod shapes;
pub(crate) mod skin;

use cc_core::doc::{Document, Id, Pattern};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Frame, Vec2, Vec3};
use cc_core::trims::{
    style_item, Cover, Face, Fastener, HoleShape, Part, StitchKind, StitchStyle, StyleKind, Teeth, Topstitch,
    Trims, Zipper,
};
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface;
use shapes::Solid;
use skin::{Anchor, Now, Skin, Spot};
use std::sync::Arc;

/// Threads a garment's stitches and buttonholes are drawn with, at most: past it the rest of the
/// stitching is left out of the fitting room, so that it stays quick.
const MAX_THREADS: usize = 60_000;

/// One thing to draw: what it belongs to, its colour and its shape, in the room.
pub struct TrimPart {
    pub kind: &'static str,
    pub id: Id,
    pub color: [f32; 3],
    /// 0 is chalk, 1 is polished.
    pub shine: f32,
    /// What a colourway calls the thing whose colour this is (a style, or the fabric of a piping or a
    /// binding; 0 for none), and which of its colours: 0, or 1 and 2 for a `StyleItem`'s others.
    pub look: (Id, u8),
    pub surface: Surface,
}

/// A thread on the cloth: the places it passes, and how it goes.
struct Thread {
    places: Vec<Anchor>,
    radius: f32,
    /// How far above the cloth, and on which side of it: 1 outside, -1 inside.
    lift: f32,
    side: f32,
    /// Whether its ends go down into the cloth.
    dips: bool,
}

struct Threads {
    kind: &'static str,
    id: Id,
    look: (Id, u8),
    color: [f32; 3],
    list: Vec<Thread>,
}

struct Placed {
    kind: &'static str,
    id: Id,
    place: Anchor,
    angle: f32,
    back: bool,
    lift: f32,
    item: Id,
    bodies: Vec<([f32; 3], f32, Arc<Solid>)>,
}

/// A place at an edge and the way into the piece from it.
type Station = (Anchor, Vec2);

struct Tube {
    id: Id,
    look: (Id, u8),
    color: [f32; 3],
    stations: Vec<Station>,
    radius: f32,
    closed: bool,
    capped: bool,
}

struct Strip {
    kind: &'static str,
    id: Id,
    look: (Id, u8),
    color: [f32; 3],
    /// Rows along the strip, one line of places each: the place, how far to the side along the second
    /// value, and how far above the cloth.
    rows: Vec<Vec<(Anchor, Vec2, f32)>>,
}

/// Half a zipper: places evenly along its edge, from the end it closes from, two to each tooth, each
/// with the way out of the piece and the way it closes.
struct Half {
    places: Vec<(Anchor, Vec2, Vec2)>,
}

struct Zip {
    id: Id,
    item: Id,
    style: cc_core::trims::ZipStyle,
    halves: [Half; 2],
    closed: f32,
    other_side: bool,
    /// Slider, puller and stoppers not shown.
    hide: [bool; 3],
}

/// What is on a garment, ready to follow its cloth.
pub struct Plan {
    /// What it was made for: it lasts while these are the same.
    trims: Trims,
    flat: Vec<Vec2>,
    triangles: Vec<[u32; 3]>,
    shapes: Vec<(Id, Vec<cc_core::doc::Point>, Vec<cc_core::doc::Inner>)>,
    colors: Vec<(Id, [f32; 3], f32)>,
    placed: Vec<Placed>,
    threads: Vec<Threads>,
    /// Whether the stitching is in it: most of the work, and not wanted while things move.
    stitched: bool,
    tubes: Vec<Tube>,
    strips: Vec<Strip>,
    zips: Vec<Zip>,
}

fn shapes_of(
    doc: &Document,
) -> impl Iterator<Item = (Id, &Vec<cc_core::doc::Point>, &Vec<cc_core::doc::Inner>)> {
    doc.patterns.iter().map(|p| (p.id, &p.points, &p.inner))
}

fn colors_of(doc: &Document) -> impl Iterator<Item = (Id, [f32; 3], f32)> + '_ {
    doc.fabrics.iter().map(|f| (f.id, f.color, f.thickness))
}

/// Whether there is anything to draw.
pub fn any(doc: &Document) -> bool {
    let t = &doc.trims;
    !(t.fasteners.is_empty()
        && t.stitches.is_empty()
        && t.pipings.is_empty()
        && t.bindings.is_empty()
        && t.zippers.is_empty()
        && t.puckers.is_empty()
        && t.volumes.is_empty())
}

impl Plan {
    /// `threads` is whether the stitching is wanted too.
    pub fn fits(&self, doc: &Document, cloth: &Cloth, threads: bool) -> bool {
        (self.stitched || !threads)
            && self.trims == doc.trims
            && self.flat == cloth.flat
            && self.triangles == cloth.triangles
            && self.colors.iter().copied().eq(colors_of(doc))
            && self.shapes.iter().map(|s| (s.0, &s.1, &s.2)).eq(shapes_of(doc))
    }

    pub fn new(doc: &Document, cloth: &Cloth, stitched: bool) -> Plan {
        let mut plan = Plan {
            trims: doc.trims.clone(),
            flat: cloth.flat.clone(),
            triangles: cloth.triangles.clone(),
            shapes: shapes_of(doc).map(|(id, p, l)| (id, p.clone(), l.clone())).collect(),
            colors: colors_of(doc).collect(),
            placed: Vec::new(),
            threads: Vec::new(),
            stitched,
            tubes: Vec::new(),
            strips: Vec::new(),
            zips: Vec::new(),
        };
        if !any(doc) {
            return plan;
        }
        let work = Work { doc, skin: Skin::new(cloth) };
        let t = &doc.trims;
        // Binding and piping that are cloth are drawn with it.
        let strips = cloth.strip_ids();
        if !t.hide_buttons {
            for f in &t.fasteners {
                if f.part == Part::Hole {
                    plan.hole(&work, f);
                } else {
                    plan.fastener(&work, f);
                }
            }
        }
        for s in t.stitches.iter().filter(|_| stitched) {
            let Some(p) = doc.pattern(s.run.pattern) else { continue };
            let style = t.stitch_style(s.style);
            let rows = flat::stitch_rows(p, s, style);
            plan.stitch(&work, "topstitch", s.id, p, &rows, style, s.lift);
        }
        if !t.hide_piping {
            for x in t.pipings.iter().filter(|x| !x.hidden && !strips.contains(&x.id)) {
                let Some(p) = doc.pattern(x.run.pattern) else { continue };
                let closed = x.run.closed(p);
                let stations = work.edge(p, &x.run.line(p), x.fineness, closed);
                let color = work.cloth_color(x.fabric);
                let radius = x.width * 0.5;
                plan.tubes.push(Tube {
                    id: x.id,
                    look: (x.fabric, 0),
                    color,
                    stations,
                    radius,
                    closed,
                    capped: x.capped,
                });
            }
        }
        for b in t.bindings.iter().filter(|b| !strips.contains(&b.id)) {
            plan.binding(&work, b);
        }
        for z in &t.zippers {
            plan.zipper(&work, z);
        }
        for x in t.puckers.iter().filter(|_| !t.hide_puckers) {
            plan.pucker(&work, x);
        }
        plan
    }

    // ---- making it ----------------------------------------------------------------------------

    fn fastener(&mut self, work: &Work<'_>, f: &Fastener) {
        let t = &work.doc.trims;
        // A fastened button is seen through its buttonhole, on the outside of that piece.
        let host = f.to.and_then(|to| t.fastener(to)).filter(|to| f.active && to.active);
        let over = host.filter(|_| f.part == Part::Button);
        let (pattern, at) = match over {
            Some(hole) => (hole.pattern, t.hold_point(hole)),
            None => (f.pattern, f.at),
        };
        let Some(place) = work.skin.find(pattern, at) else { return };
        let half = work.thickness(pattern) * 0.5;
        let back = over.map_or(f.back, |hole| hole.back);
        let (lift, bodies) = match f.part {
            Part::Button => {
                let s = t.button_style(f.style);
                let shape = shapes::button(s, f.lift.max(0.0));
                let thread = s.thread_color.map_or((s.color, s.shine), |c| (c, 0.1));
                let mut bodies = vec![(s.color, s.shine, Arc::new(shape.body))];
                if !shape.thread.triangles.is_empty() {
                    bodies.push((thread.0, thread.1, Arc::new(shape.thread)));
                }
                (half + 0.2 + f.lift.max(0.0), bodies)
            }
            _ => {
                let s = t.snap_style(f.style);
                let solid = shapes::snap(s, f.part == Part::Stud, f.lift + half);
                // Pressed together, the stud is in the socket's well.
                (0.0, vec![(s.color, 0.85, Arc::new(solid))])
            }
        };
        let kind = if f.part == Part::Button { "button" } else { "snap" };
        self.placed.push(Placed {
            kind,
            id: f.id,
            place,
            angle: f.angle,
            back,
            lift,
            item: style_item(f.part.style_kind(), f.style),
            bodies,
        });
    }

    fn hole(&mut self, work: &Work<'_>, f: &Fastener) {
        let s = work.doc.trims.hole_style(f.style);
        let half = s.size * 0.5;
        let turn = f.angle.to_radians();
        let place = |x: f32, y: f32| work.skin.find(f.pattern, f.at + v2(x, y).rotated(turn));
        let lift = f.lift.max(0.0) + work.thickness(f.pattern) * 0.5;
        let side = if f.back { -1.0 } else { 1.0 };
        const RADIUS: f32 = 0.28;
        let mut list = Vec::new();
        let mut bar = |a: (f32, f32), b: (f32, f32)| {
            if let (Some(a), Some(b)) = (place(a.0, a.1), place(b.0, b.1)) {
                list.push(Thread { places: vec![a, b], radius: RADIUS, lift, side, dips: true });
            }
        };
        let edge = 0.3;
        let pitch = RADIUS * 1.9;
        // The eye of a keyhole takes the place of the end towards the edge: its right one.
        let eye = if s.shape == HoleShape::Keyhole { (s.size * 0.1).clamp(1.0, 3.0) } else { 0.0 };
        let right = half - 2.0 * eye;
        let n = ((right + half) / pitch).round().max(1.0) as usize;
        for k in 0..=n {
            let x = -half + (right + half) * k as f32 / n as f32;
            bar((x, edge), (x, s.band));
            bar((x, -edge), (x, -s.band));
        }
        let mut fan = |cx: f32, inner: f32, outer: f32, from: f32, to: f32| {
            let n = ((to - from) * (inner + outer) * 0.5 / pitch).ceil().max(3.0) as usize;
            for k in 0..=n {
                let (y, x) = (from + (to - from) * k as f32 / n as f32).sin_cos();
                bar((cx + x * inner, y * inner), (cx + x * outer, y * outer));
            }
        };
        let quarter = std::f32::consts::FRAC_PI_2;
        match s.shape {
            HoleShape::Rounded => {
                fan(half, edge, s.band, -quarter, quarter);
                fan(-half, edge, s.band, quarter, 3.0 * quarter);
            }
            HoleShape::Keyhole => fan(half - eye, eye, eye + s.band, -2.6, 2.6),
            HoleShape::Straight => {}
        }
        // A bar across an end that is not rounded.
        let mut ends = Vec::new();
        if s.shape != HoleShape::Rounded {
            ends.push(-half);
        }
        if s.shape == HoleShape::Straight {
            ends.push(half);
        }
        for x in ends {
            for k in 1..=3 {
                let x = x + x.signum() * k as f32 * pitch;
                bar((x, -s.band), (x, s.band));
            }
        }
        self.threads.push(Threads {
            kind: "buttonhole",
            id: f.id,
            look: (style_item(StyleKind::Hole, f.style), 0),
            color: s.color,
            list,
        });
        // The slit itself: a dark line.
        let steps = (s.size / 4.0).ceil().max(2.0) as usize;
        let row = |y: f32| -> Vec<(Anchor, Vec2, f32)> {
            (0..=steps)
                .filter_map(|k| {
                    let x = -half + s.size * k as f32 / steps as f32;
                    Some((place(x, y)?, Vec2::ZERO, side * (lift + 0.12)))
                })
                .collect()
        };
        let dark = work.cloth_color(work.doc.pattern(f.pattern).map_or(0, |p| p.fabric)).map(|c| c * 0.2);
        let rows = vec![row(-0.3), row(0.3)];
        self.strips.push(Strip { kind: "buttonhole", id: f.id, look: (0, 0), color: dark, rows });
    }

    /// Stitches along lines of a piece.
    #[allow(clippy::too_many_arguments)]
    fn stitch(
        &mut self,
        work: &Work<'_>,
        kind: &'static str,
        id: Id,
        p: &Pattern,
        rows: &[Vec<Vec2>],
        s: &StitchStyle,
        lift: f32,
    ) {
        let mut used: usize = self.threads.iter().map(|t| t.list.len()).sum();
        let outline = p.outline();
        let mut list = Vec::new();
        let radius = s.thread * 0.5;
        let sides: &[f32] = match s.face {
            Face::Front => &[1.0],
            Face::Back => &[-1.0],
            Face::Both => &[1.0, -1.0],
        };
        let up = work.thickness(p.id) * 0.5 + lift;
        for line in rows {
            for path in stitch_paths(line, s) {
                let middle = path[path.len() / 2];
                let off = if s.offset > 0.0 && path.len() < 8 {
                    !geom::point_in_polygon(middle, &outline)
                        && geom::distance_to_polygon(middle, &outline) > 0.5
                } else {
                    false
                };
                if off || used >= MAX_THREADS {
                    continue;
                }
                let places: Vec<Anchor> = path.iter().filter_map(|&q| work.skin.find(p.id, q)).collect();
                if places.len() < 2 {
                    continue;
                }
                for &side in sides {
                    used += 1;
                    let dips = path.len() < 8;
                    list.push(Thread { places: places.clone(), radius, lift: up, side, dips });
                }
            }
        }
        self.threads.push(Threads {
            kind,
            id,
            look: (style_item(StyleKind::Stitch, s.id), 0),
            color: s.color,
            list,
        });
    }

    fn binding(&mut self, work: &Work<'_>, b: &cc_core::trims::Binding) {
        let Some(p) = work.doc.pattern(b.run.pattern) else { return };
        let closed = b.run.closed(p);
        let stations = flat::stations(&b.run.line(p), b.fineness, closed);
        let up = work.thickness(p.id) * 0.5 + work.thick(b.fabric) * 0.5 + 0.35;
        // Across the strip: how far into the piece, how far out beyond its edge, and how high.
        let mut section: Vec<(f32, f32, f32)> = Vec::new();
        let flat_part = across(b.width);
        let bend = [(0.7, 0.7), (1.0, 0.0), (0.7, -0.7)].map(|(out, high)| (0.0, out * up, high * up));
        if b.cover != Cover::Under {
            section.extend(flat_part.iter().map(|&u| (u, 0.0, up)));
        }
        section.extend(match b.cover {
            Cover::Over => &bend[..2],
            Cover::Under => &bend[1..],
            Cover::Both => &bend[..],
        });
        if b.cover != Cover::Over {
            section.extend(flat_part.iter().rev().map(|&u| (u, 0.0, -up)));
        }
        let rows = section
            .iter()
            .map(|&(u, out, high)| {
                stations
                    .iter()
                    .filter_map(|&(q, d)| Some((work.skin.find(p.id, q + d * u)?, d * -out, high)))
                    .collect()
            })
            .collect();
        let color = work.cloth_color(b.fabric);
        self.strips.push(Strip { kind: "binding", id: b.id, look: (b.fabric, 0), color, rows });
        if let Some(style) = b.stitch.filter(|_| self.stitched) {
            let mut s = work.doc.trims.stitch_style(style).clone();
            (s.offset, s.rows) = ((b.width - 1.5).max(b.width * 0.5), 1);
            s.face = match b.cover {
                Cover::Over => Face::Front,
                Cover::Under => Face::Back,
                Cover::Both => Face::Both,
            };
            let on = Topstitch {
                id: b.id,
                run: b.run,
                style,
                lift: 0.0,
                corner: cc_core::trims::Corner::Square,
                extend: [true; 2],
                other_side: false,
            };
            let rows = flat::stitch_rows(p, &on, &s);
            self.stitch(work, "binding", b.id, p, &rows, &s, up - work.thickness(p.id) * 0.5);
        }
    }

    /// A band of wrinkles beside a line, on the face of the cloth its style says: rows across the band,
    /// each standing off the cloth by as much as the wrinkle is high there. The wrinkles fade towards the
    /// band's two sides, so that it goes into the cloth around it.
    fn pucker(&mut self, work: &Work<'_>, x: &cc_core::trims::Pucker) {
        let Some(p) = work.doc.pattern(x.run.pattern) else { return };
        let style = work.doc.trims.pucker_style(x.style);
        let w = style.width;
        let period = 100.0 / style.density.max(0.1);
        let faces: &[f32] = match style.face {
            Face::Front => &[1.0],
            Face::Back => &[-1.0],
            Face::Both => &[1.0, -1.0],
        };
        let base = work.thickness(p.id) * 0.5 + 0.15 + x.lift;
        let across: Vec<f32> = (0..=8).map(|k| w * (k as f32 / 8.0 - 0.5)).collect();
        // Its middle line: as far from the line followed as the offset says, on the side or sides asked.
        let middle = pucker_near(x, w) + w * 0.5;
        {
            for line in pucker_lines(p, x, middle) {
                let stations = flat::stations(&line, period / 6.0, false);
                let mut along = vec![0.0f32; stations.len()];
                for k in 1..stations.len() {
                    along[k] = along[k - 1] + stations[k].0.distance(stations[k - 1].0);
                }
                for &face in faces {
                    let rows = across
                        .iter()
                        .map(|&u| {
                            // Highest in the middle of the band, nothing at its sides; leaning a little, as
                            // drawn-in cloth does.
                            let fade = (1.0 - (2.0 * u / w).powi(2)).max(0.0);
                            stations
                                .iter()
                                .zip(&along)
                                .filter_map(|(&(q, d), &s)| {
                                    let wave = (std::f32::consts::TAU * (s / period + 0.25 * u / w)).cos();
                                    let high = base + style.intensity * 0.5 * (1.0 + wave) * fade;
                                    Some((work.skin.find(p.id, q + d * u)?, Vec2::ZERO, face * high))
                                })
                                .collect()
                        })
                        .collect();
                    let color = work.cloth_color(p.fabric);
                    self.strips.push(Strip { kind: "puckering", id: x.id, look: (p.fabric, 0), color, rows });
                }
            }
        }
    }

    fn zipper(&mut self, work: &Work<'_>, z: &Zipper) {
        let doc = work.doc;
        let (Some(p), Some(q)) = (doc.pattern(z.a.pattern), doc.pattern(z.b.pattern)) else { return };
        let style = doc.trims.zip_style(z.style).clone();
        let pitch = shapes::tooth_pitch(&style);
        let length = z.a.length(p).min(z.b.length(q));
        let steps = ((length / pitch).floor() as usize).clamp(1, 4_000);
        let edge = |piece: &Pattern, run: &cc_core::trims::Run, back: bool| -> Vec<[Vec2; 3]> {
            let mut line = run.line(piece);
            if back {
                line.reverse();
            }
            let total = geom::polyline_length(&line).max(1e-3);
            (0..=2 * steps)
                .map(|k| {
                    let s = length * k as f32 / (2 * steps) as f32;
                    let s = if z.reverse { length - s } else { s };
                    let (at, along) = cc_core::trims::geom_at(&line, s / total);
                    // Out of the piece: to the right of an outline walked forwards.
                    let out = if back { along.perp() } else { -along.perp() };
                    [at, out, if z.reverse { -along } else { along }]
                })
                .collect()
        };
        let halves = [(p, edge(p, &z.a, false)), (q, edge(q, &z.b, !z.flip))].map(|(piece, flat)| {
            // The tape, sewn under the edge, and what of it shows between the edge and the teeth.
            let under = -(work.thickness(piece.id) * 0.5 + 0.9);
            let every = (4.0 / pitch).ceil() as usize;
            let rows = across(style.tape)
                .into_iter()
                .chain([-style.gauge * 0.28])
                .map(|u| {
                    flat.iter()
                        .step_by(every)
                        .chain(flat.last())
                        .filter_map(|[at, out, _]| {
                            let place = work.skin.find(piece.id, *at - *out * u.max(0.0))?;
                            Some((place, *out * (-u).max(0.0), under))
                        })
                        .collect()
                })
                .collect();
            self.strips.push(Strip {
                kind: "zipper",
                id: z.id,
                look: (style_item(StyleKind::Zip, z.style), 1),
                color: style.tape_color,
                rows,
            });
            let places = flat
                .iter()
                .filter_map(|[at, out, along]| Some((work.skin.find(piece.id, *at)?, *out, *along)));
            Half { places: places.collect() }
        });
        self.zips.push(Zip {
            id: z.id,
            item: style_item(StyleKind::Zip, z.style),
            style,
            halves,
            closed: z.slider,
            other_side: z.other_side,
            hide: z.hide,
        });
    }

    // ---- where it is now ----------------------------------------------------------------------

    /// Everything as it is on the cloth now. Without `threads` the stitching is left out (not
    /// the buttonholes'): what a moving garment can do without.
    pub fn parts(&self, cloth: &Cloth, threads: bool) -> Vec<TrimPart> {
        let now = Now::of(cloth);
        let mut out = Vec::new();
        let mut add = |kind, id, color, shine, look, solid: Solid| {
            if !solid.triangles.is_empty() {
                out.push(TrimPart { kind, id, color, shine, look, surface: solid.surface() });
            }
        };
        for b in &self.placed {
            let frame = shapes::lying(&now.at(&b.place), b.angle, b.back, b.lift);
            for (slot, (color, shine, shape)) in b.bodies.iter().enumerate() {
                let mut solid = Solid::default();
                solid.put(shape, &frame, 1.0);
                add(b.kind, b.id, *color, *shine, (b.item, slot as u8), solid);
            }
        }
        for s in &self.strips {
            add(s.kind, s.id, s.color, 0.1, s.look, strip(s, &now));
        }
        for t in &self.tubes {
            let path: Vec<(Vec3, Vec3, f32)> = t
                .stations
                .iter()
                .map(|(a, inward)| {
                    let spot = now.at(a);
                    (spot.p - spot.toward(*inward) * (t.radius * 0.5), spot.n, t.radius)
                })
                .collect();
            let mut solid = Solid::default();
            solid.tube(&path, 10, t.closed, t.capped);
            add("piping", t.id, t.color, 0.1, t.look, solid);
        }
        for z in &self.zips {
            let (teeth, hardware) = zipped(z, &now);
            add(
                "zipper",
                z.id,
                z.style.color,
                if z.style.teeth == Teeth::Metal { 0.8 } else { 0.4 },
                (z.item, 0),
                teeth,
            );
            add("zipper", z.id, z.style.pull_color, 0.8, (z.item, 2), hardware);
        }
        for group in self.threads.iter().filter(|g| threads || g.kind == "buttonhole") {
            let mut solid = Solid::default();
            for t in &group.list {
                thread(t, &now, &mut solid);
            }
            add(group.kind, group.id, group.color, 0.25, group.look, solid);
        }
        out
    }

    /// Where each fastener is seen, and how wide it is: for finding one under the pointer.
    pub fn fastener_spots(&self, cloth: &Cloth) -> Vec<(Id, Vec3)> {
        let now = Now::of(cloth);
        let holes = self.threads.iter().filter(|t| t.kind == "buttonhole").filter_map(|t| {
            let middle = t.list.first()?.places.first()?;
            Some((t.id, now.at(middle).p))
        });
        self.placed.iter().map(|b| (b.id, now.at(&b.place).p)).chain(holes).collect()
    }
}

/// The document and the cloth a plan is being made for.
struct Work<'a> {
    doc: &'a Document,
    skin: Skin<'a>,
}

impl Work<'_> {
    fn thick(&self, fabric: Id) -> f32 {
        self.doc.fabric(fabric).map_or(0.4, |f| f.thickness)
    }

    fn thickness(&self, pattern: Id) -> f32 {
        self.thick(self.doc.pattern(pattern).map_or(0, |p| p.fabric))
    }

    fn cloth_color(&self, fabric: Id) -> [f32; 3] {
        self.doc.fabric(fabric).map_or([0.8; 3], |f| f.color)
    }

    fn edge(&self, p: &Pattern, line: &[Vec2], every: f32, closed: bool) -> Vec<Station> {
        flat::stations(line, every, closed)
            .into_iter()
            .filter_map(|(q, d)| Some((self.skin.find(p.id, q)?, d)))
            .collect()
    }
}

/// From a distance in from an edge to the edge itself, in steps short enough for a strip that wide to
/// lie on folded cloth.
fn across(width: f32) -> Vec<f32> {
    let n = (width / 3.0).ceil().max(1.0);
    (0..=n as u32).map(|k| width * (1.0 - k as f32 / n)).collect()
}

/// The threads of a row of stitches, each as the points of the piece it passes.
fn stitch_paths(line: &[Vec2], s: &StitchStyle) -> Vec<Vec<Vec2>> {
    let total = geom::polyline_length(line);
    let pitch = (s.length + s.space).max(cc_core::trims::ranges::SHORTEST_PITCH);
    if total < s.length.min(pitch) * 0.5 {
        return Vec::new();
    }
    // As many whole stitches as fit, drawn out or in a little so that the last ends the line.
    let n = ((total + s.space) / pitch).round().clamp(1.0, 50_000.0);
    let grow = total / (n * pitch - s.space).max(1e-3);
    let (pitch, length) = (pitch * grow, s.length * grow);
    let at = |d: f32| geom::point_at(line, (d / total).clamp(0.0, 1.0));
    let beside = |d: f32, across: f32| {
        let (p, along) = cc_core::trims::geom_at(line, (d / total).clamp(0.0, 1.0));
        p + along.perp() * across
    };
    let n = n as usize;
    let half = s.width * 0.5;
    let run = |across: f32| -> Vec<Vec<Vec2>> {
        (0..n)
            .map(|k| {
                let from = k as f32 * pitch;
                let parts = (length / 5.0).ceil().max(1.0) as usize;
                (0..=parts)
                    .map(|i| {
                        let d = from + length * i as f32 / parts as f32;
                        if across == 0.0 {
                            at(d)
                        } else {
                            beside(d, across)
                        }
                    })
                    .collect()
            })
            .collect()
    };
    let bars = |from: f32, to: f32| -> Vec<Vec<Vec2>> {
        (0..=n).map(|k| k as f32 * total / n as f32).map(|d| vec![beside(d, from), beside(d, to)]).collect()
    };
    match s.kind {
        StitchKind::Run => run(0.0),
        // One thread from side to side, in lengths of a hundred turns.
        StitchKind::Zigzag => {
            let points: Vec<Vec2> = (0..=2 * n)
                .map(|k| beside(total * k as f32 / (2 * n) as f32, if k % 2 == 0 { -half } else { half }))
                .collect();
            let chunk = 100;
            (0..points.len().saturating_sub(1).div_ceil(chunk))
                .map(|c| points[c * chunk..((c + 1) * chunk + 1).min(points.len())].to_vec())
                .collect()
        }
        StitchKind::Bars => bars(-half, half),
        // Bars over the edge, held by a chain on each side.
        StitchKind::Overlock => {
            let mut out = bars(0.0, s.width);
            out.extend(run(s.width));
            out.extend(run(0.15));
            out
        }
    }
}

/// A thread where it is now: round on top, its ends going into the cloth.
fn thread(t: &Thread, now: &Now, out: &mut Solid) {
    let spots: Vec<Spot> = t.places.iter().map(|a| now.at(a)).collect();
    let high = |share: f32| (t.lift + t.radius * share) * t.side;
    let n = spots.len();
    let mut path: Vec<(Vec3, Vec3, f32)> = Vec::with_capacity(n + 2);
    let set = |s: &Spot, h: f32| (s.p + s.n * h, s.n, t.radius);
    if t.dips {
        let near = |a: &Spot, b: &Spot| {
            let length = a.p.distance(b.p).max(1e-3);
            a.mix(b, (1.5 * t.radius / length).min(0.3))
        };
        path.push(set(&spots[0], high(-1.0)));
        path.push(set(&near(&spots[0], &spots[1]), high(0.5)));
        path.extend(spots[1..n - 1].iter().map(|s| set(s, high(0.7))));
        path.push(set(&near(&spots[n - 1], &spots[n - 2]), high(0.5)));
        path.push(set(&spots[n - 1], high(-1.0)));
    } else {
        path.extend(spots.iter().map(|s| set(s, high(0.5))));
    }
    out.tube(&path, 5, false, false);
}

fn strip(s: &Strip, now: &Now) -> Solid {
    let mut out = Solid::default();
    let least = s.rows.iter().map(Vec::len).min().unwrap_or(0);
    if least < 2 {
        return out;
    }
    let rows: Vec<Vec<Vec3>> = s
        .rows
        .iter()
        .map(|row| {
            row[..least]
                .iter()
                .map(|(a, beside, high)| {
                    let spot = now.at(a);
                    spot.p + spot.toward(*beside) * beside.length() + spot.n * *high
                })
                .collect()
        })
        .collect();
    out.sheet(&rows);
    out
}

/// The teeth of a zipper, and its slider and stoppers.
fn zipped(z: &Zip, now: &Now) -> (Solid, Solid) {
    let g = z.style.gauge;
    let tooth = shapes::tooth(&z.style);
    let (mut teeth, mut hardware) = (Solid::default(), Solid::default());
    let frame = |spot: &Spot, out: Vec2, along: Vec2, beyond: f32| {
        let x = spot.toward(out);
        let y = spot.toward(along);
        let y = (y - x * y.dot(x)).normalized();
        Frame { origin: spot.p + x * beyond, x, y, z: x.cross(y) }
    };
    for (h, half) in z.halves.iter().enumerate() {
        // One half's teeth fall between the other's.
        for (a, out, along) in half.places.iter().skip(h).step_by(2) {
            teeth.put(&tooth, &frame(&now.at(a), *out, *along, g * 0.22), 1.0);
        }
    }
    let spot = |h: usize, share: f32| -> Option<(Spot, Vec2, Vec2)> {
        let places = &z.halves[h].places;
        let i = ((places.len().checked_sub(1)? as f32) * share).round() as usize;
        let (a, out, along) = places.get(i)?;
        Some((now.at(a), *out, *along))
    };
    // The slider rides on both halves where they part; wide open, on one of them.
    let keeper = usize::from(z.other_side);
    if let (Some(a), Some(b)) = (spot(0, z.closed), spot(1, z.closed)) {
        let place = if z.closed <= 0.0 {
            let (s, out, along) = if keeper == 0 { a } else { b };
            let f = frame(&s, out, along, g * 0.4);
            let n = if f.z.dot(s.n) < 0.0 { -s.n } else { s.n };
            facing(f.origin, n, f.y)
        } else {
            facing((a.0.p + b.0.p) * 0.5, (a.0.n + b.0.n).normalized(), a.0.toward(a.2) + b.0.toward(b.2))
        };
        if !z.hide[0] {
            hardware.put(&shapes::slider(&z.style), &place, 1.0);
        }
        if !z.hide[1] {
            hardware.put(&shapes::puller(&z.style), &place, 1.0);
        }
    }
    let stop = shapes::stopper(&z.style);
    for h in (0..2).filter(|_| !z.hide[2]) {
        for end in [0.0, 1.0] {
            if let Some((s, out, along)) = spot(h, end) {
                let f = frame(&s, out, along, g * 0.3);
                let beyond = if end == 0.0 { -g * 0.5 } else { g * 0.5 };
                hardware.put(&stop, &Frame { origin: f.origin + f.y * beyond, ..f }, 1.0);
            }
        }
    }
    (teeth, hardware)
}

/// A frame with z out of the cloth and y along a direction.
fn facing(origin: Vec3, normal: Vec3, along: Vec3) -> Frame {
    let z = if normal.length() > 0.5 { normal } else { Vec3::Z };
    let y = (along - z * along.dot(z)).normalized();
    let y = if y.length() > 0.5 { y } else { z.cross(Vec3::X).normalized() };
    Frame { origin, x: y.cross(z), y, z }
}

/// What the table draws of the trims, on the flat pieces: `[{kind, id, pattern, lines}]`, each line a
/// flat list of coordinates.
/// The lines a puckering's band has at a distance from the line it follows, one for each side it is on.
fn pucker_lines(p: &Pattern, x: &cc_core::trims::Pucker, by: f32) -> Vec<Vec<Vec2>> {
    use cc_core::trims::Sides;
    let sides: &[bool] = match x.sides {
        Sides::One => &[false],
        Sides::Other => &[true],
        Sides::Both => &[false, true],
    };
    sides
        .iter()
        .map(|&other| flat::band_line(p, &x.run, other, by, x.extend))
        .filter(|l| l.len() > 1)
        .collect()
}

/// How far from its line a puckering's band begins: its offset, or, when its width is counted in the
/// offset, that much less, though never across the line.
fn pucker_near(x: &cc_core::trims::Pucker, width: f32) -> f32 {
    if x.within {
        (x.offset - width).max(0.0)
    } else {
        x.offset
    }
}

pub fn lines_json(doc: &Document) -> Json {
    let mut out = Vec::new();
    let mut add = |kind: &str, id: Id, pattern: Id, lines: Vec<Vec<Vec2>>| {
        let lines = lines
            .iter()
            .map(|l| Json::Arr(l.iter().flat_map(|p| [Json::f32(p.x), Json::f32(p.y)]).collect()))
            .collect();
        out.push(
            Json::obj()
                .with("kind", Json::str(kind))
                .with("id", id.into())
                .with("pattern", pattern.into())
                .with("lines", Json::Arr(lines)),
        );
    };
    let t = &doc.trims;
    for s in &t.stitches {
        if let Some(p) = doc.pattern(s.run.pattern) {
            add("topstitch", s.id, p.id, flat::stitch_rows(p, s, t.stitch_style(s.style)));
        }
    }
    for x in &t.pipings {
        if let Some(p) = doc.pattern(x.run.pattern) {
            add("piping", x.id, p.id, vec![x.run.line(p)]);
        }
    }
    for b in &t.bindings {
        if let Some(p) = doc.pattern(b.run.pattern) {
            let square = cc_core::trims::Corner::Square;
            add(
                "binding",
                b.id,
                p.id,
                vec![b.run.line(p), flat::inset(p, &b.run, b.width, square, [false; 2])],
            );
        }
    }
    for g in &t.glues {
        if let Some(p) = doc.pattern(g.piece) {
            let mut area = g.area(p);
            area.extend(area.first().copied());
            add("glue", g.id, p.id, vec![area]);
        }
    }
    for x in &t.puckers {
        if let Some(p) = doc.pattern(x.run.pattern) {
            // The line it follows, then the two sides of its band.
            let w = t.pucker_style(x.style).width;
            let near = pucker_near(x, w);
            let mut lines = vec![x.run.line(p)];
            lines.extend(pucker_lines(p, x, near.max(0.01)));
            lines.extend(pucker_lines(p, x, near + w));
            add("puckering", x.id, p.id, lines);
        }
    }
    for z in &t.zippers {
        let length = [&z.a, &z.b]
            .iter()
            .filter_map(|r| Some(r.length(doc.pattern(r.pattern)?)))
            .fold(f32::INFINITY, f32::min);
        for (run, back) in [(&z.a, false), (&z.b, !z.flip)] {
            let Some(p) = doc.pattern(run.pattern) else { continue };
            let mut line = run.line(p);
            if back {
                line.reverse();
            }
            let total = geom::polyline_length(&line);
            let mut line = geom::part(&line, 0.0, (length / total.max(1e-3)).min(1.0));
            if z.reverse {
                line.reverse();
            }
            // Always from the end it closes from, so that the slider is at its share of it.
            add("zipper", z.id, p.id, vec![line]);
        }
    }
    Json::Arr(out)
}

/// Where a ray meets the cloth: the piece and the exact place on it.
pub fn touch(cloth: &Cloth, origin: Vec3, direction: Vec3) -> Option<(Id, Vec2, Vec3)> {
    let positions = cloth.positions_mm();
    let d = direction.normalized();
    let mut best: Option<(f32, usize, [f32; 3])> = None;
    for (i, t) in cloth.triangles.iter().enumerate() {
        let [a, b, c] = t.map(|k| positions[k as usize]);
        let (e1, e2) = (b - a, c - a);
        let h = d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-9 {
            continue;
        }
        let s = origin - a;
        let q = s.cross(e1);
        let (u, v, along) = (s.dot(h) / det, d.dot(q) / det, e2.dot(q) / det);
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && along > 1e-3 && best.is_none_or(|b| along < b.0) {
            best = Some((along, i, [1.0 - u - v, u, v]));
        }
    }
    let (along, i, w) = best?;
    let [a, b, c] = cloth.triangles[i].map(|k| cloth.flat[k as usize]);
    let piece = cloth
        .pieces
        .iter()
        .find(|p| (i as u32) >= p.first_triangle && (i as u32) < p.first_triangle + p.triangle_count)?;
    Some((piece.pattern, a * w[0] + b * w[1] + c * w[2], origin + d * along))
}
