//! The poses and movements every garment starts with: this project's own, as angles of the joints of
//! `cc_core::figure`.

use cc_core::figure::{joint_index, Beat, Motion, Pose};

type Turns = &'static [(&'static str, [f32; 3])];

/// A pose: what both sides do alike, and what is of one side or the middle.
struct Preset {
    key: &'static str,
    title: (&'static str, &'static str),
    /// Joints of the left side without its prefix: both sides do this.
    both: Turns,
    own: Turns,
}

const PRESETS: &[Preset] = &[
    Preset { key: "standing", title: ("Standing", "De pie"), both: &[], own: &[] },
    Preset { key: "a", title: ("A pose", "Pose en A"), both: &[("elbow", [-44.0, 0.0, 0.0])], own: &[] },
    Preset {
        key: "t",
        title: ("T pose", "Pose en T"),
        both: &[("collar", [0.0, 5.0, 0.0]), ("shoulder", [0.0, 43.0, 0.0]), ("elbow", [-45.0, 0.0, 0.0])],
        own: &[],
    },
    Preset {
        key: "arms-down",
        title: ("Arms down", "Brazos abajo"),
        both: &[("shoulder", [0.0, -33.0, 0.0]), ("elbow", [-30.0, 0.0, 0.0]), ("thigh", [0.0, -3.0, 0.0])],
        own: &[],
    },
    Preset {
        key: "arms-forward",
        title: ("Arms forward", "Brazos al frente"),
        both: &[("shoulder", [80.0, -35.0, 0.0]), ("elbow", [-44.0, 0.0, 0.0])],
        own: &[],
    },
    Preset {
        key: "arms-up",
        title: ("Arms up", "Brazos arriba"),
        both: &[("collar", [0.0, 28.0, 0.0]), ("shoulder", [0.0, 84.0, 0.0]), ("elbow", [-40.0, 0.0, 0.0])],
        own: &[],
    },
    Preset {
        key: "hands-on-hips",
        title: ("Hands on hips", "Manos en la cadera"),
        both: &[
            ("shoulder", [-14.0, 1.0, -50.0]),
            ("elbow", [45.0, 0.0, 0.0]),
            ("wrist", [-30.0, 0.0, 0.0]),
            ("thigh", [0.0, 4.0, 0.0]),
        ],
        own: &[],
    },
    Preset {
        key: "relaxed",
        title: ("Weight on one leg", "Peso en una pierna"),
        both: &[("shoulder", [0.0, -30.0, 0.0]), ("elbow", [-25.0, 0.0, 0.0])],
        own: &[
            ("hips", [0.0, 5.0, 0.0]),
            ("waist", [0.0, -5.0, 0.0]),
            ("chest", [0.0, -4.0, 4.0]),
            ("left-thigh", [2.0, 6.0, 0.0]),
            ("right-thigh", [14.0, 2.0, 10.0]),
            ("right-knee", [24.0, 0.0, 0.0]),
            ("right-ankle", [-4.0, 0.0, 0.0]),
            ("head", [0.0, 3.0, 8.0]),
        ],
    },
    Preset { key: "walking", title: ("Walking", "Caminando"), both: &[], own: &WALK[0] },
    Preset {
        key: "sitting",
        title: ("Sitting", "Sentada"),
        both: &[
            ("thigh", [84.0, 2.0, 0.0]),
            ("knee", [86.0, 0.0, 0.0]),
            ("shoulder", [18.0, -30.0, 0.0]),
            ("elbow", [18.0, 0.0, 0.0]),
        ],
        own: &[("waist", [4.0, 0.0, 0.0])],
    },
    Preset {
        key: "squatting",
        title: ("Bending the knees", "Flexionando las rodillas"),
        both: &[
            ("thigh", [62.0, 10.0, 8.0]),
            ("knee", [76.0, 0.0, 0.0]),
            ("ankle", [22.0, 0.0, 0.0]),
            ("shoulder", [62.0, -33.0, 0.0]),
            ("elbow", [-30.0, 0.0, 0.0]),
        ],
        own: &[("hips", [8.0, 0.0, 0.0]), ("waist", [14.0, 0.0, 0.0])],
    },
];

