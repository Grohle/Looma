//! Clips: blocks over runs of the keys of a row (the camera, a light, the simulation, a pin), moved,
//! stretched, split, merged, cut, copied and pasted as one. A clip covers its first frame up to, not
//! including, its last; a row's clips never lie over each other.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::project::clean_name;
use cc_core::stage::{Clip, Key, Row, Target, MAX_CLIPS, MAX_FRAMES, SAME, SHADES};

/// A clip kept to be pasted: its row, its name and grey, its length, and its keys from its start.
#[derive(Clone, Debug)]
pub struct Copied {
    target: Target,
    name: String,
    shade: u8,
    length: f32,
    layers: Vec<(String, Vec<Key>)>,
}

fn refused<T>(message: impl Into<String>) -> Result<T, CommandError> {
    Err(CommandError::refused(message))
}

fn inside(c: &Clip, f: f32) -> bool {
    f >= c.start - SAME && f < c.end - SAME
}

/// Whether a key of the row, not inside clip `but`, lies from `start` up to `end`.
fn keys_in_the_way(row: &Row, start: f32, end: f32, but: Option<&Clip>) -> bool {
    row.layers
        .iter()
        .flat_map(|l| &l.keys)
        .any(|k| k.frame >= start - SAME && k.frame < end - SAME && !but.is_some_and(|c| inside(c, k.frame)))
}

impl Session {
    /// The row and the place in it of a clip.
    fn clip_at(&self, id: Id) -> Result<(usize, usize), CommandError> {
        let rows = &self.doc.stage.timeline.rows;
        rows.iter()
            .enumerate()
            .find_map(|(r, row)| row.clips.iter().position(|c| c.id == id).map(|c| (r, c)))
            .ok_or_else(|| CommandError::not_found("clip", id))
    }

    fn new_clip_id(&self) -> Id {
        self.doc.stage.new_id()
    }

    /// Wraps the keys of a row from `start` up to `end` in a clip; `name` or one of its own.
    pub(super) fn make_clip(
        &mut self,
        target: Target,
        start: f32,
        end: f32,
        name: Option<&str>,
    ) -> Result<Id, CommandError> {
        let id = self.new_clip_id();
        let count = self.doc.stage.timeline.rows.iter().map(|r| r.clips.len()).sum::<usize>();
        let Some(row) = self.doc.stage.timeline.rows.iter_mut().find(|r| r.target == target) else {
            return refused("the timeline has no such row");
        };
        if end <= start || !(0.0..=MAX_FRAMES).contains(&start) || end > MAX_FRAMES + 1.0 {
            return refused("a clip goes from a frame to a later one");
        }
        if !row.layers.iter().flat_map(|l| &l.keys).any(|k| k.frame >= start - SAME && k.frame < end - SAME) {
            return refused("there are no keys there to make a clip of");
        }
        if row.clip_over(start, end, None) {
            return refused("another clip lies there");
        }
        if row.clips.len() >= MAX_CLIPS {
            return refused(format!("a row may have {MAX_CLIPS} clips"));
        }
        let name = name.map(clean_name).filter(|n| !n.is_empty());
        let name = name.unwrap_or_else(|| format!("{} {}", self.language.pick("Clip", "Clip"), count + 1));
        row.clips.push(Clip { id, name, start, end, shade: (count % SHADES as usize) as u8 });
        row.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        Ok(id)
    }

    /// Every key of a row in one clip: what a loaded movement becomes.
    pub(super) fn wrap_in_clip(&mut self, target: Target, name: &str) -> Result<Id, CommandError> {
        let row = self.doc.stage.timeline.rows.iter_mut().find(|r| r.target == target);
        let Some(row) = row else { return refused("the timeline has no such row") };
        let frames = row.layers.iter().flat_map(|l| &l.keys).map(|k| k.frame);
        let (lo, hi) = frames.fold((f32::INFINITY, -1.0f32), |(l, h), f| (l.min(f), h.max(f)));
        if hi < 0.0 {
            return refused("there are no keys to make a clip of");
        }
        row.clips.clear();
        self.make_clip(target, lo, hi + 1.0, Some(name))
    }

