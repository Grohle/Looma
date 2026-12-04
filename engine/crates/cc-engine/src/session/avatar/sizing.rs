//! How the mannequin is sized beyond its five measurements: what its width and its height are given
//! by (bust, under bust or weight; the whole height, the height to the neck or the inseam), bust cups,
//! and detailed measurements that follow the overall ones when they are linked.

use super::super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::limits;
use cc_core::figure::{european_cups, Cup, Stature, Width, CUP_EASE, DETAILS, DETAIL_COUNT, MAX_CUPS};
use cc_core::json::Json;
use cc_sim::surface::Surface;

/// Kilograms a litre of the body weighs: a little more than water, as a body with its lungs half full
/// does on average. A weight is therefore an estimate from the body's volume, not a measurement.
pub const DENSITY: f32 = 1.01;
/// Kilograms a mannequin can be asked to weigh.
pub const WEIGHT: (f32, f32) = (25.0, 250.0);

/// The detailed measurements that are heights and lengths down the body: they follow its height.
/// The others are girths and widths, and follow its girths.
const UPRIGHT: &[&str] = &[
    "back-waist",
    "waist-hip",
    "neck-height",
    "arm-upper",
    "arm-lower",
    "hand",
    "front-waist",
    "neck-wrist",
    "neck-apex",
];

const UNDER_BUST: usize = 2;
const NECK_HEIGHT: usize = 15;

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

/// What a closed surface weighs, in kilograms.
pub fn weight_of(surface: &Surface) -> f32 {
    let p = &surface.positions;
    let volume: f64 = surface
        .triangles
        .iter()
        .map(|t| p[t[0] as usize].dot(p[t[1] as usize].cross(p[t[2] as usize])) as f64 / 6.0)
        .sum();
    (volume.abs() * 1e-6) as f32 * DENSITY
}

/// Cups written as `AA 110, A 130`: a name and the millimetres the bust is larger than the band.
pub fn parse_cups(text: &str) -> Result<Vec<Cup>, CommandError> {
    let mut cups: Vec<Cup> = Vec::new();
    for item in text.split([',', ';', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
        let (name, number) = item
            .rsplit_once(char::is_whitespace)
            .ok_or_else(|| CommandError::bad(format!("'{item}' is not a name and a length")))?;
        let name = name.trim();
        let ease: f32 = number
            .parse()
            .ok()
            .filter(|v: &f32| v.is_finite())
            .ok_or_else(|| CommandError::bad(format!("'{number}' is not a length")))?;
        if !(CUP_EASE.0..=CUP_EASE.1).contains(&ease) {
            return Err(CommandError::bad(format!(
                "a cup is from {} to {} mm larger than the band; '{item}' is not",
                CUP_EASE.0, CUP_EASE.1
            )));
        }
        if cups.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
            return Err(CommandError::bad(format!("'{name}' names two cups")));
        }
        cups.push(Cup { name: cc_core::project::clean_name(name), ease });
    }
    if cups.len() > MAX_CUPS {
        return Err(CommandError::bad(format!("at most {MAX_CUPS} cups")));
    }
    Ok(if cups.is_empty() { european_cups() } else { cups })
}

impl Session {
    pub(super) fn edit_sizing(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let result = match id {
            "avatar.basis" => self.set_basis(a),
            "avatar.cups" => self.set_cups(a),
            "avatar.cup" => self.choose_cup(a),
            "avatar.weight" => self.set_weight(a),
            "avatar.stature" => self.set_stature(a),
            _ => return self.edit_size_table(id, a),
            "avatar.proportion" => self.set_proportion(a),
            _ => return self.edit_table(id, a),
        };
        Some(result.map(|()| Json::obj().with("measurements", self.measurements_json())))
    }

    fn sized_here(&self) -> Result<(), CommandError> {
        if self.doc.avatar.custom.is_some() {
            return Err(refused(
                "this mannequin was imported from a file, so its measurements are what they are; go back to the built-in one (avatar.builtin) to size it",
            ));
        }
        Ok(())
    }

    /// What a tape reads on the body as it is now, for each detailed measurement.
    fn tapes_now(&mut self) -> [f32; DETAIL_COUNT] {
        let body = self.doc.avatar.body;
        self.ensure_shape().standing.tapes(body).unwrap_or([0.0; DETAIL_COUNT])
    }

    /// The girth under the bust: what was asked, or else what the tape reads.
    pub(super) fn under_bust(&mut self) -> f32 {
        match self.doc.avatar.figure.details[UNDER_BUST] {
            Some(v) => v,
            None => self.tapes_now()[UNDER_BUST],
        }
    }

    /// What the body weighs as it is now, in kilograms.
    pub(super) fn weight(&mut self) -> f32 {
        weight_of(&self.ensure_shape().standing.surface)
    }

