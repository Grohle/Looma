#!/usr/bin/env python3
"""Brings Repackshot's cloth simulator into engine/crates/rt-cloth.

    tools/sync-repackshot.py <checkout of Repackshot>

Repackshot (https://github.com/Grohle-developer/Repackshot) has the same owner and licence as Looma.
Its files are copied as they are, with three mechanical changes: paths to its other crates become
paths inside rt-cloth, each file says where it came from, and cloth.rs gets the few lines Looma's
hook needs (HOOKS below). If a hook's text is no longer found, the script stops: the simulator
changed there and a person has to look.
"""
import pathlib, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "engine/crates/rt-cloth/src"
FILES = {
    "math.rs": "rt-core/src/math.rs",
    "fmath.rs": "rt-core/src/fmath.rs",
    "rng.rs": "rt-core/src/rng.rs",
    "noise.rs": "rt-sim/src/noise.rs",
    "phys/bvh.rs": "rt-phys/src/bvh.rs",
    "phys/collide.rs": "rt-phys/src/collide.rs",
    "phys/hull.rs": "rt-phys/src/hull.rs",
    "phys/math.rs": "rt-phys/src/math.rs",
    "phys/scene.rs": "rt-phys/src/scene.rs",
    "phys/shape.rs": "rt-phys/src/shape.rs",
    "phys/world.rs": "rt-phys/src/world.rs",
    "phys/cloth.rs": "rt-phys/src/cloth.rs",
}
HOOKS = [
    # The garment side of a substep, given as a trait object (src/garment.rs).
    ("    fn step_once(&mut self, world: Option<&World>) {\n",
     "    fn step_once(&mut self, world: Option<&World>) {\n"
     "        self.step_hooked(world, &mut crate::garment::NoHook);\n"
     "    }\n\n"
     "    pub(crate) fn step_hooked(&mut self, world: Option<&World>, hook: &mut dyn crate::garment::Hook) {\n"),
    ("        let g = Vec3::new(0.0, 0.0, -GRAVITY);\n        for _ in 0..CLOTH_SUBSTEPS {\n",
     "        let g = hook.gravity();\n        for _ in 0..CLOTH_SUBSTEPS {\n"),
    ("                self.solve_volumes();\n            }\n",
     "                self.solve_volumes();\n                hook.constraints(&mut self.x, &self.w, h);\n            }\n"),
    ("            self.collide_features(world, h);\n            let inv = 1.0 / h;\n",
     "            self.collide_features(world, h);\n"
     "            hook.collide(&mut self.x, &self.prev, &self.w, h);\n"
     "            let inv = 1.0 / h;\n"),
    ("                self.v[i] = (self.x[i] - self.prev[i]) * inv;\n            }\n",
     "                self.v[i] = (self.x[i] - self.prev[i]) * inv;\n            }\n"
     "            hook.velocities(&mut self.v, &self.w, h);\n"),
    ("                self.pairs.push((i as u32, j, d));\n",
     "                if self.sewn.binary_search(&(i as u32, j)).is_ok() {\n"
     "                    continue;\n"
     "                }\n"
     "                self.pairs.push((i as u32, j, d));\n"),
    ("    query: Vec<u32>,\n}\n\nimpl Cloth {\n",
     "    query: Vec<u32>,\n"
     "    /// Looma: pairs (lower first, sorted) that seams hold together, left out of self-collision.\n"
     "    pub(crate) sewn: Vec<(u32, u32)>,\n}\n\nimpl Cloth {\n"),
    ("            query: Vec::new(),\n        };\n", "            query: Vec::new(),\n            sewn: Vec::new(),\n        };\n"),
    ("    x: Vec<Vec3>,\n    prev: Vec<Vec3>,\n    v: Vec<Vec3>,\n",
     "    pub(crate) x: Vec<Vec3>,\n    pub(crate) prev: Vec<Vec3>,\n    pub(crate) v: Vec<Vec3>,\n"),
    ("    w: Vec<f32>,\n", "    pub(crate) w: Vec<f32>,\n"),
]


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    source = pathlib.Path(sys.argv[1])
    commit = subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip()
    for name, origin in FILES.items():
        text = (source / "engine/crates" / origin).read_text()
        if name.startswith("phys/"):
            text = text.replace("crate::", "crate::phys::")
        text = text.replace("rt_core::", "crate::").replace("rt_sim::", "crate::")
        if name == "phys/cloth.rs":
            for old, new in HOOKS:
                if text.count(old) != 1:
                    sys.exit(f"sync-repackshot: found {text.count(old)} times, expected once:\n{old}")
                text = text.replace(old, new)
        target = OUT / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(f"// From Repackshot, engine/crates/{origin}; copied by tools/sync-repackshot.py.\n" + text)
    fixture = ROOT / "engine/crates/rt-cloth/tests/cloth-drape.json"
    fixture.write_text((source / "tests/fixtures/cloth-drape.json").read_text())
    (OUT / "ORIGIN").write_text(f"https://github.com/Grohle-developer/Repackshot\n{commit}\n")
    print(f"rt-cloth is Repackshot {commit[:12]}")


main()
