#!/usr/bin/env python3
"""Packs the MakeHuman assets the mannequin is made from into one small binary file.

The mannequin's base body and its shape targets are MakeHuman's, which the MakeHuman project
released under CC0 1.0 (see LICENSE.ASSETS.md in its repository). Only those data files are
used: no MakeHuman program code is read, run or copied.

    python3 tools/makehuman-import.py <path to a checkout of makehumancommunity/makehuman>

Writes engine/crates/cc-sim/data/human.bin, human-rig.bin and human.provenance.json. Run it
again only to change which targets are packed; the output is committed.

human.bin, the body (little-endian):
    "CCHUMAN1"
    u32 vertices, u32 body quads, u32 eye quads
    vertices x 3 f32      positions in millimetres (x to the figure's left, y up, z forwards)
    quads x 4 u16         the body's quads first, then the eyes'
    u32 targets
    per target: u8 name length, name, f32 scale, u32 entries, entries x (u16 vertex, i16 dx, dy, dz)
                a displacement is (dx, dy, dz) * scale millimetres

human-rig.bin, its skeleton, and the shapes added since (a file of its own, so that human.bin, and
with it every body made before there was one, stays as it was):
    "CCHRIG01"
    u32 bones;  per bone: u8 name length, name, u16 parent (0xffff for none)
    u32 marks;  per mark: u8 name length, name      (the crown, fingertips and toes)
    (bones + marks) x 3 f32      where each bone starts and each mark is, in the base body
    u32 targets;  per target: u8 name length, name, f32 scale, u32 entries, entries x (u16 joint, i16 dx, dy, dz)
                how each shape target, of this file or the other, moves them
    u32 targets, as in human.bin
    per vertex: u8 count, count x (u8 bone, u8 weight)      weights add up to 255
"""
import json, os, struct, subprocess, sys

BODY = 13380                      # vertices 0..13379 of base.obj are the body
EYES = (14598, 14742)             # the two eyeballs, which close the eye sockets
MM = 100.0                        # MakeHuman units are decimetres

# The skeleton is MakeHuman's default one with what a mannequin has no use for gathered into the
# bone that carries it: the face, the palm and the toes move as one.
ONE = {'head': ('jaw', 'eye', 'levator', 'oculi', 'orbicularis', 'oris', 'risorius', 'special', 'temporalis', 'tongue'),
       'hand': ('wrist', 'metacarpal'), 'spine02': ('breast',), 'toes': ('toe',)}
STARTS = {'hand': 'wrist', 'toes': 'toe2-1'}   # where a gathered bone starts

def gathered(bone):
    stem, side = (bone[:-2], bone[-2:]) if bone[-2:] in ('.L', '.R') else (bone, '')
    for one, parts in ONE.items():
        if stem.startswith(parts):
            return one + (side if one in STARTS else '')
    return bone

# Shapes a person can be asked for beyond MakeHuman's measures: (our name, files that make it).
EXTRA = {
    'breast-dist-incr': ['breast/breast-dist-incr'], 'breast-dist-decr': ['breast/breast-dist-decr'],
    'breast-height-incr': ['breast/breast-trans-up'], 'breast-height-decr': ['breast/breast-trans-down'],
    'breast-point-incr': ['breast/breast-point-incr'], 'breast-point-decr': ['breast/breast-point-decr'],
    'buttocks-incr': ['buttocks/buttocks-volume-incr'], 'buttocks-decr': ['buttocks/buttocks-volume-decr'],
    'bulge-incr': ['pelvis/bulge-incr'], 'bulge-decr': ['pelvis/bulge-decr'],
    'belly-incr': ['stomach/stomach-pregnant-incr'], 'belly-decr': ['stomach/stomach-pregnant-decr'],
    # Fuller hips: wider and deeper at once.
    'hip-volume-incr': ['hip/hip-scale-horiz-incr', 'hip/hip-scale-depth-incr'],
    'hip-volume-decr': ['hip/hip-scale-horiz-decr', 'hip/hip-scale-depth-decr'],
    # The dip at the side of the hips: the hips taken in at the sides, which the hip girth asked for
    # then brings back where the hip is fullest, so the side goes in above and below it. A name
    # starting with '-' is a file taken the other way.
    'hip-dips-incr': ['-hip/hip-scale-horiz-incr'], 'hip-dips-decr': ['hip/hip-scale-horiz-incr'],
    # The gap between the thighs at the crotch: the fat of the upper legs, taken away or put on.
    'crotch-gap-incr': ['-armslegs/l-upperleg-fat-incr', '-armslegs/r-upperleg-fat-incr'],
    'crotch-gap-decr': ['armslegs/l-upperleg-fat-incr', 'armslegs/r-upperleg-fat-incr'],
}

