use super::*;
use crate::cloth::Cloth;
use cc_core::doc::{rectangle_points, Cutting, Pattern, Pin, Placement, Point, Solver};
use cc_core::ware::{Tie as Thread, Ware};

/// A sheet, its sides along the room's x and, lying, z.
fn sheet(doc: &mut Document, w: f32, h: f32, lying: bool, height: f32) -> Id {
    let points = rectangle_points(w, h)
        .into_iter()
        .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
        .collect();
    let (id, fabric) = (doc.new_id(), doc.fabrics[0].id);
    doc.patterns.push(Pattern {
        id,
        name: "Sheet".into(),
        points,
        position: Vec2::ZERO,
        rotation: 0.0,
        fabric,
        placement: Placement {
            origin: v3(0.0, height, 0.0),
            yaw: 0.0,
            pitch: if lying { -90.0 } else { 0.0 },
            roll: 0.0,
            radius: 0.0,
        },
        particle_distance: None,
        layer: 0,
        frozen: false,
        cutting: Cutting::default(),
        inner: Vec::new(),
    });
    id
}

/// A box with its middle at a place.
fn block(doc: &mut Document, half: Vec3, at: Vec3, ware: Ware) -> Id {
    let corner = |i: u32| {
        let s = |bit: u32| if i >> bit & 1 == 1 { 1.0 } else { -1.0 };
        v3(half.x * s(0), half.y * s(1), half.z * s(2))
    };
    let faces = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    let mesh = TriMesh {
        positions: (0..8).map(corner).collect(),
        triangles: faces.iter().flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]]).collect(),
    };
    let id = doc.new_id();
    doc.props.push(Prop {
        id,
        name: "Block".into(),
        mesh: Arc::new(mesh),
        color: [0.5; 3],
        origin: at,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        scale: 1.0,
        attach: None,
        ware,
    });
    id
}

fn both(test: impl Fn(Solver)) {
    test(Solver::Looma);
    test(Solver::Repackshot);
}

#[test]
fn cloth_lies_on_a_still_object_and_falls_past_one_that_is_off() {
    both(|solver| {
        for (motion, rests) in [(Motion::Still, true), (Motion::Off, false)] {
            let mut doc = Document::new();
            (doc.sim.solver, doc.sim.particle_distance) = (solver, 20.0);
            sheet(&mut doc, 200.0, 200.0, true, 330.0);
            let ware = Ware { motion, gap: 2.0, ..Ware::default() };
            let id = block(&mut doc, v3(70.0, 100.0, 70.0), v3(0.0, 200.0, 0.0), ware);
            let mut cloth = Cloth::build(&doc).unwrap();
            for _ in 0..150 {
                cloth.step(&doc, None);
            }
            let p = cloth.positions_mm();
            let over: Vec<f32> =
                p.iter().filter(|p| p.x.abs() < 45.0 && p.z.abs() < 45.0).map(|p| p.y).collect();
            assert!(over.len() > 8, "{} points", over.len());
            for y in over {
                if rests {
                    assert!((300.5..304.5).contains(&y), "{solver:?}: a point over the block is at {y}");
                } else {
                    assert!(y < 30.0, "{solver:?}: a point is at {y} with nothing under it");
                }
            }
            // A still one stays; one that is off is not simulated at all.
            assert_eq!(cloth.object_frame(id).map(|f| f.origin), rests.then_some(v3(0.0, 200.0, 0.0)));
        }
    });
}

#[test]
fn a_small_object_is_felt_between_the_points_of_the_mesh() {
    // A rod 12 mm across under a mesh of 40 mm, and no point of it above the rod.
    let mut doc = Document::new();
    doc.sim.particle_distance = 40.0;
    sheet(&mut doc, 200.0, 200.0, true, 130.0);
    let ware = Ware { motion: Motion::Still, ..Ware::default() };
    block(&mut doc, v3(6.0, 6.0, 200.0), v3(0.0, 100.0, 0.0), ware);
    let mut cloth = Cloth::build(&doc).unwrap();
    for _ in 0..90 {
        cloth.step(&doc, None);
    }
    let highest = cloth.positions_mm().iter().map(|p| p.y).fold(0.0, f32::max);
    assert!(highest > 85.0, "the sheet hangs over the rod, its highest point at {highest}");
}

