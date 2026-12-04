//! Parts of a garment as garments of their own, and garments put into one another.
//!
//! Sizes, colourways, points of measure and markers belong to the whole garment and stay with it.

use crate::doc::{Document, EdgeRef, Id, TackEnd};
use crate::math::{Vec2, Vec3};
use crate::more::Modular;
use crate::trims::Trims;

/// What of a garment goes with the pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct With {
    /// Seams, tacks, elastics and links between pieces.
    pub sewing: bool,
    pub pins: bool,
    pub trims: bool,
    /// Blocks: the places they are in and how those are joined.
    pub blocks: bool,
}

impl With {
    pub const ALL: With = With { sewing: true, pins: true, trims: true, blocks: true };
}

impl Trims {
    fn shift_ids(&mut self, by: Id) {
        // Style 0 is the one every garment has.
        let style = |id: &mut Id| *id += if *id == 0 { 0 } else { by };
        self.button_styles.iter_mut().for_each(|s| style(&mut s.id));
        self.hole_styles.iter_mut().for_each(|s| style(&mut s.id));
        self.snap_styles.iter_mut().for_each(|s| style(&mut s.id));
        self.stitch_styles.iter_mut().for_each(|s| style(&mut s.id));
        self.zip_styles.iter_mut().for_each(|s| style(&mut s.id));
        for f in &mut self.fasteners {
            (f.id, f.pattern, f.to) = (f.id + by, f.pattern + by, f.to.map(|t| t + by));
            style(&mut f.style);
            if let Some(row) = &mut f.row {
                (row.group, row.point) = (row.group + by, row.point + by);
            }
        }
        for s in &mut self.stitches {
            s.id += by;
            style(&mut s.style);
        }
        self.pipings.iter_mut().for_each(|p| (p.id, p.fabric) = (p.id + by, p.fabric + by));
        for b in &mut self.bindings {
            (b.id, b.fabric) = (b.id + by, b.fabric + by);
            b.stitch.iter_mut().for_each(style);
        }
        for z in &mut self.zippers {
            z.id += by;
            style(&mut z.style);
        }
        for r in self.runs() {
            (r.pattern, r.from, r.to) = (r.pattern + by, r.from + by, r.to + by);
        }
    }

    /// Takes in what another garment has sewn on. A style that is the same here is not made twice, and
    /// a default style that is not this garment's becomes one of its own.
    fn take_in(&mut self, mut other: Trims, next: &mut Id) {
        macro_rules! styles {
            ($list:ident, $kind:ident) => {{
                let mut now: Vec<(Id, Id)> = Vec::new();
                for mut s in std::mem::take(&mut other.$list) {
                    let was = s.id;
                    let same = self.$list.iter().find(|t| {
                        let mut t = (*t).clone();
                        t.id = s.id;
                        t == s
                    });
                    if let Some(t) = same {
                        now.push((was, t.id));
                        continue;
                    }
                    if s.id == 0 {
                        if other.uses(crate::trims::StyleKind::$kind, 0) == 0 {
                            continue;
                        }
                        (s.id, *next) = (*next, *next + 1);
                    }
                    now.push((was, s.id));
                    self.$list.push(s);
                }
                now
            }};
        }
        let buttons = styles!(button_styles, Button);
        let holes = styles!(hole_styles, Hole);
        let snaps = styles!(snap_styles, Snap);
        let stitches = styles!(stitch_styles, Stitch);
        let zips = styles!(zip_styles, Zip);
        let now = |list: &[(Id, Id)], id: Id| list.iter().find(|x| x.0 == id).map_or(0, |x| x.1);
        for f in &mut other.fasteners {
            f.style = match f.part.style_kind() {
                crate::trims::StyleKind::Button => now(&buttons, f.style),
                crate::trims::StyleKind::Hole => now(&holes, f.style),
                _ => now(&snaps, f.style),
            };
        }
        other.stitches.iter_mut().for_each(|s| s.style = now(&stitches, s.style));
        other.bindings.iter_mut().for_each(|b| b.stitch = b.stitch.map(|s| now(&stitches, s)));
        other.zippers.iter_mut().for_each(|z| z.style = now(&zips, z.style));
        self.fasteners.extend(other.fasteners);
        self.stitches.extend(other.stitches);
        self.pipings.extend(other.pipings);
        self.bindings.extend(other.bindings);
        self.zippers.extend(other.zippers);
    }
}

