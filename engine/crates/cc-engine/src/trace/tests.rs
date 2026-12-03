use super::film::{Develop, Film};
use super::lamps::{Shape, Source};
use super::*;
use crate::render::Material;

const SIZE: u32 = 64;

fn camera() -> Camera {
    Camera { target: v3(0.0, 500.0, 0.0), yaw: 0.0, pitch: 0.0, distance: 3000.0, fov: 30.0, parallel: false }
}

/// A flat square, its middle at `at`, facing along z.
fn square(at: Vec3, half: f32) -> (Vec<Point>, Vec<[u32; 3]>) {
    let point =
        |x: f32, y: f32| Point { at: at + v3(x, y, 0.0), normal: Vec3::Z, flat: cc_core::math::v2(x, y) };
    (
        vec![point(-half, -half), point(half, -half), point(half, half), point(-half, half)],
        vec![[0, 1, 2], [0, 2, 3]],
    )
}

fn grey(color: f32) -> Stuff {
    Stuff::Plain(Plain { color: [color; 3], roughness: 1.0, metal: false, alpha: 1.0 })
}

fn even() -> Dome {
    // A picture of one brightness all round: what it gives can be worked out by hand.
    let one =
        super::lamps::DomePicture { width: 2, height: 1, rgbe: vec![128, 128, 128, 129, 128, 128, 128, 129] };
    Dome::new(&[(Source::Picture(&one), 0.0, [1.0; 3])])
}

fn scene(stuff: Stuff, dome: Dome) -> Scene {
    let mut s = Scene::empty(camera(), Frame::whole(SIZE, SIZE));
    let (points, triangles) = square(v3(0.0, 500.0, 0.0), 300.0);
    s.add(stuff, &points, &triangles);
    (s.dome, s.floor) = (dome, false);
    s.prepare();
    s
}

fn film(s: &Scene, samples: u32) -> Film {
    let mut film = Film::new(s.frame.w, s.frame.h);
    let all = (0, 0, s.frame.w, s.frame.h);
    let mut out = Vec::new();
    s.tile(all, 0, samples, &mut out);
    assert!(film.add(all, samples, &out));
    film
}

/// The mean colour the render gives in the middle of the picture.
fn middle(s: &Scene, samples: u32) -> f32 {
    let mut out = Vec::new();
    s.tile((SIZE / 2 - 4, SIZE / 2 - 4, 8, 8), 0, samples, &mut out);
    out.chunks_exact(CHANNELS).map(|p| p[0]).sum::<f32>() / (64 * samples) as f32
}

#[test]
fn a_grey_square_under_an_even_sky_is_its_own_grey() {
    // Whatever falls on it comes from everywhere alike: it sends back its share of it, and a little
    // shine on top.
    for color in [0.2, 0.5, 0.8] {
        let l = middle(&scene(grey(color), even()), 64);
        assert!(l > color * 0.95 && l < color + 0.06, "{color} gives {l}");
    }
}

#[test]
fn lamps_found_by_chance_and_lamps_looked_for_give_the_same() {
    // A large lamp near a shiny surface is the hard case: both ways find it.
    let mut s = scene(
        Stuff::Plain(Plain { color: [0.5; 3], roughness: 0.35, metal: false, alpha: 1.0 }),
        Dome::new(&[]),
    );
    let lamp = |seen| Lamp {
        at: v3(0.0, 500.0, 900.0),
        shape: Shape::Rectangle(v3(0.0, 350.0, 0.0), v3(350.0, 0.0, 0.0)),
        power: [1.0; 3],
        seen,
    };
    // Seen from between the lamp and the square.
    s.camera = Camera { distance: 800.0, yaw: 50.0, ..camera() };
    s.lamps = vec![lamp(false)];
    s.brightest = 1e9;
    let both = middle(&s, 256);
    s.bounces = 0;
    let looked_for = middle(&s, 256);
    s.bounces = 1;
    assert!(both > looked_for, "{both} {looked_for}");
    let more = {
        s.lights = 4;
        middle(&s, 256)
    };
    assert!((both / more - 1.0).abs() < 0.03, "{both} {more}");
    // Without a lamp there is no light at all.
    s.lamps.clear();
    assert_eq!(middle(&s, 4), 0.0);
}

