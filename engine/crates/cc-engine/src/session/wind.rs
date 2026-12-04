//! Commands on the wind of the fitting room: controllers that blow on the cloth while it is
//! simulated. Added, changed, copied and removed here; the cloth feels them in `cc_sim::cloth`.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::json::Json;
use cc_core::project::clean_name;
use cc_core::wind::{self, Wind, WindKind, KINDS, MAX_WINDS, REACH};

impl Session {
    /// Sets what one command may change of a controller, checked: its place, its way and its reach.
    fn set_wind(&self, w: &mut Wind, a: &Args<'_>) -> Result<(), CommandError> {
        if let Some(name) = a.text("name")? {
            w.name = clean_name(name);
        }
        w.on = a.flag("on")?.unwrap_or(w.on);
        if let Some(kind) = a.choice("kind")? {
            w.kind = WindKind::from_key(kind)
                .ok_or_else(|| CommandError::bad(format!("there is no kind of wind '{kind}'")))?;
        }
        for (key, v, lo, hi) in w.numbers() {
            *v = a.number(key, lo, hi)?.unwrap_or(*v);
        }
        w.turbulence = a.number("turbulence", 0.0, 100.0)?.unwrap_or(w.turbulence);
        if let Some(word) = a.choice("bound")? {
            // The whole room, or only as far round the controller as the reach says.
            w.reach = (word == "limited").then_some(w.reach.unwrap_or(2000.0));
        }
        if let Some(reach) = a.number("reach", REACH.0, REACH.1)? {
            w.reach = Some(reach);
        }
        if w.reach.is_some_and(|r| r <= 0.0) {
            w.reach = None;
        }
        Ok(())
    }

    fn wind_of(&self, id: cc_core::doc::Id) -> Result<&Wind, CommandError> {
        self.doc
            .wind
            .iter()
            .find(|w| w.id == id)
            .ok_or_else(|| CommandError::not_found("wind controller", id))
    }

    pub(super) fn edit_wind(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "wind.add" => (|| {
                if self.doc.wind.len() >= MAX_WINDS {
                    return Err(CommandError::refused("the room already holds as many winds as it can"));
                }
                let base = self.language.pick("Wind", "Viento");
                let name = if self.doc.wind.is_empty() {
                    base.to_string()
                } else {
                    format!("{base} {}", self.doc.wind.len() + 1)
                };
                let mut w = Wind::new(wind::new_id(&self.doc.wind), &name);
                // Beside where the camera looks from, a little up, blowing towards the mannequin.
                let yaw = (self.seeing.look.camera.yaw + 180.0).to_radians();
                w.at = cc_core::math::v3(yaw.sin() * 1200.0, 1500.0, yaw.cos() * 1200.0);
                w.turn = self.seeing.look.camera.yaw + 180.0;
                self.set_wind(&mut w, a)?;
                let (id, kind) = (w.id, w.kind);
                self.doc.wind.push(w);
                Ok(Json::obj().with("wind", id.into()).with("kind", Json::str(kind.key())))
            })(),
            "wind.update" => (|| {
                let id = a.need_id("wind")?;
                let mut w = self.wind_of(id)?.clone();
                self.set_wind(&mut w, a)?;
                let found = self.doc.wind.iter_mut().find(|w| w.id == id).expect("it was just found");
                *found = w;
                Ok(Json::obj())
            })(),
            "wind.duplicate" => (|| {
                let id = a.need_id("wind")?;
                let mut copy = self.wind_of(id)?.clone();
                if self.doc.wind.len() >= MAX_WINDS {
                    return Err(CommandError::refused("the room already holds as many winds as it can"));
                }
                // Beside the one it came from, with its own name: Wind 2, Wind 3, ...
                copy.id = wind::new_id(&self.doc.wind);
                let number = self.doc.wind.len() + 1;
                copy.name = clean_name(&format!("{} {number}", self.language.pick("Wind", "Viento")));
                copy.at.x += 200.0;
                let id = copy.id;
                self.doc.wind.push(copy);
                Ok(Json::obj().with("wind", id.into()))
            })(),
            "wind.delete" => (|| {
                let ids = a.ids("winds", MAX_WINDS)?;
                let before = self.doc.wind.len();
                let known: Vec<_> = self.doc.wind.iter().map(|w| w.id).collect();
                if let Some(&id) = ids.iter().find(|id| !known.contains(id)) {
                    return Err(CommandError::not_found("wind controller", id));
                }
                self.doc.wind.retain(|w| !ids.contains(&w.id));
                debug_assert_eq!(self.doc.wind.len(), before - ids.len());
                Ok(Json::obj())
            })(),
            _ => return None,
        })
    }

    pub(super) fn query_wind(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let _ = a;
        Some(match id {
            "wind.list" => Ok(Json::obj()
                .with("winds", wind::to_json(&self.doc.wind))
                .with("kinds", Json::Arr(KINDS.iter().map(|k| Json::str(*k)).collect()))),
            _ => return None,
        })
    }
}