impl Modular {
    fn shift_ids(&mut self, by: Id) {
        for b in &mut self.boxes {
            b.id += by;
            b.patterns.iter_mut().for_each(|p| *p += by);
        }
        self.joins.iter_mut().for_each(|j| (j.a.0, j.b.0) = (j.a.0 + by, j.b.0 + by));
        for t in &mut self.ties {
            t.side.0 += by;
            t.edges.iter_mut().for_each(|e| shift_edge(&mut e.0, by));
        }
        self.seams.iter_mut().for_each(|s| *s += by);
    }
}

fn shift_edge(e: &mut EdgeRef, by: Id) {
    (e.pattern, e.point) = (e.pattern + by, e.point + by);
}

impl Document {
    /// The same garment with other identifiers. What belongs to the whole garment is left out, since it
    /// is never put into another.
    fn shifted(&self, by: Id) -> Document {
        let mut d = self.clone();
        d.production = Default::default();
        d.more.states.clear();
        d.next_id += by;
        d.fabrics.iter_mut().for_each(|f| f.id += by);
        for p in &mut d.patterns {
            (p.id, p.fabric) = (p.id + by, p.fabric + by);
            p.points.iter_mut().for_each(|q| q.id += by);
            for l in &mut p.inner {
                l.id += by;
                l.points.iter_mut().for_each(|q| q.id += by);
            }
            p.cutting.notches.iter_mut().for_each(|n| (n.id, n.point) = (n.id + by, n.point + by));
            p.cutting.notes.iter_mut().for_each(|n| n.id += by);
            p.cutting.symbols.iter_mut().for_each(|s| (s.id, s.point) = (s.id + by, s.point + by));
            p.cutting.allowances.iter_mut().for_each(|a| a.point += by);
        }
        for s in &mut d.seams {
            (s.id, s.group) = (s.id + by, s.group.map(|g| g + by));
            shift_edge(&mut s.a, by);
            shift_edge(&mut s.b, by);
        }
        for p in &mut d.props {
            p.id += by;
            p.attach.iter_mut().for_each(|a| a.pattern += by);
        }
        d.pins.iter_mut().for_each(|p| (p.id, p.pattern) = (p.id + by, p.pattern + by));
        for e in &mut d.elastics {
            e.id += by;
            shift_edge(&mut e.edge, by);
        }
        for t in &mut d.tacks {
            (t.id, t.pattern) = (t.id + by, t.pattern + by);
            if let TackEnd::Cloth { pattern, .. } = &mut t.to {
                *pattern += by;
            }
        }
        d.twins.iter_mut().for_each(|t| (t.a, t.b) = (t.a + by, t.b + by));
        d.more.guides.iter_mut().for_each(|g| g.id += by);
        d.trims.shift_ids(by);
        d.more.modular.shift_ids(by);
        d
    }

