//! The simulator here is Repackshot's: its own parity scene gives the hashes pinned there.

use cc_core::{base64, json::Json};
use rt_cloth::phys::scene::Scene;
use rt_cloth::{Cloth, ClothSpec};

fn hex(v: &Json) -> u32 {
    u32::from_str_radix(v.as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
}

#[test]
fn the_parity_scene_gives_repackshots_bits() {
    let fixture = Json::parse(include_str!("cloth-drape.json")).unwrap();
    let bytes = |key: &str| base64::decode(fixture.get(key).and_then(Json::as_str).unwrap()).unwrap();
    let list = |key: &str| fixture.get(key).and_then(Json::as_array).unwrap();
    let mut cloth = Cloth::new(&ClothSpec::parse(&bytes("spec")).unwrap());
    let (mut world, _) = Scene::parse(&bytes("scene")).unwrap().build();
    let mut done = 0;
    for (i, steps) in list("steps").iter().enumerate() {
        let steps = steps.as_f64().unwrap() as u32;
        cloth.step(steps - done, Some(&mut world));
        done = steps;
        assert_eq!(cloth.hash(), hex(&list("cloth")[i]), "the cloth after {steps} steps");
        assert_eq!(world.hash(), hex(&list("world")[i]), "the bodies after {steps} steps");
    }
}
