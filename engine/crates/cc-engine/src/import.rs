//! Bringing 3D models made elsewhere into a garment: bodies to dress, and objects to fasten
//! to it (buttons, zipper pulls, buckles).
//!
//! `cc_core::meshio` reads the file; this module makes sense of what it holds: which way is
//! up, what unit it was drawn in, and whether it is what it was brought in as.

use crate::repackshot;
use cc_core::math::{v3, Vec3};
use cc_core::meshio::{self, TriMesh};
use cc_sim::surface::{scan, settle_on_floor, Landmarks, Surface};

/// A body may have this many triangles; more than that slows every drape for no visible gain.
pub const MAX_BODY_TRIANGLES: usize = 600_000;
pub const MAX_PROP_TRIANGLES: usize = 200_000;

pub const UNITS: &[&str] = &["auto", "mm", "cm", "m", "in"];
pub const UP_AXES: &[&str] = &["y", "z"];

fn unit_scale(unit: &str) -> Option<f32> {
    match unit {
        "mm" => Some(1.0),
        "cm" => Some(10.0),
        "m" => Some(1000.0),
        "in" => Some(25.4),
        _ => None,
    }
}

/// Reads a model file and turns it y-up, without scaling it yet.
fn read(name: &str, bytes: &[u8], up: &str, limit: usize) -> Result<TriMesh, String> {
    // A Repackshot project says its unit and its axes itself: it comes as millimetres, y up.
    let project = repackshot::is_project(bytes);
    let mut mesh = if project {
        repackshot::read(bytes)?
    } else {
        meshio::read(name, bytes).map_err(|e| e.to_string())?
    };
    mesh.remove_unused_vertices();
    if mesh.is_empty() {
        return Err("the file holds no surface: there is nothing to import".to_string());
    }
    if mesh.triangles.len() > limit {
        return Err(format!(
            "the model has {} triangles; at most {limit} can be imported here. Simplify it first",
            mesh.triangles.len()
        ));
    }
    if up == "z" && !project {
        // Programs that draw with z up have y pointing into the screen.
        for p in mesh.positions.iter_mut() {
            *p = v3(p.x, p.z, -p.y);
        }
    }
    Ok(mesh)
}

fn scale(mesh: &mut TriMesh, factor: f32) {
    for p in mesh.positions.iter_mut() {
        *p *= factor;
    }
}

/// A body from a file: in millimetres, standing on the floor, centred, and measured.
///
/// With `unit` "auto" the unit is the one that makes the figure between 1.2 and 2.5 metres tall.
pub fn body(name: &str, bytes: &[u8], unit: &str, up: &str) -> Result<(TriMesh, Landmarks), String> {
    let unit = if repackshot::is_project(bytes) { "mm" } else { unit };
    let mut mesh = read(name, bytes, up, MAX_BODY_TRIANGLES)?;
    let (lo, hi) = mesh.bounds();
    let tall = hi.y - lo.y;
    let factor = match unit_scale(unit) {
        Some(f) => f,
        None => [1.0f32, 10.0, 1000.0, 25.4, 100.0]
            .into_iter()
            .find(|f| (1200.0..2500.0).contains(&(tall * f)))
            .ok_or_else(|| format!("the model is {tall:.3} units tall, which is not a person's height in millimetres, centimetres, metres, inches or decimetres. Say which unit it is drawn in, or which axis is up"))?,
    };
    scale(&mut mesh, factor);
    let mut surface = Surface::new(mesh.positions, mesh.triangles);
    settle_on_floor(&mut surface);
    let landmarks = scan(&surface).map_err(|e| e.to_string())?;
    Ok((TriMesh { positions: surface.positions, triangles: surface.triangles }, landmarks))
}

