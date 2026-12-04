//! What people say of the garment, and the garment as it was: remarks pinned to the cloth, lines drawn on
//! it, and versions kept with a note, to be looked at beside the garment of now.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::session::seeing::cloth_spot;
use cc_core::doc::{Document, Id};
use cc_core::json::Json;
use cc_core::math::{v2, Vec2, Vec3};
use cc_core::project;
use cc_core::stage::{clean_text, Fit, Remark, Version, MAX_FITS, MAX_REMARKS, MAX_VERSIONS};
use std::sync::Arc;

/// `12 30.5 -8; 12 60 -8`: each a piece and a place on it.
fn places(a: &Args<'_>, doc: &Document) -> Result<Option<Vec<(Id, Vec2)>>, CommandError> {
    let Some(text) = a.text("places")? else { return Ok(None) };
    let one = |t: &str| {
        let n: Vec<f32> = t.split_whitespace().map(|w| w.parse().ok()).collect::<Option<_>>()?;
        let [piece, x, y] = n[..] else { return None };
        let near = |v: f32| v.is_finite() && v.abs() <= cc_core::doc::limits::COORD;
        (doc.pattern(piece as Id).is_some() && near(x) && near(y)).then(|| (piece as Id, v2(x, y)))
    };
    let list = text.split(';').map(str::trim).filter(|t| !t.is_empty());
    let list: Option<Vec<_>> = list.map(one).collect();
    let list = list.filter(|l| (1..=200).contains(&l.len()));
    list.map(Some)
        .ok_or_else(|| CommandError::bad("'places' must be pieces and places on them: 12 30.5 -8; 12 60 -8"))
}