def pack_targets(targets):
    """The packed targets, whose entries are sorted (index, displacement in decimetres) pairs."""
    out, listing = bytearray(struct.pack('<I', len(targets))), []
    for name, entries in targets.items():
        biggest = max((abs(c) for _, d in entries for c in d), default=0.0) * MM
        scale = biggest / 32767.0 if biggest > 0 else 1.0
        entries = [(i, d) for i, d in entries if max(abs(c) for c in d) * MM >= scale * 0.5]
        out += packed_name(name) + struct.pack('<fI', scale, len(entries))
        for i, d in entries:
            out += struct.pack('<Hhhh', i, *(round(c * MM / scale) for c in d))
        listing.append({'name': name, 'vertices': len(entries)})
    return out, listing

def packed_name(name):
    raw = name.encode()
    return struct.pack('<B', len(raw)) + raw

def pack_rig(data, verts, remap, targets, extra):
    """human-rig.bin. `targets` and `extra` are whole: their helper points too, which place the joints."""
    with open(os.path.join(data, 'rigs', 'default.mhskel')) as f:
        rig = json.load(f)
    with open(os.path.join(data, 'rigs', rig['weights_file'])) as f:
        weights = json.load(f)
    assert rig['license'] == 'CC0' and weights['license'] == 'CC0', 'only what is CC0 may be packed'
    parents = {}
    for bone, about in rig['bones'].items():
        one, parent = gathered(bone), about['parent'] and gathered(about['parent'])
        if one != parent:
            parents.setdefault(one, parent)
    # Each bone after its parent.
    bones = []
    while len(bones) < len(parents):
        bones += [b for b in sorted(parents) if b not in bones and parents[b] in [None] + bones]
    def start(bone):
        stem, side = (bone[:-2], bone[-2:]) if bone[-2:] in ('.L', '.R') else (bone, '')
        return STARTS.get(stem, stem) + side + '____head'
    marks = {'crown': 'head____tail', **{f'fingertip.{s}': f'finger3-3.{s}____tail' for s in 'LR'},
             **{f'toetip.{s}': f'toe2-3.{s}____tail' for s in 'LR'}}
    places = [rig['joints'][j] for j in [start(b) for b in bones] + list(marks.values())]
    mean = lambda of, place: tuple(sum(of(i)[k] for i in place) / len(place) for k in range(3))

    out = bytearray(b'CCHRIG01') + struct.pack('<I', len(bones))
    for b in bones:
        out += packed_name(b) + struct.pack('<H', bones.index(parents[b]) if parents[b] else 0xffff)
    out += struct.pack('<I', len(marks)) + b''.join(packed_name(m) for m in marks)
    for place in places:
        out += struct.pack('<fff', *(c * MM for c in mean(lambda i: verts[i], place)))
    still = (0.0, 0.0, 0.0)
    out += pack_targets({name: [(j, d) for j, place in enumerate(places)
                                if any(d := mean(lambda i: t.get(i, still), place))]
                         for name, t in {**targets, **extra}.items()})[0]
    shapes, listing = pack_targets({n: sorted((remap[i], d) for i, d in t.items() if i in remap) for n, t in extra.items()})
    out += shapes
    per = [{} for _ in remap]
    for bone, entries in weights['weights'].items():
        for i, w in entries:
            if i in remap and w > 0:
                own = per[remap[i]]
                own[gathered(bone)] = own.get(gathered(bone), 0.0) + w
    for own in per:
        assert own, 'a point that no bone moves'
        top = sorted(own.items(), key=lambda e: (-e[1], e[0]))[:4]
        total = sum(w for _, w in top)
        parts = [[bones.index(b), round(255 * w / total)] for b, w in top]
        parts[0][1] += 255 - sum(w for _, w in parts)
        parts = [p for p in parts if p[1] > 0]
        out += struct.pack('<B', len(parts)) + b''.join(struct.pack('<BB', *p) for p in parts)
    return out, bones, listing

def read_target(path):
    out = {}
    with open(path) as f:
        text = f.read()
    assert 'CC0' in text.split('\n\n')[0] or 'CC0' in text[:600], f'{path} does not say it is CC0'
    with open(path) as f:
        for line in f:
            if line.startswith('#') or not line.strip():
                continue
            i, x, y, z = line.split()
            out[int(i)] = (float(x), float(y), float(z))
    return out

def blend(parts):
    """Sum of (weight, target) pairs."""
    out = {}
    for w, t in parts:
        for i, d in t.items():
            o = out.get(i, (0.0, 0.0, 0.0))
            out[i] = (o[0] + w * d[0], o[1] + w * d[1], o[2] + w * d[2])
    return out