/// Half a walk, from the left foot's landing to the right one's; the other half is its mirror image.
const WALK: [[(&str, [f32; 3]); 14]; 2] = [
    [
        ("hips", [0.0, 0.0, -7.0]),
        ("chest", [2.0, 0.0, 9.0]),
        ("head", [0.0, 0.0, -2.0]),
        ("left-thigh", [26.0, -2.0, 0.0]),
        ("left-knee", [4.0, 0.0, 0.0]),
        ("left-ankle", [12.0, 0.0, 0.0]),
        ("right-thigh", [-18.0, -2.0, 0.0]),
        ("right-knee", [12.0, 0.0, 0.0]),
        ("right-ankle", [-14.0, 0.0, 0.0]),
        ("right-toes", [26.0, 0.0, 0.0]),
        ("left-shoulder", [-22.0, -33.0, 0.0]),
        ("left-elbow", [-28.0, 0.0, 0.0]),
        ("right-shoulder", [20.0, -33.0, 0.0]),
        ("right-elbow", [-14.0, 0.0, 0.0]),
    ],
    [
        ("hips", [0.0, 3.0, 0.0]),
        ("chest", [2.0, -2.0, 0.0]),
        ("head", [0.0, 0.0, 0.0]),
        ("left-thigh", [2.0, 2.0, 0.0]),
        ("left-knee", [6.0, 0.0, 0.0]),
        ("left-ankle", [4.0, 0.0, 0.0]),
        ("right-thigh", [22.0, -2.0, 0.0]),
        ("right-knee", [58.0, 0.0, 0.0]),
        ("right-ankle", [0.0, 0.0, 0.0]),
        ("right-toes", [0.0, 0.0, 0.0]),
        ("left-shoulder", [-2.0, -33.0, 0.0]),
        ("left-elbow", [-24.0, 0.0, 0.0]),
        ("right-shoulder", [2.0, -33.0, 0.0]),
        ("right-elbow", [-24.0, 0.0, 0.0]),
    ],
];

pub const KEYS: &[&str] = &{
    let mut keys = [""; PRESETS.len()];
    let mut i = 0;
    while i < PRESETS.len() {
        keys[i] = PRESETS[i].key;
        i += 1;
    }
    keys
};

pub const MOTIONS: &[&str] = &["walk", "turn", "arms"];

/// Names of `MOTIONS`, in English and Spanish.
pub const MOTION_TITLES: &[(&str, &str)] =
    &[("Walk", "Caminar"), ("Turn round", "Girar"), ("Raise the arms", "Levantar los brazos")];

fn of(turns: Turns, prefix: &str, pose: &mut Pose) {
    for (key, turn) in turns {
        let joint = joint_index(&format!("{prefix}{key}")).expect("a pose names joints there are");
        pose.set(joint, *turn);
    }
}

pub fn preset(key: &str) -> Option<Pose> {
    let preset = PRESETS.iter().find(|p| p.key == key)?;
    let mut pose = Pose::default();
    of(preset.both, "left-", &mut pose);
    of(preset.both, "right-", &mut pose);
    of(preset.own, "", &mut pose);
    Some(pose)
}

/// Every pose's key and titles.
pub fn titles() -> impl Iterator<Item = (&'static str, (&'static str, &'static str))> {
    PRESETS.iter().map(|p| (p.key, p.title))
}

/// A movement, and the pose it starts from is its last one.
pub fn motion(key: &str) -> Option<Motion> {
    let beat = |pose: Pose, seconds: f32| Beat { pose, seconds };
    let step = |k: usize| {
        let mut pose = Pose::default();
        of(
            match k {
                0 => &WALK[0],
                _ => &WALK[1],
            },
            "",
            &mut pose,
        );
        pose
    };
    let turned = |degrees: f32| {
        let mut pose = preset("arms-down").unwrap_or_default();
        pose.set(0, [0.0, 0.0, degrees]);
        pose
    };
    let (beats, loops) = match key {
        // Landing, passing, and the same on the other side.
        "walk" => (
            vec![
                beat(step(0), 0.5),
                beat(step(1), 0.3),
                beat(step(0).mirrored(), 0.3),
                beat(step(1).mirrored(), 0.3),
                beat(step(0), 0.3),
            ],
            true,
        ),
        "turn" => (
            vec![
                beat(turned(0.0), 0.6),
                beat(turned(90.0), 1.2),
                beat(turned(180.0), 1.2),
                beat(turned(90.0), 1.2),
                beat(turned(0.0), 1.2),
            ],
            false,
        ),
        "arms" => (
            vec![
                beat(preset("arms-down")?, 0.8),
                beat(preset("t")?, 1.2),
                beat(preset("arms-up")?, 1.2),
                beat(preset("arms-down")?, 1.6),
            ],
            false,
        ),
        _ => return None,
    };
    let title = MOTIONS.iter().position(|m| *m == key).map_or("", |i| MOTION_TITLES[i].0);
    Some(Motion { name: title.into(), beats, loops })
}