#[test]
fn the_floor_keeps_the_shadow_and_nothing_else() {
    let mut s = scene(grey(0.5), Dome::new(&[]));
    s.floor = true;
    s.camera = Camera { pitch: 35.0, target: v3(0.0, 100.0, 0.0), ..camera() };
    s.lamps =
        vec![Lamp { at: v3(0.0, 900.0, 1500.0), shape: Shape::Sphere(30.0), power: [4.0; 3], seen: false }];
    let f = film(&s, 8);
    let clear = f.develop(&Develop { background: None, ..Develop::default() });
    let alpha = |x: u32, y: u32| clear[((y * SIZE + x) * 4 + 3) as usize];
    let at = |p: Vec3| {
        let (x, y, _) = s.camera.project(p, SIZE as f32, SIZE as f32);
        (x as u32, y as u32)
    };
    // Behind the square, where the lamp does not reach, and in front, where it does.
    let (x, y) = at(v3(420.0, 0.0, -800.0));
    let shadow = clear[((y * SIZE + x) * 4) as usize..][..3].to_vec();
    assert!(alpha(x, y) > 150 && shadow == [0, 0, 0], "{} {shadow:?}", alpha(x, y));
    let (x, y) = at(v3(0.0, 0.0, 500.0));
    assert_eq!(alpha(x, y), 0);
    // On a background, what is not in the shadow is the background, to the last bit.
    let on =
        f.develop(&Develop { background: Some(([0.2, 0.4, 0.6], [0.2, 0.4, 0.6])), ..Develop::default() });
    assert_eq!(on[((y * SIZE + x) * 4) as usize..][..4], [51, 102, 153, 255]);
}

#[test]
fn a_tile_is_the_same_whoever_draws_it() {
    let s = scene(grey(0.6), Dome::new(&[(Source::Ready(0), 0.0, [1.0; 3])]));
    let (mut whole, mut part) = (Vec::new(), Vec::new());
    s.tile((0, 0, SIZE, SIZE), 0, 4, &mut whole);
    s.tile((20, 30, 8, 4), 0, 4, &mut part);
    let from = ((30 * SIZE + 20) as usize) * CHANNELS;
    assert_eq!(part[..8 * CHANNELS], whole[from..from + 8 * CHANNELS]);
    // A film fed in two goes is developed as one fed at once.
    let mut again = Film::new(SIZE, SIZE);
    for (y, count) in [(0, 32), (32, 32)] {
        s.tile((0, y, SIZE, count), 0, 4, &mut part);
        assert!(again.add((0, y, SIZE, count), 4, &part));
    }
    assert_eq!(again.develop(&Develop::default()), film(&s, 4).develop(&Develop::default()));
    assert!(!again.add((60, 0, 8, 4), 4, &part[..32 * CHANNELS]), "it would not fit");
    // A region is that part of the whole picture.
    let mut region = scene(grey(0.6), Dome::new(&[(Source::Ready(0), 0.0, [1.0; 3])]));
    region.frame = Frame { x: 20, y: 30, w: 8, h: 4, ..Frame::whole(SIZE, SIZE) };
    region.tile((0, 0, 8, 4), 0, 4, &mut part);
    assert_eq!(part[..8 * CHANNELS], whole[from..from + 8 * CHANNELS]);
}

#[test]
fn the_noise_goes_down_with_samples_and_the_filter_takes_most_of_the_rest() {
    let s = scene(grey(0.6), Dome::new(&[(Source::Ready(2), 0.0, [1.0; 3])]));
    let all = (16, 16, 32, 32);
    let (few, many) = (film(&s, 8), film(&s, 128));
    assert!(few.noise(all) > 2.0 * many.noise(all), "{} {}", few.noise(all), many.noise(all));
    let off = |clean: f32| {
        let o = Develop { clean, ..Develop::default() };
        let (a, b) = (few.develop(&o), film(&s, 512).develop(&Develop { clean: 0.0, ..o }));
        let inside = |i: usize| (18..46).contains(&(i / 4 % 64)) && (18..46).contains(&(i / 256));
        a.iter()
            .zip(&b)
            .enumerate()
            .filter(|(i, _)| inside(*i))
            .map(|(_, (a, b))| a.abs_diff(*b) as f32)
            .sum::<f32>()
    };
    assert!(off(1.0) < 0.5 * off(0.0), "{} {}", off(1.0), off(0.0));
}

