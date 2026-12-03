//! A fabric's behaviour from measurements of the real one: three strips of 220 by 30 mm, cut across, along and
//! on the bias, weighed together, hung over an edge and pulled.

use super::{refused, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, Fabric, Measured};
use cc_core::json::Json;
use cc_core::math::Vec2;
use cc_sim::repackshot::resistances;

const G: f32 = 9.806_65;
/// The strips, in metres: how long, how wide, and how much is left between the clamps that pull them.
const STRIP: (f32, f32, f32) = (0.22, 0.03, 0.20);

/// Bending rigidity, N·m, of a strip that hangs over an edge: it reaches `out` millimetres straight out when
/// `length` of it overhangs. By Peirce's cantilever (1930): the length that bends under its own weight to the
/// angle of its chord.
fn rigidity(out: f32, length: f32, newtons: f32) -> Option<f32> {
    let angle = (out / length).acos();
    if !(0.08..1.5).contains(&angle) {
        return None;
    }
    let bent = length * 0.001 * ((angle * 0.5).cos() / (8.0 * angle.tan())).cbrt();
    Some(newtons * bent.powi(3))
}

/// Stiffness against stretching, N/m, from pairs of elongation (mm) and force (kgf): the line through them all.
fn stiffness(pairs: &[Vec2]) -> f32 {
    let of = |p: &Vec2| (p.x * 0.001 / STRIP.2, p.y * G / STRIP.1);
    let (num, den) = pairs.iter().map(of).fold((0.0, 0.0), |s, (e, f)| (s.0 + e * f, s.1 + e * e));
    num / den
}