    fn set_basis(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        self.sized_here()?;
        if let Some(key) = a.choice("width")? {
            let width = Width::from_key(key).ok_or_else(|| CommandError::bad("unknown width"))?;
            // Under the bust it is then a measurement asked for, from which the bust is a cup.
            if width == Width::UnderBust && self.doc.avatar.figure.details[UNDER_BUST].is_none() {
                let reads = self.under_bust().round();
                let (lo, hi) = DETAILS[UNDER_BUST].limits;
                self.doc.avatar.figure.details[UNDER_BUST] = Some(reads.clamp(lo, hi));
            }
            self.doc.avatar.figure.sizing.width = width;
        }
        if let Some(key) = a.choice("height")? {
            let stature = Stature::from_key(key).ok_or_else(|| CommandError::bad("unknown height"))?;
            self.doc.avatar.figure.sizing.stature = stature;
        }
        if let Some(linked) = a.flag("linked")? {
            self.doc.avatar.figure.sizing.linked = linked;
        }
        Ok(())
    }

    fn set_cups(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        self.sized_here()?;
        self.doc.avatar.figure.sizing.cups = parse_cups(a.text("cups")?.unwrap_or(""))?;
        Ok(())
    }

    fn choose_cup(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        self.sized_here()?;
        let name = a.text("cup")?.unwrap_or("").trim();
        let cups = &self.doc.avatar.figure.sizing.cups;
        let Some(cup) = cups.iter().find(|c| c.name.eq_ignore_ascii_case(name)).cloned() else {
            let names: Vec<&str> = cups.iter().map(|c| c.name.as_str()).collect();
            return Err(CommandError::bad(format!(
                "there is no cup '{name}'; the cups are {}",
                names.join(", ")
            )));
        };
        let (lo, hi) = DETAILS[UNDER_BUST].limits;
        let band = self.under_bust().round().clamp(lo, hi);
        let bust = band + cup.ease;
        if bust > limits::GIRTH.1 {
            return Err(refused(&format!(
                "a {} cup over a band of {band} mm is a bust larger than a mannequin can be",
                cup.name
            )));
        }
        let av = &mut self.doc.avatar;
        av.figure.details[UNDER_BUST] = Some(band);
        av.bust = bust;
        Ok(())
    }

    /// Brings the body to a weight, its girths growing or shrinking together. A body's weight is about
    /// as its girths squared; each try then measures how far that was off, by the secant method.
    fn set_weight(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        self.sized_here()?;
        let want = a.need_number("kg", WEIGHT.0, WEIGHT.1)?;
        let start = self.doc.avatar.clone();
        let girths = |k: f32| {
            let mut av = start.clone();
            let g = limits::GIRTH;
            av.bust = (start.bust * k).clamp(g.0, g.1);
            av.waist = (start.waist * k).clamp(g.0, g.1);
            av.hip = (start.hip * k).clamp(g.0, g.1);
            for (slot, d) in av.figure.details.iter_mut().zip(DETAILS) {
                if d.length && !UPRIGHT.contains(&d.key) {
                    *slot = slot.map(|v| (v * k).clamp(d.limits.0, d.limits.1));
                }
            }
            av
        };
        let mut before = (1.0f32, self.weight());
        let mut k = (want / before.1.max(1.0)).sqrt();
        let mut best = (f32::MAX, start.clone());
        for _ in 0..6 {
            self.doc.avatar = girths(k);
            let now = self.weight();
            if (now - want).abs() < best.0 {
                best = ((now - want).abs(), self.doc.avatar.clone());
            }
            if (now - want).abs() < 0.2 || (now - before.1).abs() < 1e-3 {
                break;
            }
            let next = k + (want - now) * (k - before.0) / (now - before.1);
            before = (k, now);
            k = next.clamp(0.3, 3.0);
        }
        self.doc.avatar = best.1;
        Ok(())
    }

    /// Gives the body its height from the measurement its stature is given by: the whole body grows
    /// or shrinks with it, so its proportions stay.
    fn set_stature(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        self.sized_here()?;
        if let Some(key) = a.choice("basis")? {
            self.doc.avatar.figure.sizing.stature =
                Stature::from_key(key).ok_or_else(|| CommandError::bad("unknown basis"))?;
        }
        let basis = self.doc.avatar.figure.sizing.stature;
        let value = match basis {
            Stature::Total => a.need_number("value", limits::HEIGHT.0, limits::HEIGHT.1)?,
            Stature::Neck => a.need_number("value", 1000.0, 1950.0)?,
            Stature::Inseam => a.need_number("value", 400.0, 1200.0)?,
        };
        match basis {
            Stature::Total => {
                let k = value / self.doc.avatar.height;
                self.doc.avatar.height = value;
                self.details_follow(k, 1.0);
            }
            Stature::Inseam => {
                let k = value / self.doc.avatar.inseam;
                self.grow(k)?;
                self.doc.avatar.inseam = value;
            }
            Stature::Neck => {
                // The height to the neck is then what the body is made to; asked for besides, it would
                // pull against it.
                self.doc.avatar.figure.details[NECK_HEIGHT] = None;
                for _ in 0..3 {
                    let reads = self.tapes_now()[NECK_HEIGHT];
                    if reads <= 0.0 || (reads - value).abs() < 1.0 {
                        break;
                    }
                    self.grow(value / reads)?;
                }
            }
        }
        Ok(())
    }