#[test]
fn a_section_hides_from_the_camera_or_from_the_light_too() {
    // A lid over the square stops the only lamp, straight above and in front.
    let make = |all| {
        let mut s = scene(grey(0.5), Dome::new(&[]));
        let (points, triangles) = square(v3(0.0, 500.0, 200.0), 900.0);
        s.add(grey(0.5), &points, &triangles);
        s.prepare();
        s.lamps = vec![Lamp {
            at: v3(0.0, 500.0, 2000.0),
            shape: Shape::Sphere(50.0),
            power: [4.0; 3],
            seen: false,
        }];
        s.bounces = 0;
        s.cut = Some((v3(0.0, 0.0, 100.0), Vec3::Z, all));
        middle(&s, 8)
    };
    assert_eq!(make(false), 0.0);
    assert!(make(true) > 0.1);
}

#[test]
fn the_lens_blurs_what_is_not_in_focus_and_stretches() {
    let wide = |change: &dyn Fn(&mut Scene)| {
        let mut s = scene(grey(0.5), even());
        change(&mut s);
        let mut out = Vec::new();
        s.tile((0, SIZE / 2, SIZE, 1), 0, 32, &mut out);
        out.chunks_exact(CHANNELS).map(|p| p[3] / 32.0).collect::<Vec<f32>>()
    };
    let part = |l: &[f32]| l.iter().filter(|a| **a > 0.05 && **a < 0.95).count();
    let sharp = wide(&|_| {});
    assert!(part(&sharp) <= 2);
    assert!(part(&wide(&|s| (s.lens.opening, s.lens.focus) = (60.0, 3000.0))) <= 2, "in focus");
    assert!(part(&wide(&|s| (s.lens.opening, s.lens.focus) = (60.0, 1200.0))) > 6, "out of focus");
    let count = |l: &[f32]| l.iter().sum::<f32>();
    assert!((count(&wide(&|s| s.lens.stretch.0 = 1.5)) / count(&sharp) - 1.5).abs() < 0.05);
    assert_eq!(count(&wide(&|s| s.lens.near = 3100.0)), 0.0);
    assert_eq!(count(&wide(&|s| s.lens.far = 2900.0)), 0.0);
    // All round: the square, in front, is a small thing in the middle.
    let round = wide(&|s| s.lens.panorama = true);
    assert!(count(&round) < 4.0 && round[SIZE as usize / 2] > 0.5, "{round:?}");
    // What is picked to be in focus is as far as it is.
    let s = scene(grey(0.5), even());
    let (far, at) = s.pick(0.5, 0.5).unwrap();
    assert!((far - 3000.0).abs() < 0.1 && at.distance(v3(0.0, 500.0, 0.0)) < 0.1);
    assert!(s.pick(0.01, 0.01).is_none());
}

#[test]
fn thin_cloth_is_seen_through_and_seams_are_seen() {
    let look = || Material { weave: 1, threads_per_mm: 4.0, ..Material::flat([0.8; 3]) };
    let cover = |weight: f32| {
        let s = scene(Stuff::Cloth(Box::new(Cloth { look: look(), weight, alpha: 1.0 })), even());
        let mut out = Vec::new();
        s.tile((28, 28, 8, 8), 0, 32, &mut out);
        out.chunks_exact(CHANNELS).map(|p| p[3]).sum::<f32>() / (64.0 * 32.0)
    };
    assert!((0.6..0.85).contains(&cover(40.0)) && cover(200.0) == 1.0, "{}", cover(40.0));
    let mut s = scene(Stuff::Cloth(Box::new(Cloth { look: look(), weight: 200.0, alpha: 1.0 })), even());
    s.camera.distance = 60.0;
    let plain = middle(&s, 32);
    // The side both triangles share.
    s.triangles[0].sewn = 4;
    s.triangles[1].sewn = 1;
    assert!(middle(&s, 32) < plain * 0.97);
}