impl Session {
    pub(super) fn edit_review(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "remark.add" => (|| {
                let places = places(a, &self.doc)?.ok_or_else(|| CommandError::bad("'places' is needed"))?;
                let text = clean_text(a.text("text")?.unwrap_or(""));
                if places.len() == 1 && text.is_empty() {
                    return Err(CommandError::bad("a remark in one place needs its text"));
                }
                if self.doc.stage.remarks.len() >= MAX_REMARKS {
                    return Err(CommandError::refused(
                        "the garment already has as many remarks as it can hold",
                    ));
                }
                let id = self.doc.stage.new_id();
                let closed = a.flag("closed")?.unwrap_or(false) && places.len() > 2;
                let curved = a.flag("curved")?.unwrap_or(false);
                self.doc.stage.remarks.push(Remark { id, text, places, closed, curved });
                Ok(Json::obj().with("remark", id.into()))
            })(),
            "remark.update" => (|| {
                let id = a.need_id("remark")?;
                let places = places(a, &self.doc)?;
                let text = a.text("text")?.map(clean_text);
                let r = self.doc.stage.remarks.iter_mut().find(|r| r.id == id);
                let r = r.ok_or_else(|| CommandError::not_found("remark", id))?;
                r.places = places.unwrap_or_else(|| r.places.clone());
                r.text = text.unwrap_or_else(|| r.text.clone());
                if r.places.len() == 1 && r.text.is_empty() {
                    return Err(CommandError::bad("a remark in one place needs its text"));
                }
                Ok(Json::obj())
            })(),
            "remark.delete" => (|| {
                let id = a.need_id("remark")?;
                let before = self.doc.stage.remarks.len();
                self.doc.stage.remarks.retain(|r| r.id != id);
                match self.doc.stage.remarks.len() == before {
                    true => Err(CommandError::not_found("remark", id)),
                    false => Ok(Json::obj()),
                }
            })(),
            "version.keep" => (|| {
                if self.doc.stage.versions.len() >= MAX_VERSIONS {
                    return Err(CommandError::refused(format!(
                        "there are already {MAX_VERSIONS} versions; delete one first"
                    )));
                }
                let (id, n) = (self.doc.stage.new_id(), self.doc.stage.versions.len() + 1);
                let name = a.text("name")?.filter(|n| !n.trim().is_empty()).map(project::clean_name);
                let name =
                    name.unwrap_or_else(|| format!("{} {n}", self.language.pick("Version", "Versión")));
                let mut garment = self.doc.clone();
                // A version holds the garment, not the other versions.
                garment.stage.versions.clear();
                let drape = self.cloth.as_ref().filter(|c| c.time > 0.0).map(|c| c.drape());
                let drape = drape.map(|d| Arc::new(project::Drape { pose: self.away_pose(), ..d }));
                let note = clean_text(a.text("note")?.unwrap_or(""));
                let when = clean_text(a.text("when")?.unwrap_or(""));
                self.doc.stage.versions.push(Version {
                    id,
                    name,
                    note,
                    when,
                    garment: Arc::new(garment),
                    drape,
                });
                Ok(Json::obj().with("version", id.into()))
            })(),
            "version.update" => (|| {
                let id = a.need_id("version")?;
                let (name, note) =
                    (a.text("name")?.map(project::clean_name), a.text("note")?.map(clean_text));
                let v = self.doc.stage.versions.iter_mut().find(|v| v.id == id);
                let v = v.ok_or_else(|| CommandError::not_found("version", id))?;
                v.name = name.unwrap_or_else(|| v.name.clone());
                v.note = note.unwrap_or_else(|| v.note.clone());
                Ok(Json::obj())
            })(),
            "review.keep-size" => (|| {
                let key = a.text("size")?.ok_or_else(|| CommandError::bad("'size' is needed"))?.to_string();
                let wanted = Fit::worn_of(&self.doc, &key)
                    .ok_or_else(|| CommandError::refused(format!("the garment has no size {key}")))?;
                // The drape is the garment's of now, or one a helper made of it in that size.
                let (garment, drape) = match a.text("text")? {
                    Some(text) => project::read_with(text)
                        .map_err(|e| CommandError::refused(format!("that drape cannot be read: {e}")))?,
                    None => {
                        let drape = self.cloth.as_ref().filter(|c| c.time > 0.0).map(|c| c.drape());
                        let drape = drape.map(|d| project::Drape { pose: self.away_pose(), ..d });
                        (self.doc.clone(), drape)
                    }
                };
                let drape = drape.ok_or_else(|| CommandError::refused("the garment is not draped yet"))?;
                let mut worn = garment.production.worn.clone();
                worn.sort_unstable();
                let mut garment = garment;
                garment.stage = cc_core::stage::Stage::default();
                let fit = Fit { size: key.clone(), garment: Arc::new(garment), drape: Arc::new(drape) };
                if worn != wanted || !fit.current(&self.doc) {
                    return Err(CommandError::refused(
                        "that drape is of another size, or of the garment as it was",
                    ));
                }
                let fits = &mut self.doc.stage.fits;
                fits.retain(|f| f.size != key);
                if fits.len() >= MAX_FITS {
                    return Err(CommandError::refused(format!("there are already {MAX_FITS} drapes kept")));
                }
                fits.push(fit);
                Ok(Json::obj().with("kept", self.doc.stage.fits.len().into()))
            })(),
            "review.forget-size" => (|| {
                let key = a.text("size")?.ok_or_else(|| CommandError::bad("'size' is needed"))?;
                let fits = &mut self.doc.stage.fits;
                let before = fits.len();
                fits.retain(|f| f.size != key);
                if fits.len() == before {
                    return Err(CommandError::refused(format!("no drape of {key} is kept")));
                }
                Ok(Json::obj())
            })(),
            "version.delete" => (|| {
                let id = a.need_id("version")?;
                self.version(id)?;
                self.doc.stage.versions.retain(|v| v.id != id);
                Ok(Json::obj())
            })(),
            "version.restore" => (|| {
                let v = self.version(a.need_id("version")?)?.clone();
                let versions = std::mem::take(&mut self.doc.stage.versions);
                self.doc = (*v.garment).clone();
                self.doc.stage.versions = versions;
                Ok(Json::obj().with("name", Json::str(v.name)))
            })(),
            _ => return None,
        })
    }

    fn version(&self, id: Id) -> Result<&Version, CommandError> {
        let found = self.doc.stage.versions.iter().find(|v| v.id == id);
        found.ok_or_else(|| CommandError::not_found("version", id))
    }

    pub(super) fn query_review(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "remark.list" => Ok(self.remark_list()),
            "review.sizes" => Ok(self.review_sizes()),
            "view.export" => (|| {
                let id = a.need_id("view")?;
                let v = self.seeing.look.views.iter().find(|v| v.id == id);
                let v = v.ok_or_else(|| CommandError::not_found("saved view", id))?;
                // A view file holds views and nothing else of the display: opened, they are added.
                let one = crate::look::Look { views: vec![v.clone()], ..Default::default() };
                let views = one.to_json().get("views").cloned().unwrap_or(Json::Arr(Vec::new()));
                let text = Json::obj().with("views", views).to_pretty();
                Ok(Json::obj()
                    .with("text", Json::str(text))
                    .with("extension", Json::str("lview"))
                    .with("name", Json::str(&v.name)))
            })(),
            "review.size-state" => (|| {
                let key = a.text("size")?.ok_or_else(|| CommandError::bad("'size' is needed"))?;
                let f = self.doc.stage.fits.iter().find(|f| f.size == key);
                let f = f.ok_or_else(|| CommandError::refused(format!("no drape of {key} is kept")))?;
                let text = project::write_with(&f.garment, Some(&f.drape));
                Ok(Json::obj().with("text", Json::str(text)).with("current", f.current(&self.doc).into()))
            })(),
            "version.open" => (|| {
                let v = self.version(a.need_id("version")?)?;
                let text = project::write_with(&v.garment, v.drape.as_deref());
                Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str("looma")))
            })(),
            "version.compare" => (|| {
                let v = self.version(a.need_id("version")?)?;
                Ok(differences(&v.garment, &self.doc))
            })(),
            _ => return None,
        })
    }

    /// What changes how the room is looked at, not the garment.
    pub(crate) fn session_review(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "view.import" => (|| {
                let json = Json::parse(a.text("text")?.unwrap_or(""))
                    .map_err(|e| CommandError::refused(format!("the views are not JSON: {e}")))?;
                if json.get("views").and_then(Json::as_array).is_none_or(|l| l.is_empty()) {
                    return Err(CommandError::refused("the file holds no saved view"));
                }
                // Read as the settings are, then only its views are taken, after those there are.
                let mut read = self.seeing.look.clone();
                let views = Json::obj().with("views", json.get("views").cloned().unwrap_or(Json::Null));
                read.read(&views).map_err(CommandError::refused)?;
                let mut look = self.seeing.look.clone();
                let mut added = Vec::new();
                for v in read.views {
                    let id = look.add_view(&v.name, v.camera, v.display).map_err(CommandError::refused)?;
                    if let Some(made) = look.views.last_mut() {
                        made.focus = v.focus;
                    }
                    added.push(Json::from(id));
                }
                self.seeing.look = look;
                Ok(Json::obj().with("views", Json::Arr(added)))
            })(),
            _ => return None,
        })
    }

    /// The sizes the garment is graded in, as a review of them shows them: the pairs of sizes, each with
    /// its own mannequin, when there are any; otherwise every size of every group. Each says what
    /// `grade.wear` is given to make the garment in it.
    fn review_sizes(&self) -> Json {
        let p = &self.doc.production;
        let name = |s: Id| {
            p.group_of(s).and_then(|g| g.sizes.iter().find(|z| z.id == s)).map_or("", |z| z.name.as_str())
        };
        let list: Vec<Json> = if p.pairs.is_empty() {
            let many = p.groups.len() > 1;
            p.groups
                .iter()
                .flat_map(|g| {
                    g.sizes.iter().map(move |s| {
                        let shown = if many { format!("{} {}", g.name, s.name) } else { s.name.clone() };
                        Json::obj()
                            .with("key", Json::str(format!("size:{}", s.id)))
                            .with("name", Json::str(&shown))
                            .with("base", (s.id == g.base).into())
                            .with("wear", Json::obj().with("sizes", Json::Arr(vec![s.id.into()])))
                    })
                })
                .collect()
        } else {
            p.pairs
                .iter()
                .map(|x| {
                    let names: Vec<&str> = x.sizes.iter().map(|s| name(s.1)).collect();
                    let shown = names.join(" · ");
                    let shown = if shown.is_empty() {
                        x.body.as_ref().map_or(String::new(), |b| b.label.clone())
                    } else {
                        shown
                    };
                    Json::obj()
                        .with("key", Json::str(format!("pair:{}", x.id)))
                        .with("name", Json::str(&shown))
                        .with(
                            "base",
                            x.sizes.iter().all(|s| p.group(s.0).is_some_and(|g| g.base == s.1)).into(),
                        )
                        .with("wear", Json::obj().with("pair", x.id.into()))
                })
                .collect()
        };
        // Whether each has a drape kept, and whether it is of the garment as it is now.
        let list = list
            .into_iter()
            .map(|s| {
                let key = s.get("key").and_then(Json::as_str).unwrap_or("").to_string();
                let fit = self.doc.stage.fits.iter().find(|f| f.size == key);
                s.with("kept", fit.is_some().into())
                    .with("current", fit.is_some_and(|f| f.current(&self.doc)).into())
            })
            .collect();
        Json::obj().with("sizes", Json::Arr(list))
    }

    /// Every remark where it is on the cloth now: its place, or the line it draws.
    fn remark_list(&mut self) -> Json {
        let _ = self.ensure_cloth();
        let Some(cloth) = &self.cloth else { return Json::obj().with("remarks", Json::Arr(Vec::new())) };
        let (pos, normals) = (cloth.positions_mm(), cloth.normals());
        let at = |p: &(Id, Vec2)| {
            let spot = cloth_spot(cloth, p.0, p.1)?.0;
            let corners = cloth.triangles[spot.triangle as usize];
            let mix =
                |l: &[Vec3]| (0..3).fold(Vec3::ZERO, |s, c| s + l[corners[c] as usize] * spot.weights[c]);
            Some(mix(&pos) + mix(&normals).normalized() * 3.0)
        };
        let list = self.doc.stage.remarks.iter().map(|r| {
            let line: Vec<Vec3> = r.places.iter().filter_map(at).collect();
            let line = if r.curved { smooth(&line, r.closed) } else { line };
            let points = line.iter().flat_map(|p| [Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)]).collect();
            Json::obj().with("id", r.id.into()).with("line", Json::Arr(points))
        });
        Json::obj().with("remarks", Json::Arr(list.collect()))
    }
}