    /// Shifts the balance between the upper and the lower body, its height kept: the inseam given, the
    /// trunk takes up the rest; the length from the front of the neck to the waist given, the legs give
    /// or take what it gains or loses.
    fn set_proportion(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        self.sized_here()?;
        const FRONT: usize = 24;
        const BACK: usize = 13;
        match (
            a.number("inseam", 400.0, 1200.0)?,
            a.number("front_waist", DETAILS[FRONT].limits.0, DETAILS[FRONT].limits.1)?,
        ) {
            (Some(inseam), None) => {
                let details = &mut self.doc.avatar.figure.details;
                details[FRONT] = None;
                details[BACK] = None;
                self.doc.avatar.inseam = inseam;
            }
            (None, Some(front)) => {
                let reads = self.tapes_now()[FRONT];
                let inseam = self.doc.avatar.inseam - (front - reads);
                if !(400.0..=1200.0).contains(&inseam) {
                    return Err(refused(&format!(
                        "the legs would be {inseam:.0} mm to the crotch, and they can be from 400 to 1200"
                    )));
                }
                self.doc.avatar.inseam = inseam;
                self.ask_detail(FRONT, Some(front));
            }
            _ => {
                return Err(CommandError::bad(
                    "give the inseam or the length from the front of the neck to the waist, one of them",
                ))
            }
        }
        Ok(())
    }

    /// The whole body larger or smaller in height by a share, its legs with it.
    fn grow(&mut self, k: f32) -> Result<(), CommandError> {
        let av = &mut self.doc.avatar;
        let height = av.height * k;
        if !(limits::HEIGHT.0..=limits::HEIGHT.1).contains(&height) {
            return Err(refused(&format!(
                "that would make the mannequin {height:.0} mm tall, and it can be from {} to {} mm",
                limits::HEIGHT.0,
                limits::HEIGHT.1
            )));
        }
        av.height = height;
        av.inseam = (av.inseam * k).clamp(400.0, 1200.0);
        self.details_follow(k, 1.0);
        Ok(())
    }

    /// When the detailed measurements are linked to the overall ones, they grow with them: lengths down
    /// the body with its height, the others with its girths.
    pub(in crate::session) fn details_follow(&mut self, height: f32, girth: f32) {
        let figure = &mut self.doc.avatar.figure;
        if !figure.sizing.linked {
            return;
        }
        for (slot, d) in figure.details.iter_mut().zip(DETAILS).filter(|(_, d)| d.length) {
            let k = if UPRIGHT.contains(&d.key) { height } else { girth };
            *slot = slot.map(|v| (v * k).clamp(d.limits.0, d.limits.1));
        }
    }

    /// A detailed measurement asked for: those that move the body by the same means give way, and under
    /// the bust, when the width is given by it, the bust keeps its cup.
    pub(super) fn ask_detail(&mut self, k: usize, value: Option<f32>) {
        if value.is_some() {
            for &r in cc_core::figure::rivals(k) {
                self.doc.avatar.figure.details[r] = None;
            }
        }
        if k == UNDER_BUST && self.doc.avatar.figure.sizing.width == Width::UnderBust {
            if let Some(v) = value {
                let cup = self.doc.avatar.bust - self.under_bust();
                self.doc.avatar.bust = (v + cup).clamp(limits::GIRTH.0, limits::GIRTH.1);
            }
        }
        self.doc.avatar.figure.details[k] = value;
    }

    /// How the mannequin is sized, for the interface.
    pub(super) fn sizing_json(&mut self) -> Json {
        let sizing = self.doc.avatar.figure.sizing.clone();
        let editable = self.doc.avatar.custom.is_none();
        let mut o = Json::obj()
            .with("width", Json::str(sizing.width.key()))
            .with("stature", Json::str(sizing.stature.key()))
            .with("linked", sizing.linked.into())
            .with("weight", self.weight().into());
        let cup = |c: &Cup| Json::obj().with("name", Json::str(&c.name)).with("ease", c.ease.into());
        o.set("cups", Json::Arr(sizing.cups.iter().map(cup).collect()));
        if editable {
            let ease = self.doc.avatar.bust - self.under_bust();
            if let Some((c, off)) = sizing.cup_of(ease) {
                o.set(
                    "cup",
                    Json::obj()
                        .with("name", Json::str(&c.name))
                        .with("off", off.into())
                        .with("ease", ease.into()),
                );
            }
        }
        o
    }
}