impl Session {
    /// Works out how a fabric behaves from its measurements, and gives it to one or makes another.
    pub(super) fn fabric_measured(&mut self, a: &Args<'_>) -> CommandResult {
        let grams = a.need_number("grams", 0.05, 100.0)?;
        let weight = grams / (3.0 * STRIP.0 * STRIP.1);
        if !(limits::FABRIC_WEIGHT.0..=limits::FABRIC_WEIGHT.1).contains(&weight) {
            return Err(refused(format!(
                "three strips of that weight are {weight:.0} g/m², which no fabric is"
            )));
        }
        let thickness = a.need_number("thickness", limits::FABRIC_THICKNESS.0, limits::FABRIC_THICKNESS.1)?;
        let newtons = weight * 0.001 * G;
        let mut bend = [0.0f32; 3];
        let mut pull = [0.0f32; 3];
        for (k, way) in ["weft", "warp", "bias"].into_iter().enumerate() {
            let (out, length) = (
                a.need_number(["weft_contact", "warp_contact", "bias_contact"][k], 1.0, 220.0)?,
                a.need_number(["weft_length", "warp_length", "bias_length"][k], 1.0, 220.0)?,
            );
            bend[k] = rigidity(out, length, newtons)
                .ok_or_else(|| refused(format!("the {way} strip must droop: its length has to be a little more than its contact distance")))?;
            let pairs = a.points(["weft_stretch", "warp_stretch", "bias_stretch"][k], 5)?.unwrap_or_default();
            if pairs.len() < 3 {
                return Err(CommandError::bad(format!(
                    "the {way} strip needs three to five pairs of length and force"
                )));
            }
            if pairs.iter().any(|p| p.x <= 0.0 || p.y <= 0.0) {
                return Err(CommandError::bad("a length and its force have to be more than nothing"));
            }
            pull[k] = stiffness(&pairs);
        }
        // A strip on the bias gives by its threads and by turning them: what is left is the turning.
        let left = 4.0 / pull[2] - 1.0 / pull[0] - 1.0 / pull[1];
        let shear = if left > 1e-6 { 1.0 / left } else { pull[2] };
        let of = |stretch: f32, bend: f32| resistances(&Measured { stretch, shear, bend, damping: 1.0 });
        let (weft, warp) = (of(pull[0], bend[0]), of(pull[1], bend[1]));
        let measured = Measured {
            stretch: (pull[0] * pull[1]).sqrt().clamp(1.0, 1.0e6),
            shear: shear.clamp(0.1, 1.0e6),
            bend: (bend[0] * bend[1]).sqrt().min(1.0),
            damping: 1.0,
        };
        let id = match a.id("fabric")? {
            Some(_) => self.need_fabric(a)?.id,
            None => {
                let id = self.doc.new_id();
                let name = a
                    .text("name")?
                    .map_or(self.language.name("Fabric").to_string(), cc_core::project::clean_name);
                self.doc.fabrics.push(Fabric::new(id, &name));
                id
            }
        };
        let f = self.doc.fabric_mut(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
        (f.weight, f.thickness) = (weight, thickness);
        (f.stretch_weft, f.stretch_warp, f.shear) = (weft[0], warp[0], weft[1]);
        (f.bend_weft, f.bend_warp, f.bend_bias) = (weft[2], warp[2], Some(of(pull[2], bend[2])[2]));
        f.measured = Some(measured);
        Ok(Json::obj()
            .with("fabric", id.into())
            .with("weight", weight.into())
            .with("stretch", Json::Arr(pull.iter().map(|&v| Json::f32(v)).collect()))
            .with("shear", shear.into())
            // In micronewton metres.
            .with("bend", Json::Arr(bend.iter().map(|&v| Json::f32(v * 1.0e6)).collect())))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::production::bench::{id, Bench};
    use super::*;

    const ALL: &str = r#""grams":2.97,"thickness":0.3,"weft_contact":60,"weft_length":80,"warp_contact":70,"warp_length":80,"bias_contact":50,"bias_length":75,"weft_stretch":[[1,0.5],[2,1],[3,1.5]],"warp_stretch":[[1,1],[2,2],[3,3]],"bias_stretch":[[2,0.1],[4,0.2],[6,0.3]]"#;

    #[test]
    fn strips_say_what_the_fabric_is() {
        let mut b = Bench::new();
        let out = b.run("fabric.from-measures", &format!(r#"{{{ALL},"name":"Poplin"}}"#));
        let f = b.doc().fabrics.iter().find(|f| f.id == id(&out, "fabric")).unwrap();
        // 2.97 g over 198 cm² are 150 g/m².
        assert!((f.weight - 150.0).abs() < 0.01 && f.name == "Poplin" && f.thickness == 0.3);
        // 0.5 kgf on 30 mm for half a per cent: 163 N/m over 0.005.
        let pull = out.get("stretch").and_then(Json::as_array).unwrap()[0].as_f32().unwrap();
        assert!((pull - 32_688.8).abs() < 5.0, "{pull}");
        assert!(f.stretch_warp >= f.stretch_weft && f.shear < f.stretch_weft && f.bend_warp > f.bend_weft);
        // Hanging 80 mm out to 60: the chord falls 41.4°, so c = 80 (cos 20.7° / 8 tan 41.4°)^(1/3) = 40.9 mm.
        let bend = out.get("bend").and_then(Json::as_array).unwrap()[0].as_f32().unwrap();
        let wanted = 0.15 * 9.80665 * 0.0409f32.powi(3) * 1e6;
        assert!((bend / wanted - 1.0).abs() < 0.02, "{bend} {wanted}");
        let first = b.doc().fabrics[0].id;
        b.run("fabric.from-measures", &format!(r#"{{{ALL},"fabric":{first}}}"#));
        assert_eq!(b.doc().fabrics.len(), 2);
        let stiff = ALL.replace("\"weft_contact\":60", "\"weft_contact\":80");
        assert!(b.fails("fabric.from-measures", &format!("{{{stiff}}}")).contains("droop"));
        let few = ALL.replace("[[1,1],[2,2],[3,3]]", "[[1,1],[2,2]]");
        assert!(b.fails("fabric.from-measures", &format!("{{{few}}}")).contains("three to five"));
    }
}