    /// A garment of some pieces and objects of this one, with the fabrics they are cut from and what
    /// joins them to each other.
    pub fn part(&self, patterns: &[Id], props: &[Id], with: With) -> Document {
        let mut d = self.clone();
        let inside = |id: Id| patterns.contains(&id);
        d.production = Default::default();
        d.more.states.clear();
        d.more.guides.clear();
        d.patterns.retain(|p| inside(p.id));
        d.props.retain(|p| props.contains(&p.id));
        d.props.iter_mut().for_each(|p| p.attach = p.attach.filter(|a| inside(a.pattern)));
        d.twins.retain(|t| with.sewing && inside(t.a) && inside(t.b));
        d.seams.retain(|_| with.sewing);
        d.tacks.retain(|_| with.sewing);
        d.elastics.retain(|_| with.sewing);
        d.pins.retain(|_| with.pins);
        if !with.trims {
            d.trims = Trims::default();
        }
        if !with.blocks {
            d.more.modular = Modular::default();
        }
        // Boxes with none of the pieces stay out, unless the structure itself is what was asked for.
        let m = &mut d.more.modular;
        if !patterns.is_empty() {
            m.boxes.retain(|b| b.patterns.iter().any(|&p| inside(p)));
        }
        d.drop_dangling_seams();
        d.settle();
        let t = &d.trims;
        let used: Vec<Id> = d
            .patterns
            .iter()
            .map(|p| p.fabric)
            .chain(t.pipings.iter().map(|p| p.fabric))
            .chain(t.bindings.iter().map(|b| b.fabric))
            .collect();
        let first = d.fabrics[0].id;
        d.fabrics.retain(|f| used.contains(&f.id) || (used.is_empty() && f.id == first));
        d
    }

    /// Puts another garment's pieces into this one, moved on the table and in the room. A fabric that is
    /// the same here is not made twice. Returns the new pieces and objects.
    pub fn take_in(
        &mut self,
        other: &Document,
        on_table: Vec2,
        in_room: Vec3,
    ) -> Result<(Vec<Id>, Vec<Id>), String> {
        let by = self.next_id;
        if other.next_id.checked_add(by).is_none_or(|n| n > u32::MAX / 2) {
            return Err("there are no identifiers left for so much".to_string());
        }
        if self.patterns.len() + other.patterns.len() > crate::doc::limits::MAX_PATTERNS {
            return Err("the garment would have more patterns than it can hold".to_string());
        }
        if self.props.len() + other.props.len() > 2_000 {
            return Err("the garment would have more than 2000 objects".to_string());
        }
        let mut o = other.shifted(by);
        self.next_id = o.next_id;
        for mut f in std::mem::take(&mut o.fabrics) {
            let was = f.id;
            let same = self.fabrics.iter().find(|g| {
                f.id = g.id;
                **g == f
            });
            let now = match same {
                Some(g) => g.id,
                None => {
                    f.id = was;
                    self.fabrics.push(f);
                    was
                }
            };
            let users = o.patterns.iter_mut().map(|p| &mut p.fabric);
            let users = users.chain(o.trims.pipings.iter_mut().map(|p| &mut p.fabric));
            for user in users.chain(o.trims.bindings.iter_mut().map(|b| &mut b.fabric)) {
                if *user == was {
                    *user = now;
                }
            }
        }
        for p in &mut o.patterns {
            p.position += on_table;
            p.placement.origin += in_room;
        }
        o.props.iter_mut().for_each(|p| p.origin += in_room);
        o.pins.iter_mut().for_each(|p| p.to += in_room);
        for t in &mut o.tacks {
            if let TackEnd::Room(at) = &mut t.to {
                *at += in_room;
            }
        }
        for b in &mut o.more.modular.boxes {
            b.corners.iter_mut().for_each(|c| *c += on_table);
            if let Some(p) = &mut b.placement {
                p.origin += in_room;
            }
        }
        let patterns = o.patterns.iter().map(|p| p.id).collect();
        let props = o.props.iter().map(|p| p.id).collect();
        self.patterns.extend(o.patterns);
        self.props.extend(o.props);
        self.seams.extend(o.seams);
        self.pins.extend(o.pins);
        self.elastics.extend(o.elastics);
        self.tacks.extend(o.tacks);
        self.twins.extend(o.twins);
        self.trims.take_in(o.trims, &mut self.next_id);
        let m = &mut self.more.modular;
        if m.boxes.is_empty() {
            m.style = o.more.modular.style;
        }
        m.boxes.extend(o.more.modular.boxes);
        m.joins.extend(o.more.modular.joins);
        m.ties.extend(o.more.modular.ties);
        m.seams.extend(o.more.modular.seams);
        Ok((patterns, props))
    }
}
