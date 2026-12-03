//! Final renders, the lights and the studio, the timeline, and what people say of the garment. The data
//! is `cc_core::stage`; light itself is in `trace`.

mod scene;

use super::Session;
use crate::trace::lamps::DOMES;
use cc_core::math::v3;
use cc_core::stage::{Light, LightKind};

/// The ready-made lightings of a render. The first is what a garment has until somebody lights it.
pub const LIGHTINGS: &[&str] =
    &["studio", "three-point", "soft", "contrast", "backlight", "window", "daylight", "evening", "boutique"];

/// The lights of a ready-made lighting.
pub fn lighting(key: &str) -> Vec<Light> {
    let mut out: Vec<Light> = Vec::new();
    let mut add = |name: &str, kind, change: &dyn Fn(&mut Light)| {
        let mut l = Light::new(out.len() as u32 + 1, name, kind);
        change(&mut l);
        out.push(l);
    };
    let dome = |kind: &'static str, strength: f32| {
        move |l: &mut Light| {
            l.surroundings = DOMES.iter().position(|d| *d == kind).unwrap_or(0);
            (l.strength, l.turn, l.tilt) = (strength, 0.0, 0.0);
        }
    };
    // A soft box that looks at the garment's chest from `turn` degrees round and `up` degrees above.
    let panel = |turn: f32, up: f32, far: f32, (w, h): (f32, f32), strength: f32, color: [f32; 3]| {
        move |l: &mut Light| {
            let ((s, c), (sv, cv)) = (turn.to_radians().sin_cos(), up.to_radians().sin_cos());
            l.at = v3(s * cv, sv, c * cv) * far + v3(0.0, 1150.0, 0.0);
            (l.turn, l.tilt) = ((turn + 180.0).rem_euclid(360.0), -up);
            (l.width, l.height, l.strength, l.color) = (w, h, strength, color);
        }
    };
    let white = [1.0; 3];
    use LightKind::{Directional, Dome, Rectangle};
    match key {
        "three-point" => {
            add("Dome", Dome, &dome("soft", 0.22));
            add("Key", Rectangle, &panel(-42.0, 32.0, 2300.0, (800.0, 1100.0), 9.5, white));
            add("Fill", Rectangle, &panel(55.0, 12.0, 2600.0, (1300.0, 1600.0), 3.2, white));
            add("Rim", Rectangle, &panel(160.0, 38.0, 2400.0, (500.0, 1300.0), 10.0, white));
        }
        "soft" => add("Dome", Dome, &dome("soft", 0.92)),
        "contrast" => {
            add("Dome", Dome, &dome("soft", 0.06));
            add("Key", Rectangle, &panel(-78.0, 20.0, 2000.0, (450.0, 1300.0), 12.0, white));
            add("Rim", Rectangle, &panel(118.0, 16.0, 2400.0, (300.0, 1500.0), 6.0, white));
        }
        "backlight" => {
            add("Dome", Dome, &dome("soft", 0.38));
            add("Left rim", Rectangle, &panel(150.0, 18.0, 2200.0, (500.0, 1800.0), 13.0, white));
            add("Right rim", Rectangle, &panel(-150.0, 18.0, 2200.0, (500.0, 1800.0), 13.0, white));
        }
        "window" => add("Dome", Dome, &dome("window", 1.0)),
        "daylight" => {
            add("Sky", Dome, &dome("daylight", 0.62));
            add("Sun", Directional, &|l| {
                (l.turn, l.tilt, l.strength, l.color) = (142.0, -42.0, 1.5, [1.0, 0.97, 0.90])
            });
        }
        "evening" => add("Dome", Dome, &dome("evening", 1.25)),
        "boutique" => add("Dome", Dome, &dome("boutique", 1.35)),
        // The low contrast of a studio.
        _ => {
            add("Dome", Dome, &dome("studio", 0.72));
            add("Key", Rectangle, &panel(-38.0, 30.0, 2400.0, (800.0, 1100.0), 9.0, white));
        }
    }
    out
}

impl Session {
    /// The lights a render is made with.
    pub fn lighting(&self) -> Vec<Light> {
        let stage = &self.doc.stage;
        if stage.lights.is_empty() && !stage.dark {
            lighting(LIGHTINGS[0])
        } else {
            stage.lights.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::film::{Develop, Film};
    use crate::trace::Frame;
    use cc_core::json::Json;

    #[test]
    #[ignore]
    fn look_at_it() {
        let mut s = Session::new();
        let run = |s: &mut Session, id: &str, args: &str| s.execute(id, &Json::parse(args).unwrap()).unwrap();
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.to_string());
        run(&mut s, "block.add", &format!(r#"{{"block":"{}"}}"#, env("BLOCK", "t-shirt")));
        let f = s.doc().fabrics[0].id;
        run(
            &mut s,
            "fabric.apply-preset",
            &format!(r#"{{"fabric":{f},"preset":"{}","look":true}}"#, env("FABRIC", "cotton")),
        );
        run(&mut s, "sim.drape", r#"{"max_frames":400}"#);
        let (w, h): (u32, u32) = (env("W", "600").parse().unwrap(), env("H", "800").parse().unwrap());
        let mut cam = s.look().camera;
        cam.yaw = env("YAW", "28").parse().unwrap();
        cam.distance = env("DIST", "4200").parse().unwrap();
        cam.target.y = env("TY", "950").parse().unwrap();
        cam.target.x = env("TX", "0").parse().unwrap();
        cam.target.z = env("TZ", "0").parse().unwrap();
        s.doc.stage.lights = lighting(&env("LIGHT", "studio"));
        s.doc.stage.studio.smooth = env("SMOOTH", "2").parse().unwrap();
        let t = std::time::Instant::now();
        let scene = s.trace_scene(cam, Frame::whole(w, h), None);
        println!("scene {} triangles in {:?}", scene.triangles.len(), t.elapsed());
        let spp: u32 = env("SPP", "32").parse().unwrap();
        let t = std::time::Instant::now();
        let mut film = Film::new(w, h);
        let rows = 16;
        let next = std::sync::atomic::AtomicU32::new(0);
        let done = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|sc| {
            for _ in 0..8 {
                sc.spawn(|| loop {
                    let y = next.fetch_add(rows, std::sync::atomic::Ordering::Relaxed);
                    if y >= h {
                        break;
                    }
                    let mut out = Vec::new();
                    let r = (0, y, w, rows.min(h - y));
                    scene.tile(r, 0, spp, &mut out);
                    done.lock().unwrap().push((r, out));
                });
            }
        });
        for (r, out) in done.into_inner().unwrap() {
            assert!(film.add(r, spp, &out));
        }
        println!("traced in {:?}, noise {}", t.elapsed(), film.noise((0, 0, w, h)));
        let t = std::time::Instant::now();
        let clean = env("CLEAN", "1").parse().unwrap();
        let px = film.develop(&Develop { clean, ..Develop::default() });
        println!("developed in {:?}", t.elapsed());
        std::fs::write(env("OUT", "../../../out/render.png"), crate::png::encode(w, h, 4, &px)).unwrap();
    }
}