def main():
    src = sys.argv[1]
    data = os.path.join(src, 'makehuman', 'data')
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, '..', 'engine', 'crates', 'cc-sim', 'data')
    remap = {i: i for i in range(BODY)}
    remap.update({i: BODY + k for k, i in enumerate(range(*EYES))})

    verts, quads = [], {'body': [], 'helper-l-eye': [], 'helper-r-eye': []}
    group = None
    with open(os.path.join(data, '3dobjs', 'base.obj')) as f:
        for line in f:
            p = line.split()
            if not p:
                continue
            if p[0] == 'v':
                verts.append(tuple(float(c) for c in p[1:4]))
            elif p[0] == 'g':
                group = p[1]
            elif p[0] == 'f' and group in quads:
                idx = [int(c.split('/')[0]) - 1 for c in p[1:]]
                assert len(idx) == 4, 'the base mesh is all quads'
                quads[group].append([remap[i] for i in idx])
    kept = [verts[i] for i in sorted(remap, key=remap.get)]

    t = lambda *parts: read_target(os.path.join(data, 'targets', *parts))
    macro = lambda name: t('macrodetails', name + '.target')
    targets = {}
    for sex in ('female', 'male'):
        # MakeHuman's default adult of one sex: the three ethnic shapes in equal parts on top
        # of the "universal" average build.
        targets[sex] = blend([(1 / 3, macro(f'{e}-{sex}-young')) for e in ('african', 'asian', 'caucasian')]
                             + [(1.0, macro(f'universal-{sex}-young-averagemuscle-averageweight'))])
        targets[f'{sex}-heavy'] = macro(f'universal-{sex}-young-averagemuscle-maxweight')
        targets[f'{sex}-light'] = macro(f'universal-{sex}-young-averagemuscle-minweight')
    measure_dir = os.path.join(data, 'targets', 'measure')
    for name in sorted(os.listdir(measure_dir)):
        if name.endswith('.target'):
            targets[name[len('measure-'):-len('.target')]] = t('measure', name)

    out = bytearray(b'CCHUMAN1')
    eye_quads = quads['helper-l-eye'] + quads['helper-r-eye']
    out += struct.pack('<III', len(kept), len(quads['body']), len(eye_quads))
    for v in kept:
        out += struct.pack('<fff', v[0] * MM, v[1] * MM, v[2] * MM)
    for q in quads['body'] + eye_quads:
        out += struct.pack('<HHHH', *q)
    packed, listing = pack_targets({n: sorted((remap[i], d) for i, d in t.items() if i in remap) for n, t in targets.items()})
    out += packed
    with open(os.path.join(out_dir, 'human.bin'), 'wb') as f:
        f.write(out)
    weight = lambda file: -1.0 if file.startswith('-') else 1.0
    extra = {name: blend([(weight(file), t(*f'{file.lstrip("-")}.target'.split('/'))) for file in files])
             for name, files in EXTRA.items()}
    rig, bones, extra_listing = pack_rig(data, verts, remap, targets, extra)
    with open(os.path.join(out_dir, 'human-rig.bin'), 'wb') as f:
        f.write(rig)
    revision = subprocess.run(['git', '-C', src, 'rev-parse', 'HEAD'], capture_output=True, text=True).stdout.strip()
    with open(os.path.join(out_dir, 'human.provenance.json'), 'w') as f:
        json.dump({
            'source': 'https://github.com/makehumancommunity/makehuman',
            'revision': revision,
            'licence': 'CC0 1.0 Universal (the MakeHuman assets; see LICENSE.ASSETS.md in the source repository)',
            'files': ['makehuman/data/3dobjs/base.obj', 'makehuman/data/targets/macrodetails/*-young*.target',
                      'makehuman/data/targets/measure/*.target',
                      *dict.fromkeys(f'makehuman/data/targets/{file.lstrip("-")}.target' for files in EXTRA.values() for file in files),
                      'makehuman/data/rigs/default.mhskel', 'makehuman/data/rigs/default_weights.mhw'],
            'packed_by': 'tools/makehuman-import.py',
            'vertices': len(kept), 'quads': len(quads['body']) + len(eye_quads), 'targets': listing,
            'rig': {'file': 'human-rig.bin', 'bones': bones, 'targets': extra_listing},
        }, f, indent=2)
        f.write('\n')
    print(f'{len(out) // 1024} + {len(rig) // 1024} KiB, {len(bones)} bones, {len(kept)} vertices, {len(targets)} targets, revision {revision[:12]}')

if __name__ == '__main__':
    main()