/// An object from a file: in millimetres, around its own centre.
///
/// With `unit` "auto" a model smaller than half a unit across is taken to be in metres, one
/// smaller than five units in centimetres, and anything larger in millimetres.
pub fn object(name: &str, bytes: &[u8], unit: &str, up: &str) -> Result<TriMesh, String> {
    let unit = if repackshot::is_project(bytes) { "mm" } else { unit };
    let mut mesh = read(name, bytes, up, MAX_PROP_TRIANGLES)?;
    let (lo, hi) = mesh.bounds();
    let size = hi - lo;
    let across = size.x.max(size.y).max(size.z);
    if across.is_nan() || across <= 0.0 {
        return Err("the model has no size".to_string());
    }
    let factor = unit_scale(unit).unwrap_or(if across < 0.5 {
        1000.0
    } else if across < 5.0 {
        10.0
    } else {
        1.0
    });
    let centre: Vec3 = (lo + hi) * 0.5;
    for p in mesh.positions.iter_mut() {
        *p = (*p - centre) * factor;
    }
    if across * factor > 3000.0 {
        return Err(format!(
            "the object would be {:.0} mm across; say which unit the file is drawn in",
            across * factor
        ));
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::doc::{Avatar, Body};

    /// The built-in mannequin written out as an OBJ file in the given unit and orientation.
    fn mannequin_obj(per_mm: f32, z_up: bool) -> Vec<u8> {
        let (surface, _) = cc_sim::human::build(&Avatar::preset(Body::Female));
        let mut text = String::new();
        for p in &surface.positions {
            let q = if z_up { v3(p.x, -p.z, p.y) } else { *p };
            text.push_str(&format!("v {} {} {}\n", q.x * per_mm, q.y * per_mm, q.z * per_mm));
        }
        for t in &surface.triangles {
            text.push_str(&format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1));
        }
        text.into_bytes()
    }

    #[test]
    fn a_body_is_recognised_in_any_common_unit_and_orientation() {
        let wanted = cc_sim::human::build(&Avatar::preset(Body::Female)).1;
        for (per_mm, z_up, unit, up) in [
            (1.0, false, "auto", "y"),
            (0.001, false, "auto", "y"),
            (0.1, true, "auto", "z"),
            (1.0 / 25.4, false, "in", "y"),
        ] {
            let (mesh, l) = body("body.obj", &mannequin_obj(per_mm, z_up), unit, up)
                .unwrap_or_else(|e| panic!("{unit} {up}: {e}"));
            assert!((l.height - wanted.height).abs() < 2.0, "{unit} {up}: height {}", l.height);
            assert!(
                (l.bust_girth - wanted.bust_girth).abs() < 6.0
                    && (l.waist_girth - wanted.waist_girth).abs() < 6.0
            );
            let (lo, _) = mesh.bounds();
            assert!(lo.y.abs() < 0.5, "it stands on the floor");
        }
    }

    #[test]
    fn what_is_not_a_body_is_refused_with_a_reason() {
        let cube = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n";
        let e = body("cube.obj", cube, "auto", "y").unwrap_err();
        assert!(e.contains("not a person's height"), "{e}");
        let e = body("cube.obj", cube, "m", "y").unwrap_err();
        assert!(e.contains("does not look like a standing body"), "{e}");
        // Lying down (wrong up axis), a real body is refused too rather than dressed sideways.
        let e = body("body.obj", &mannequin_obj(1.0, true), "mm", "y").unwrap_err();
        assert!(e.contains("lying down"), "{e}");
        assert!(body("empty.obj", b"# nothing\n", "auto", "y").is_err());
    }

    #[test]
    fn an_object_is_centred_and_sized() {
        let cube = b"v 0 0 0\nv 0.02 0 0\nv 0.02 0.02 0\nv 0 0.02 0\nv 0 0 0.004\nv 0.02 0 0.004\nv 0.02 0.02 0.004\nv 0 0.02 0.004\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n";
        let button = object("button.obj", cube, "auto", "y").unwrap();
        let (lo, hi) = button.bounds();
        assert!(
            (hi.x - 10.0).abs() < 1e-3 && (lo.x + 10.0).abs() < 1e-3,
            "a 2 cm button drawn in metres is 20 mm across: {lo:?} {hi:?}"
        );
        assert!((hi.z - 2.0).abs() < 1e-3);
        let as_mm = object("button.obj", cube, "mm", "y").unwrap();
        assert!((as_mm.bounds().1.x - 0.01).abs() < 1e-5);
    }
}