#[test]
fn a_free_object_falls_to_the_floor_and_rests_there() {
    both(|solver| {
        let mut doc = Document::new();
        doc.sim.solver = solver;
        sheet(&mut doc, 60.0, 60.0, true, 20.0);
        let ware = Ware { motion: Motion::Free, weight: 40.0, ..Ware::default() };
        let id = block(&mut doc, v3(20.0, 10.0, 15.0), v3(300.0, 400.0, 0.0), ware);
        let mut cloth = Cloth::build(&doc).unwrap();
        for _ in 0..6 {
            cloth.step(&doc, None);
        }
        let fallen = 400.0 - cloth.object_frame(id).unwrap().origin.y;
        assert!((38.0..56.0).contains(&fallen), "{solver:?}: fell {fallen} mm in 0.1 s");
        for _ in 0..180 {
            cloth.step(&doc, None);
        }
        let f = cloth.object_frame(id).unwrap();
        assert!((f.origin.y - 10.0).abs() < 0.6, "{solver:?}: it rests at {}", f.origin.y);
        assert!(f.y.y > 0.999, "{solver:?}: it lies flat");
        // Where it ended is kept with the drape, and comes back.
        let drape = cloth.drape();
        assert_eq!(drape.objects.len(), 1);
        let mut again = Cloth::build(&doc).unwrap();
        assert!(again.hang(&drape));
        assert!(again.object_frame(id).unwrap().origin.distance(f.origin) < 0.01);
    });
}

#[test]
fn an_object_hangs_by_its_threads_and_draws_the_cloth_down() {
    both(|solver| {
        let lowest = |weight: f32| {
            let mut doc = Document::new();
            (doc.sim.solver, doc.sim.particle_distance) = (solver, 20.0);
            let cloth = sheet(&mut doc, 160.0, 300.0, false, 1000.0);
            for x in [-80.0, 0.0, 80.0] {
                let (id, at) = (doc.new_id(), cc_core::math::v2(x, 150.0));
                doc.pins.push(Pin { id, pattern: cloth, at, to: v3(x, 1150.0, 0.0) });
            }
            let tie = Thread {
                id: doc.new_id(),
                at: v3(0.0, 10.0, 0.0),
                pattern: cloth,
                on: cc_core::math::v2(0.0, -140.0),
                thread: 5.0,
            };
            let ware = Ware { motion: Motion::Free, weight, ties: vec![tie], ..Ware::default() };
            let id = block(&mut doc, v3(15.0, 10.0, 4.0), v3(0.0, 820.0, 0.0), ware);
            let mut cloth = Cloth::build(&doc).unwrap();
            for _ in 0..300 {
                cloth.step(&doc, None);
            }
            let f = cloth.object_frame(id).unwrap();
            let top = f.apply(v3(0.0, 10.0, 0.0));
            let held = cloth.positions_mm().iter().map(|p| p.distance(top)).fold(f32::INFINITY, f32::min);
            assert!(held < 25.0, "{solver:?}: {weight} g hang {held} mm from the cloth");
            assert!((700.0..880.0).contains(&f.origin.y), "{solver:?}: {weight} g hang at {}", f.origin.y);
            f.origin.y
        };
        let (light, heavy) = (lowest(2.0), lowest(60.0));
        assert!(heavy < light - 0.3, "{solver:?}: 2 g hang at {light} and 60 g at {heavy}");
    });
}

#[test]
fn what_is_fastened_flat_weighs_on_the_cloth_there() {
    let mut doc = Document::new();
    let piece = sheet(&mut doc, 300.0, 300.0, true, 500.0);
    let ware = Ware { motion: Motion::Free, weight: 25.0, ..Ware::default() };
    let id = block(&mut doc, v3(10.0, 10.0, 2.0), Vec3::ZERO, ware);
    doc.prop_mut(id).unwrap().attach =
        Some(cc_core::doc::Attach { pattern: piece, at: cc_core::math::v2(20.0, 0.0), lift: 1.0 });
    let meshes = crate::mesh::mesh_document(&doc).unwrap();
    let put = loads(&doc, piece, &meshes[0]);
    let sum: f32 = put.iter().map(|l| l.1).sum();
    assert!((sum - 0.025).abs() < 1e-5, "{sum} kg");
    assert!(put.iter().all(|l| meshes[0].points[l.0 as usize].distance(cc_core::math::v2(20.0, 0.0)) < 40.0));
    doc.prop_mut(id).unwrap().ware.motion = Motion::Off;
    assert!(loads(&doc, piece, &meshes[0]).is_empty());
}

#[test]
fn a_group_is_one_body() {
    let mut doc = Document::new();
    sheet(&mut doc, 60.0, 60.0, true, 20.0);
    let ware = || Ware { motion: Motion::Free, weight: 10.0, ..Ware::default() };
    let a = block(&mut doc, v3(10.0, 5.0, 10.0), v3(300.0, 100.0, 0.0), ware());
    let b = block(&mut doc, v3(10.0, 5.0, 10.0), v3(340.0, 120.0, 0.0), ware());
    for id in [a, b] {
        doc.prop_mut(id).unwrap().ware.group = Some(a);
    }
    let mut cloth = Cloth::build(&doc).unwrap();
    assert_eq!(cloth.objects.bodies.len(), 1);
    for _ in 0..120 {
        cloth.step(&doc, None);
    }
    let (p, q) = (cloth.object_frame(a).unwrap(), cloth.object_frame(b).unwrap());
    assert!(p.origin.y < 30.0 && (p.origin.distance(q.origin) - 2000f32.sqrt()).abs() < 0.01);
}