/// A curve that passes by every point.
fn smooth(p: &[Vec3], closed: bool) -> Vec<Vec3> {
    let n = p.len();
    if n < 3 {
        return p.to_vec();
    }
    let at = |i: isize| {
        if closed {
            p[i.rem_euclid(n as isize) as usize]
        } else {
            p[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let spans = if closed { n } else { n - 1 } as isize;
    let mut out = vec![p[0]];
    for i in 0..spans {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        out.extend((1..=8).map(|k| {
            let t = k as f32 / 8.0;
            (b * 2.0
                + (c - a) * t
                + (a * 2.0 - b * 5.0 + c * 4.0 - d) * (t * t)
                + (b * 3.0 - a - c * 3.0 + d) * (t * t * t))
                * 0.5
        }));
    }
    out
}

/// What is not the same in two garments, in the words the table and the list of fabrics use.
fn differences(was: &Document, now: &Document) -> Json {
    let mut out = Vec::new();
    let mut say = |what: &str, name: &str, before: Json, after: Json| {
        if before != after {
            let o = Json::obj().with("what", Json::str(what)).with("name", Json::str(name));
            out.push(o.with("before", before).with("after", after));
        }
    };
    let round = |v: f32| Json::f32((v * 10.0).round() / 10.0);
    for p in was.patterns.iter().chain(now.patterns.iter().filter(|p| was.pattern(p.id).is_none())) {
        let (b, n) = (was.pattern(p.id), now.pattern(p.id));
        let (Some(b), Some(n)) = (b, n) else {
            say("piece", &p.name, b.is_some().into(), n.is_some().into());
            continue;
        };
        let cm2 = |v: f32| round(v / 100.0);
        say("area", &n.name, cm2(b.area()), cm2(n.area()));
        say("outline", &n.name, round(b.perimeter()), round(n.perimeter()));
        let ((bl, bh), (nl, nh)) = (b.bounds(), n.bounds());
        say("width", &n.name, round(bh.x - bl.x), round(nh.x - nl.x));
        say("height", &n.name, round(bh.y - bl.y), round(nh.y - nl.y));
        let cloth = |d: &Document, id| d.fabric(id).map_or(Json::Null, |f| Json::str(&f.name));
        say("fabric", &n.name, cloth(was, b.fabric), cloth(now, n.fabric));
    }
    for f in &now.fabrics {
        let Some(b) = was.fabric(f.id) else { continue };
        let hex = |c| Json::str(project::color_to_hex(c));
        say("color", &f.name, hex(b.color), hex(f.color));
        say("weight", &f.name, round(b.weight), round(f.weight));
    }
    say("seams", "", was.seams.len().into(), now.seams.len().into());
    for (what, b, n) in [
        ("bust", was.avatar.bust, now.avatar.bust),
        ("waist", was.avatar.waist, now.avatar.waist),
        ("hip", was.avatar.hip, now.avatar.hip),
        ("stature", was.avatar.height, now.avatar.height),
    ] {
        say(what, "", round(b), round(n));
    }
    Json::obj().with("differences", Json::Arr(out))
}