    /// Moves a clip's keys from its span to another, stretched to fit.
    fn retime_clip(&mut self, r: usize, c: usize, start: f32, end: f32) -> Result<(), CommandError> {
        let row = &mut self.doc.stage.timeline.rows[r];
        let old = row.clips[c].clone();
        if start < 0.0 || end > MAX_FRAMES + 1.0 || end - start < 1.0 {
            return refused("a clip lasts a frame at least, inside the timeline");
        }
        if row.clip_over(start, end, Some(old.id)) {
            return refused("another clip lies in the way");
        }
        if keys_in_the_way(row, start, end, Some(&old)) {
            return refused("another key lies in the way");
        }
        let k = (end - start) / (old.end - old.start);
        for layer in &mut row.layers {
            let (mut mine, rest): (Vec<Key>, Vec<Key>) =
                layer.keys.drain(..).partition(|key| inside(&old, key.frame));
            layer.keys = rest;
            for key in &mut mine {
                key.frame = start + (key.frame - old.start) * k;
            }
            for key in mine {
                layer.put(key);
            }
        }
        row.clips[c].start = start;
        row.clips[c].end = end;
        let t = &mut self.doc.stage.timeline;
        t.length = t.length.max(end.ceil());
        Ok(())
    }

    pub(super) fn edit_clips(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "timeline.clip" => (|| {
                let of = a.choice("of")?.unwrap_or("camera");
                let target = Target::new(of, a.id("id")?)
                    .ok_or_else(|| CommandError::bad(format!("which {of}? 'id' is needed")))?;
                let (from, to) =
                    (a.need_number("from", 0.0, MAX_FRAMES)?, a.need_number("to", 0.0, MAX_FRAMES + 1.0)?);
                let made = self.make_clip(target, from, to, a.text("name")?)?;
                Ok(Json::obj().with("clip", made.into()))
            })(),
            "timeline.clip-update" => (|| {
                let (r, c) = self.clip_at(a.need_id("clip")?)?;
                if let Some(name) = a.text("name")?.map(clean_name).filter(|n| !n.is_empty()) {
                    self.doc.stage.timeline.rows[r].clips[c].name = name;
                }
                if let Some(shade) = a.number("shade", 0.0, f32::from(SHADES - 1))? {
                    self.doc.stage.timeline.rows[r].clips[c].shade = shade as u8;
                }
                let old = self.doc.stage.timeline.rows[r].clips[c].clone();
                // A key put while the clip is open becomes its own: the clip grows to hold it.
                if let Some(f) = a.number("hold", 0.0, MAX_FRAMES)? {
                    let (start, end) = (old.start.min(f), old.end.max(f + 1.0));
                    let row = &mut self.doc.stage.timeline.rows[r];
                    if row.clip_over(start, end, Some(old.id)) {
                        return refused("another clip lies in the way");
                    }
                    (row.clips[c].start, row.clips[c].end) = (start, end);
                    return Ok(Json::obj());
                }
                let (start, end) =
                    (a.number("start", 0.0, MAX_FRAMES)?, a.number("end", 0.0, MAX_FRAMES + 1.0)?);
                let end =
                    a.number("length", 1.0, MAX_FRAMES)?.map(|l| start.unwrap_or(old.start) + l).or(end);
                if start.is_some() || end.is_some() {
                    self.retime_clip(r, c, start.unwrap_or(old.start), end.unwrap_or(old.end))?;
                }
                Ok(Json::obj())
            })(),
            "timeline.clip-move" => (|| {
                let (r, c) = self.clip_at(a.need_id("clip")?)?;
                let old = self.doc.stage.timeline.rows[r].clips[c].clone();
                let by = match a.number("to", 0.0, MAX_FRAMES)? {
                    Some(to) => to - old.start,
                    None => a.need_number("by", -MAX_FRAMES, MAX_FRAMES)?,
                };
                self.retime_clip(r, c, old.start + by, old.end + by)?;
                Ok(Json::obj())
            })(),
            "timeline.clip-split" => (|| {
                let (r, c) = self.clip_at(a.need_id("clip")?)?;
                let frame = a.need_number("frame", 0.0, MAX_FRAMES)?;
                let new = self.new_clip_id();
                let row = &mut self.doc.stage.timeline.rows[r];
                let old = row.clips[c].clone();
                if frame <= old.start + SAME || frame >= old.end - SAME {
                    return refused("a clip is split at a frame inside it");
                }
                // Both halves keep their shape: every layer gets a key on the cut.
                for layer in &mut row.layers {
                    if !layer.keys.iter().any(|k| inside(&old, k.frame)) || layer.index(frame).is_some() {
                        continue;
                    }
                    let Some(value) = layer.at(frame) else { continue };
                    let way = layer
                        .keys
                        .iter()
                        .rev()
                        .find(|k| k.frame < frame)
                        .map_or(cc_core::stage::Way::Linear, |k| k.way);
                    layer.put(Key { frame, value, way, slopes: None });
                }
                row.clips[c].end = frame;
                row.clips.insert(
                    c + 1,
                    Clip { id: new, name: old.name.clone(), start: frame, end: old.end, shade: old.shade },
                );
                Ok(Json::obj().with("clip", new.into()))
            })(),
            "timeline.clip-merge" => (|| {
                let ids = a.ids("clips", MAX_CLIPS)?;
                if ids.len() < 2 {
                    return refused("merging takes two clips at least");
                }
                let places: Vec<(usize, usize)> =
                    ids.iter().map(|&i| self.clip_at(i)).collect::<Result<_, _>>()?;
                let r = places[0].0;
                if places.iter().any(|p| p.0 != r) {
                    return refused("only clips of one row are merged");
                }
                let row = &mut self.doc.stage.timeline.rows[r];
                let chosen: Vec<Clip> = places.iter().map(|p| row.clips[p.1].clone()).collect();
                let start = chosen.iter().map(|c| c.start).fold(f32::INFINITY, f32::min);
                let end = chosen.iter().map(|c| c.end).fold(0.0f32, f32::max);
                if row.clips.iter().any(|c| !ids.contains(&c.id) && c.start < end && start < c.end) {
                    return refused("another clip lies between them");
                }
                // The one chosen first is what they become.
                let base = chosen[0].clone();
                row.clips.retain(|c| c.id == base.id || !ids.contains(&c.id));
                if let Some(c) = row.clips.iter_mut().find(|c| c.id == base.id) {
                    (c.start, c.end) = (start, end);
                }
                Ok(Json::obj().with("clip", base.id.into()))
            })(),
            "timeline.clip-delete" => (|| {
                let ids = a.ids("clips", MAX_CLIPS)?;
                for &i in &ids {
                    let (r, c) = self.clip_at(i)?;
                    let row = &mut self.doc.stage.timeline.rows[r];
                    let clip = row.clips.remove(c);
                    for layer in &mut row.layers {
                        layer.keys.retain(|k| !inside(&clip, k.frame));
                    }
                }
                Ok(Json::obj())
            })(),
            "timeline.clip-paste" => (|| {
                let frame = a.need_number("frame", 0.0, MAX_FRAMES)?;
                let board = self
                    .film
                    .clipboard
                    .clone()
                    .ok_or_else(|| CommandError::refused("no clip has been copied"))?;
                let id = self.new_clip_id();
                let t = &mut self.doc.stage.timeline;
                if !t.rows.iter().any(|r| r.target == board.target) {
                    t.rows.push(Row {
                        target: board.target,
                        on: true,
                        layers: Vec::new(),
                        clips: Vec::new(),
                    });
                }
                let row =
                    t.rows.iter_mut().find(|r| r.target == board.target).unwrap_or_else(|| unreachable!());
                let end = frame + board.length;
                let taken = row.layers.iter().flat_map(|l| &l.keys).any(|k| (k.frame - frame).abs() <= SAME)
                    || row.clips.iter().any(|c| inside(c, frame));
                if taken {
                    return refused("Cannot paste because the current frame is already occupied.");
                }
                if row.clip_over(frame, end, None)
                    || keys_in_the_way(row, frame, end, None)
                    || end > MAX_FRAMES + 1.0
                {
                    return refused("the clip would lie over other keys or clips");
                }
                for (property, keys) in &board.layers {
                    if !row.layers.iter().any(|l| &l.property == property) {
                        row.layers.push(cc_core::stage::Layer {
                            property: property.clone(),
                            on: true,
                            keys: Vec::new(),
                        });
                    }
                    let layer = row
                        .layers
                        .iter_mut()
                        .find(|l| &l.property == property)
                        .unwrap_or_else(|| unreachable!());
                    for k in keys {
                        layer.put(Key { frame: frame + k.frame, ..*k });
                    }
                }
                row.clips.push(Clip { id, name: board.name.clone(), start: frame, end, shade: board.shade });
                row.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
                t.length = t.length.max(end.ceil());
                Ok(Json::obj().with("clip", id.into()))
            })(),
            _ => return None,
        })
    }

    /// Copying changes nothing of the garment: the clip waits to be pasted.
    pub(super) fn session_clips(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "timeline.clip-copy" => (|| {
                let (r, c) = self.clip_at(a.need_id("clip")?)?;
                let row = &self.doc.stage.timeline.rows[r];
                let clip = &row.clips[c];
                let layers = row
                    .layers
                    .iter()
                    .map(|l| {
                        let keys = l
                            .keys
                            .iter()
                            .filter(|k| inside(clip, k.frame))
                            .map(|k| Key { frame: k.frame - clip.start, ..*k });
                        (l.property.clone(), keys.collect::<Vec<_>>())
                    })
                    .filter(|(_, k)| !k.is_empty())
                    .collect();
                self.film.clipboard = Some(Copied {
                    target: row.target,
                    name: clip.name.clone(),
                    shade: clip.shade,
                    length: clip.end - clip.start,
                    layers,
                });
                Ok(Json::obj())
            })(),
            _ => return None,
        })
    }
}
