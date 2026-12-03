// The fitting room: the mannequin and the cloth, drawn with WebGL 2 and nothing else.
//
// The view reads meshes from the engine and never changes the garment. Its camera orbits a
// point: one finger or the left button turns it, two fingers or the right button move and zoom.

import type { TrimRange } from './trims';
import type { ClothRun, FabricData, LineRange, Mesh, PropRange, Weave } from './engine';
import type { CameraData, LookData, Preferences } from './seeing';

const VERTEX = `#version 300 es
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec2 flat2;
layout(location = 3) in vec3 paint;
uniform mat4 viewProjection;
out vec3 vNormal;
out vec3 vPosition;
out vec2 vFlat;
out vec3 vPaint;
void main() {
  vPaint = paint;
  vNormal = normal;
  vFlat = flat2;
  vPosition = position;
  gl_Position = viewProjection * vec4(position, 1.0);
}`;

// The same shading, formula by formula, as the engine's own pictures (render.rs): what the command
// line draws matches the screen.
const FRAGMENT = `#version 300 es
precision highp float;
in vec3 vNormal;
in vec3 vPosition;
in vec2 vFlat;
in vec3 vPaint;
uniform vec3 color;
// 1 when every point brings its own colour: a map, a grey, a piece's own.
uniform float painted;
uniform float alpha;
// The plane that cuts the room: a point of it, and the side that is hidden (nothing: no cut).
uniform vec3 cutAt;
uniform vec3 cutAway;
uniform vec3 weftColor;
// Weave (0 none), threads per mm, depth, and then fuzz, roughness.
uniform vec3 weave;
uniform vec2 finish;
uniform vec3 right;
uniform vec3 up;
uniform vec3 forward;
// How bright the back is next to the outside.
uniform float back;
uniform float ambient;
uniform vec4 keyLight;
uniform vec4 fillLight;
uniform vec4 rimLight;
out vec4 outColor;
vec3 toLinear(vec3 c) { return pow(c, vec3(2.2)); }
vec3 toSrgb(vec3 c) { return pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2)); }
// Which thread is on top at a crossing: 1 the warp, 0 the weft.
float warpUp(vec2 cell, float kind) {
  if (kind < 1.5 || (kind > 4.5 && kind < 5.5)) return mod(cell.x + cell.y, 2.0) < 0.5 ? 1.0 : 0.0;
  if (kind < 2.5) return mod(cell.x + cell.y, 4.0) < 1.5 ? 1.0 : 0.0;
  if (kind < 3.5) return mod(cell.x + cell.y, 4.0) < 2.5 ? 1.0 : 0.0;
  if (kind < 4.5) return mod(cell.x + cell.y * 3.0, 8.0) < 0.5 ? 0.0 : 1.0;
  return 1.0;
}
// The share of the surface the warp covers, for cloth too far away to see its threads.
float warpShare(float kind) {
  if (kind > 2.5 && kind < 3.5) return 0.75;
  if (kind > 3.5 && kind < 4.5) return 0.875;
  if (kind > 5.5) return 0.75;
  return 0.5;
}
vec3 toRoom(vec4 l) { return normalize(right * l.x + up * l.y + forward * l.z); }
void main() {
  if (dot(vPosition - cutAt, cutAway) > 0.0) discard;
  vec3 n = normalize(vNormal);
  vec3 cloth = toLinear(painted > 0.5 ? vPaint : color);
  float relief = 1.0;
  if (weave.x > 0.5 && painted < 0.5) {
    vec2 threads = vFlat * weave.y;
    vec2 cell = floor(threads);
    vec2 in_ = fract(threads) - 0.5;
    float up = warpUp(cell, weave.x);
    // Each thread is a cylinder: bright along its middle, dark where it dives under the next.
    float across = up > 0.5 ? in_.x : in_.y;
    float round_ = 1.0 - 4.0 * across * across;
    vec3 near = mix(toLinear(weftColor), cloth, up);
    vec3 far = mix(toLinear(weftColor), cloth, warpShare(weave.x));
    // Fades out as a thread gets narrower than two pixels, so the weave never shimmers.
    float seen = clamp(1.6 - 2.4 * max(fwidth(threads.x), fwidth(threads.y)), 0.0, 1.0);
    cloth = mix(far, near, seen);
    relief = mix(1.0, 0.55 + 0.6 * round_, seen * weave.z);
  }
  float tone = gl_FrontFacing ? 1.0 : back;
  if (dot(n, forward) > 0.0) n = -n;
  vec3 key = toRoom(keyLight);
  float diffuse = ambient + keyLight.w * max(dot(n, key), 0.0) + fillLight.w * max(dot(n, toRoom(fillLight)), 0.0);
  float edge = pow(clamp(1.0 + dot(n, forward), 0.0, 1.0), 3.0) * rimLight.w * max(dot(n, toRoom(rimLight)), 0.0);
  // Highlights of the key light, sharper and stronger the smoother the surface.
  float shine = 1.0 - finish.y;
  float glint = pow(max(dot(n, normalize(key - forward)), 0.0), mix(6.0, 90.0, shine * shine)) * shine * shine * 0.55;
  float haze = pow(clamp(1.0 + dot(n, forward), 0.0, 1.0), 2.5) * finish.x * 0.35;
  vec3 c = min(cloth * (diffuse * relief * tone + haze) + edge + glint * tone, vec3(1.0));
  outColor = vec4(toSrgb(c), alpha);
}`;

// The background: a triangle that covers the picture, one colour at the top and another below.
const BACK_VERTEX = `#version 300 es
out float vUp;
void main() {
  vec2 p = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  vUp = p.y * 0.5 + 0.5;
  gl_Position = vec4(p, 0.0, 1.0);
}`;
const BACK_FRAGMENT = `#version 300 es
precision highp float;
in float vUp;
uniform vec3 top;
uniform vec3 bottom;
out vec4 outColor;
void main() { outColor = vec4(pow(mix(pow(bottom, vec3(2.2)), pow(top, vec3(2.2)), vUp), vec3(1.0 / 2.2)), 1.0); }`;

const LINE_VERTEX = `#version 300 es
layout(location = 0) in vec3 position;
uniform mat4 viewProjection;
uniform float lift;
out vec3 vPosition;
void main() {
  vPosition = position;
  gl_Position = viewProjection * vec4(position, 1.0);
  // A hair in front of the surface the line lies on.
  gl_Position.z -= lift * gl_Position.w;
  gl_PointSize = 9.0;
}`;

const LINE_FRAGMENT = `#version 300 es
precision highp float;
in vec3 vPosition;
uniform vec4 color;
uniform vec3 cutAt;
uniform vec3 cutAway;
out vec4 outColor;
void main() {
  if (dot(vPosition - cutAt, cutAway) > 0.0) discard;
  outColor = color;
}`;

type Vec3 = [number, number, number];

export interface Ray {
  /** Millimetres. */
  origin: Vec3;
  direction: Vec3;
}

/** What a drag that started on the cloth does as the pointer moves, and when it is let go. */
export interface Hold {
  move(ray: Ray): void;
  end(): void;
}

export interface Camera {
  target: Vec3;
  /** Degrees round the vertical: 0 looks at the front, 90 at the avatar's left side. */
  yaw: number;
  /** Degrees above the horizon. */
  pitch: number;
  /** Millimetres from the target. */
  distance: number;
  /** Degrees from top to bottom; 28 when left out. */
  fov?: number;
  /** Without perspective. */
  parallel?: boolean;
}

const FOV = 28;
const halfTan = (camera: Camera): number => Math.tan(((camera.fov ?? FOV) * Math.PI) / 360);

function program(gl: WebGL2RenderingContext, vertex: string, fragment: string): WebGLProgram {
  const compile = (type: number, source: string) => {
    const shader = gl.createShader(type);
    if (!shader) throw new Error('cannot create a shader');
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader) ?? 'shader error');
    return shader;
  };
  const p = gl.createProgram();
  if (!p) throw new Error('cannot create a program');
  gl.attachShader(p, compile(gl.VERTEX_SHADER, vertex));
  gl.attachShader(p, compile(gl.FRAGMENT_SHADER, fragment));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? 'link error');
  return p;
}

function sub(a: Vec3, b: Vec3): Vec3 {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}
function cross(a: Vec3, b: Vec3): Vec3 {
  return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
}
function dot(a: Vec3, b: Vec3): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}
function normalize(a: Vec3): Vec3 {
  const l = Math.hypot(a[0], a[1], a[2]) || 1;
  return [a[0] / l, a[1] / l, a[2] / l];
}

/** The camera's position and axes. */
export function cameraFrame(camera: Camera): { eye: Vec3; right: Vec3; up: Vec3; forward: Vec3 } {
  const yaw = (camera.yaw * Math.PI) / 180;
  const pitch = (camera.pitch * Math.PI) / 180;
  const dir: Vec3 = [Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(yaw) * Math.cos(pitch)];
  const eye: Vec3 = [camera.target[0] + dir[0] * camera.distance, camera.target[1] + dir[1] * camera.distance, camera.target[2] + dir[2] * camera.distance];
  // Worked out from the angles, so that looking straight down is no special case.
  const forward: Vec3 = [-dir[0], -dir[1], -dir[2]];
  const right: Vec3 = [Math.cos(yaw), 0, -Math.sin(yaw)];
  const up = cross(right, forward);
  return { eye, right, up, forward };
}

/** The 4 x 4 matrix (column-major, as WebGL wants it) that takes room millimetres to clip space. */
export function viewProjection(camera: Camera, aspect: number): Float32Array {
  const { eye, right, up, forward } = cameraFrame(camera);
  const f = 1 / halfTan(camera);
  if (camera.parallel) {
    const [near, far] = [-camera.distance * 4 - 5000, camera.distance * 4 + 5000];
    const size = f / camera.distance;
    const m = new Float32Array(16);
    const rows = [right.map((v) => (v * size) / aspect), up.map((v) => v * size), forward.map((v) => (v * 2) / (far - near))];
    const shift = [0, 0, -(far + near) / (far - near)];
    rows.forEach((row, r) => {
      for (let c = 0; c < 3; c++) m[c * 4 + r] = row[c]!;
      m[12 + r] = shift[r]! - (row[0]! * eye[0] + row[1]! * eye[1] + row[2]! * eye[2]);
    });
    m[15] = 1;
    return m;
  }
  const near = Math.max(camera.distance * 0.02, 1);
  const far = camera.distance * 4 + 5000;
  const a = (far + near) / (near - far);
  const b = (2 * far * near) / (near - far);
  // Projection * view, written out: the view's rows are right, up and -forward.
  const view = [right, up, [-forward[0], -forward[1], -forward[2]] as Vec3];
  const t = view.map((axis) => -dot(axis, eye));
  const sx = f / aspect;
  const m = new Float32Array(16);
  for (let c = 0; c < 3; c++) {
    m[c * 4 + 0] = sx * view[0]![c]!;
    m[c * 4 + 1] = f * view[1]![c]!;
    m[c * 4 + 2] = a * view[2]![c]!;
    m[c * 4 + 3] = -view[2]![c]!;
  }
  m[12] = sx * t[0]!;
  m[13] = f * t[1]!;
  m[14] = a * t[2]! + b;
  m[15] = -t[2]!;
  return m;
}

/** `#rgb` or `#rrggbb` as three numbers from 0 to 1. Anything else is mid grey. */
export function hexToRgb(hex: string): Vec3 {
  const text = hex.trim().replace('#', '');
  const full = text.length === 3 ? [...text].map((c) => c + c).join('') : text;
  if (!/^[0-9a-fA-F]{6}$/.test(full)) return [0.5, 0.5, 0.5];
  const n = parseInt(full, 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

/** How the shader numbers the weaves. */
const WEAVE_NUMBER: Record<Weave, number> = { smooth: 0, plain: 1, twill: 2, twill31: 3, satin: 4, canvas: 5, knit: 6, felt: 0 };

interface GpuMesh {
  vao: WebGLVertexArrayObject;
  positions: WebGLBuffer;
  normals: WebGLBuffer;
  flat: WebGLBuffer;
  colors: WebGLBuffer;
  indices: WebGLBuffer;
  /** The triangles' sides, for the mesh styles, made when one is first drawn. */
  sides: WebGLVertexArrayObject | null;
  sideBuffer: WebGLBuffer | null;
  sideCount: number;
  triangles: Uint32Array;
  version: number;
  count: number;
}

/** What a button does when the view is moved with the mouse. */
type Way = 'rotate' | 'pan' | 'zoom' | 'use';

export class View3d {
  camera: Camera = { target: [0, 950, 0], yaw: 28, pitch: 8, distance: 4200 };
  private gl: WebGL2RenderingContext;
  private solid: WebGLProgram;
  private lines: WebGLProgram;
  private back: WebGLProgram;
  private body: GpuMesh;
  private cloth: GpuMesh;
  private props: GpuMesh;
  private propRanges: PropRange[] = [];
  private trims: GpuMesh;
  private trimRanges: TrimRange[] = [];
  private grid: { vao: WebGLVertexArrayObject; count: number };
  private pieces: ClothRun[] = [];
  /** Where the cloth's points are, for finding the middle of a piece. */
  private clothPoints = new Float32Array();
  private painted = false;
  private extra: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; ranges: LineRange[] };
  private fabrics = new Map<number, FabricData>();
  private pins: { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; count: number };
  private bodyVisible = true;
  private pending = false;
  /**
   * Asked when a drag starts: given the ray under the pointer, return what the drag does (the
   * cloth was hit) or null to let the drag turn the camera.
   */
  onGrab: ((ray: Ray) => Hold | null) | null = null;
  /** The mannequin's colour, and whether what is behind it is seen through it. */
  bodyColor: Vec3 = [0.62, 0.62, 0.62];
  seeThrough = false;
  background: Vec3 = [0.15, 0.15, 0.15];
  ink: Vec3 = [1, 1, 1];
  /** How the room is shown, as the engine says; null until it has said. */
  shown: LookData | null = null;
  /** How far the ready-made views stand; null leaves the distance as it is. */
  viewDistance: number | null = null;
  navigation: Preferences['navigation'] = 'looma';
  /** A tool is in hand that Shift means something to. */
  measuring = false;
  /** After every drawing: what lies over the room follows it. */
  onDraw: (() => void) | null = null;
  /** After a person moved the camera. */
  onCamera: (() => void) | null = null;
  /** The pointer moves over the room with no button held. */
  onHover: ((ray: Ray) => void) | null = null;

  constructor(public canvas: HTMLCanvasElement) {
    const gl = canvas.getContext('webgl2', { antialias: true, alpha: false, preserveDrawingBuffer: true });
    if (!gl) throw new Error('WebGL 2 is not available');
    this.gl = gl;
    this.solid = program(gl, VERTEX, FRAGMENT);
    this.lines = program(gl, LINE_VERTEX, LINE_FRAGMENT);
    this.back = program(gl, BACK_VERTEX, BACK_FRAGMENT);
    this.body = this.makeMesh();
    this.cloth = this.makeMesh();
    this.props = this.makeMesh();
    this.trims = this.makeMesh();
    this.grid = this.makeGrid();
    this.pins = this.makePins();
    this.extra = { ...this.makePins(), ranges: [] };
    this.listen();
    new ResizeObserver(() => {
      this.draw();
      this.onDraw?.();
    }).observe(canvas);
  }

  private makeMesh(): GpuMesh {
    const gl = this.gl;
    const vao = gl.createVertexArray();
    const positions = gl.createBuffer();
    const normals = gl.createBuffer();
    const flat = gl.createBuffer();
    const colors = gl.createBuffer();
    const indices = gl.createBuffer();
    if (!vao || !positions || !normals || !flat || !colors || !indices) throw new Error('cannot create buffers');
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, positions);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, normals);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices);
    gl.bindVertexArray(null);
    return { vao, positions, normals, flat, colors, indices, sides: null, sideBuffer: null, sideCount: 0, triangles: new Uint32Array(), version: 0, count: 0 };
  }

  /** A floor grid: a line every 100 mm, two metres across. */
  private makeGrid(): { vao: WebGLVertexArrayObject; count: number } {
    const gl = this.gl;
    const points: number[] = [];
    for (let i = -10; i <= 10; i++) {
      points.push(i * 100, 0, -1000, i * 100, 0, 1000, -1000, 0, i * 100, 1000, 0, i * 100);
    }
    const vao = gl.createVertexArray();
    const buffer = gl.createBuffer();
    if (!vao || !buffer) throw new Error('cannot create buffers');
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(points), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    return { vao, count: points.length / 3 };
  }

  private upload(target: GpuMesh, mesh: Mesh | null): void {
    const gl = this.gl;
    if (!mesh) {
      target.count = 0;
      target.version = 0;
      return;
    }
    gl.bindVertexArray(target.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, target.positions);
    gl.bufferData(gl.ARRAY_BUFFER, mesh.positions, gl.DYNAMIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, target.normals);
    gl.bufferData(gl.ARRAY_BUFFER, mesh.normals, gl.DYNAMIC_DRAW);
    if (mesh.version !== target.version) {
      // The triangles change only when the mesh is rebuilt; positions change every frame.
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, target.indices);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.triangles, gl.STATIC_DRAW);
      target.version = mesh.version;
      target.triangles = mesh.triangles.slice();
      target.sideCount = 0;
      if (mesh.flat) {
        gl.bindBuffer(gl.ARRAY_BUFFER, target.flat);
        gl.enableVertexAttribArray(2);
        gl.vertexAttribPointer(2, 2, gl.FLOAT, false, 0, 0);
        gl.bufferData(gl.ARRAY_BUFFER, mesh.flat, gl.STATIC_DRAW);
      }
    }
    target.count = mesh.triangles.length;
    if (mesh.colors && mesh.colors.length > 0) {
      gl.bindBuffer(gl.ARRAY_BUFFER, target.colors);
      gl.enableVertexAttribArray(3);
      gl.vertexAttribPointer(3, 3, gl.FLOAT, false, 0, 0);
      gl.bufferData(gl.ARRAY_BUFFER, mesh.colors, gl.DYNAMIC_DRAW);
    } else {
      gl.disableVertexAttribArray(3);
    }
    gl.bindVertexArray(null);
  }

  /** Draws the sides of a mesh's triangles as lines. */
  private drawSides(target: GpuMesh): void {
    const gl = this.gl;
    if (target.sideCount === 0) {
      const seen = new Set<number>();
      const pairs: number[] = [];
      const t = target.triangles;
      for (let i = 0; i < t.length; i += 3) {
        for (let k = 0; k < 3; k++) {
          const a = t[i + k]!;
          const b = t[i + ((k + 1) % 3)]!;
          const key = Math.min(a, b) * 2 ** 24 + Math.max(a, b);
          if (seen.has(key)) continue;
          seen.add(key);
          pairs.push(a, b);
        }
      }
      target.sides ??= gl.createVertexArray();
      target.sideBuffer ??= gl.createBuffer();
      gl.bindVertexArray(target.sides);
      gl.bindBuffer(gl.ARRAY_BUFFER, target.positions);
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, target.sideBuffer);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(pairs), gl.STATIC_DRAW);
      target.sideCount = pairs.length;
    }
    gl.bindVertexArray(target.sides);
    gl.drawElements(gl.LINES, target.sideCount, gl.UNSIGNED_INT, 0);
  }

  setBody(mesh: Mesh, visible: boolean): void {
    if (mesh.version !== this.body.version) this.upload(this.body, mesh);
    this.bodyVisible = visible;
    this.requestDraw();
  }

  setCloth(mesh: Mesh | null, fabrics: Map<number, FabricData>): void {
    this.upload(this.cloth, mesh);
    this.pieces = mesh?.runs ?? [];
    this.painted = (mesh?.colors?.length ?? 0) > 0;
    this.clothPoints = mesh ? mesh.positions.slice() : new Float32Array();
    this.fabrics = fabrics;
    this.requestDraw();
  }

  /** The middle of the box round some pieces of the cloth as it hangs, or null when none is shown. */
  middleOf(patterns: number[]): Vec3 | null {
    const lo: Vec3 = [Infinity, Infinity, Infinity];
    const hi: Vec3 = [-Infinity, -Infinity, -Infinity];
    for (const run of this.pieces) {
      if (!patterns.includes(run.pattern)) continue;
      for (let i = run.firstTriangle * 3; i < (run.firstTriangle + run.triangles) * 3; i++) {
        const at = this.cloth.triangles[i]! * 3;
        for (let k = 0; k < 3; k++) {
          const v = this.clothPoints[at + k]!;
          if (v < lo[k]!) lo[k] = v;
          if (v > hi[k]!) hi[k] = v;
        }
      }
    }
    return lo[0] <= hi[0] ? [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2] : null;
  }

  /** The seams, the lines inside the pieces and the other lines of the room. */
  setLines(positions: Float32Array, ranges: LineRange[]): void {
    const gl = this.gl;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.extra.buffer);
    gl.bufferData(gl.ARRAY_BUFFER, positions, gl.DYNAMIC_DRAW);
    this.extra.ranges = ranges;
    this.requestDraw();
  }

  setLook(look: LookData): void {
    this.shown = look;
    this.requestDraw();
  }

  get cameraData(): CameraData {
    const c = this.camera;
    return { x: c.target[0], y: c.target[1], z: c.target[2], yaw: c.yaw, pitch: c.pitch, distance: c.distance, fov: c.fov ?? FOV, parallel: c.parallel ?? false };
  }

  set cameraData(c: CameraData) {
    this.camera = { target: [c.x, c.y, c.z], yaw: c.yaw, pitch: c.pitch, distance: c.distance, fov: c.fov, parallel: c.parallel };
    this.requestDraw();
  }

  /** Where a point of the room falls on the canvas, in its own pixels, and how far it is. */
  project(p: Vec3): [number, number, number] {
    const { eye, right, up, forward } = cameraFrame(this.camera);
    const d = sub(p, eye);
    const z = dot(d, forward);
    const [w, h] = [this.canvas.clientWidth, this.canvas.clientHeight];
    const by = h / 2 / halfTan(this.camera) / (this.camera.parallel ? this.camera.distance : z);
    return [w / 2 + dot(d, right) * by, h / 2 - dot(d, up) * by, z];
  }

  /** Millimetres that one pixel covers at a point of the room. */
  scaleAt(p: Vec3): number {
    const z = this.camera.parallel ? this.camera.distance : Math.max(this.project(p)[2], 1);
    return (2 * z * halfTan(this.camera)) / Math.max(this.canvas.clientHeight, 1);
  }

  /** Where the cloth is pinned, in room millimetres. */
  setPins(at: Vec3[]): void {
    const gl = this.gl;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.pins.buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(at.flat()), gl.DYNAMIC_DRAW);
    this.pins.count = at.length;
    this.requestDraw();
  }

  private makePins(): { vao: WebGLVertexArrayObject; buffer: WebGLBuffer; count: number } {
    const gl = this.gl;
    const vao = gl.createVertexArray();
    const buffer = gl.createBuffer();
    if (!vao || !buffer) throw new Error('cannot create buffers');
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    return { vao, buffer, count: 0 };
  }

  /** Draws the garment as it is seen now, with other fabrics and colours of objects, into a small picture. */
  picture(fabrics: Map<number, FabricData>, colors: Map<number, { color: string; more?: (string | null)[] }>, into: HTMLCanvasElement): void {
    const before = [this.fabrics, this.propRanges, this.trimRanges] as const;
    this.fabrics = fabrics;
    this.propRanges = this.propRanges.map((r) => ({ ...r, color: colors.get(r.prop)?.color ?? r.color }));
    this.trimRanges = this.trimRanges.map((r) => ({ ...r, color: (r.slot > 0 ? colors.get(r.item)?.more?.[r.slot - 1] : null) ?? colors.get(r.item)?.color ?? r.color }));
    this.draw();
    const [w, h] = [this.canvas.width, this.canvas.height];
    const scale = Math.max(into.width / w, into.height / h);
    into.getContext('2d')?.drawImage(this.canvas, (into.width - w * scale) / 2, (into.height - h * scale) / 2, w * scale, h * scale);
    [this.fabrics, this.propRanges, this.trimRanges] = before;
    this.draw();
  }

  setProps(mesh: Mesh | null, ranges: PropRange[]): void {
    this.upload(this.props, mesh);
    this.propRanges = ranges;
    this.requestDraw();
  }

  setTrims(mesh: Mesh | null, ranges: TrimRange[]): void {
    this.upload(this.trims, mesh);
    this.trimRanges = ranges;
    this.requestDraw();
  }

  /** Looks from one of the named sides, or from the three-quarter view. */
  look(view: 'front' | 'back' | 'left' | 'right' | 'three-quarter'): void {
    const angles = { front: [0, 4], back: [180, 4], left: [90, 4], right: [-90, 4], 'three-quarter': [28, 8] } as const;
    const [yaw, pitch] = angles[view];
    this.camera = { ...this.camera, yaw, pitch, distance: this.viewDistance ?? this.camera.distance };
    this.requestDraw();
    this.onCamera?.();
  }

  /** Puts the whole mannequin in view. */
  frame(height: number): void {
    const radius = Math.hypot(height * 0.5, 450);
    const half = Math.atan(halfTan(this.camera));
    const aspect = this.canvas.clientWidth / Math.max(this.canvas.clientHeight, 1);
    const fit = Math.atan(Math.min(Math.tan(half), Math.tan(half) * aspect));
    this.camera = { ...this.camera, target: [0, height * 0.5, 0], distance: (radius / Math.sin(fit)) * 1.04 };
    this.requestDraw();
    this.onCamera?.();
  }

  requestDraw(): void {
    if (this.pending) return;
    this.pending = true;
    requestAnimationFrame(() => {
      this.pending = false;
      this.draw();
      this.onDraw?.();
    });
  }

  draw(): void {
    const gl = this.gl;
    const canvas = this.canvas;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
    const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    const look = this.shown;
    const draw = look?.draw;
    const sides = look?.background ?? null;
    const under = sides ? hexToRgb(sides.bottom) : this.background;
    gl.clearColor(under[0], under[1], under[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    if (sides) {
      gl.disable(gl.DEPTH_TEST);
      gl.useProgram(this.back);
      gl.uniform3fv(gl.getUniformLocation(this.back, 'top'), hexToRgb(sides.top));
      gl.uniform3fv(gl.getUniformLocation(this.back, 'bottom'), under);
      gl.bindVertexArray(this.grid.vao);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    gl.enable(gl.DEPTH_TEST);
    const matrix = viewProjection(this.camera, width / height);
    const { right, up, forward } = cameraFrame(this.camera);
    // Lines are told apart from whatever background there is.
    const dark = (under[0] + under[1] + under[2]) / 3 < 0.5;
    const ink: Vec3 = sides ? (dark ? [1, 1, 1] : [0, 0, 0]) : this.ink;
    const cut = look?.section.on ? { at: look.section.at, away: look.draw.sectionAxes[2] } : { at: [0, 0, 0], away: [0, 0, 0] };

    const line = (name: string) => gl.getUniformLocation(this.lines, name);
    const useLines = (c: Vec3, lift: number, whole = false) => {
      gl.useProgram(this.lines);
      gl.uniformMatrix4fv(line('viewProjection'), false, matrix);
      gl.uniform4f(line('color'), c[0], c[1], c[2], 1);
      gl.uniform1f(line('lift'), lift);
      gl.uniform3fv(line('cutAt'), cut.at);
      gl.uniform3fv(line('cutAway'), whole ? [0, 0, 0] : cut.away);
    };
    const faint = ([0, 1, 2] as const).map((i) => under[i] + (ink[i] - under[i]) * 0.1) as Vec3;
    if (look?.show.grid ?? true) {
      // The floor's lines are the background with a little ink mixed in, drawn opaque: no blending,
      // so they look the same whatever the canvas does with its alpha channel.
      useLines(faint, 0);
      gl.bindVertexArray(this.grid.vao);
      gl.drawArrays(gl.LINES, 0, this.grid.count);
    }

    gl.useProgram(this.solid);
    const u = (name: string) => gl.getUniformLocation(this.solid, name);
    gl.uniformMatrix4fv(u('viewProjection'), false, matrix);
    gl.uniform3fv(u('right'), right);
    gl.uniform3fv(u('up'), up);
    gl.uniform3fv(u('forward'), forward);
    gl.uniform3fv(u('cutAt'), cut.at);
    gl.uniform3fv(u('cutAway'), cut.away);
    gl.uniform1f(u('ambient'), draw?.ambient ?? 0.3);
    gl.uniform4fv(u('keyLight'), draw?.key ?? [-0.55, 0.65, -0.75, 0.62]);
    gl.uniform4fv(u('fillLight'), draw?.fill ?? [0.8, 0.15, -0.55, 0.22]);
    gl.uniform4fv(u('rimLight'), draw?.rim ?? [0, 0.5, 0.85, 0.25]);
    const plain = () => {
      gl.uniform3f(u('weave'), 0, 0, 0);
      gl.uniform2f(u('finish'), 0, 1);
      gl.uniform1f(u('painted'), 0);
      gl.uniform1f(u('back'), 1);
      gl.uniform1f(u('alpha'), 1);
    };
    /** See-through things are drawn over what is there, and hide nothing. */
    const see = (alpha: number) => {
      gl.uniform1f(u('alpha'), alpha);
      if (alpha < 1) {
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
        gl.depthMask(false);
      } else {
        gl.disable(gl.BLEND);
        gl.depthMask(true);
      }
    };
    const bodyAlpha = Math.min(draw?.bodyAlpha ?? 1, this.seeThrough ? 0.45 : 1);
    const drawBody = () => {
      gl.useProgram(this.solid);
      plain();
      see(bodyAlpha);
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
      gl.uniform3fv(u('color'), this.bodyColor);
      gl.bindVertexArray(this.body.vao);
      // The skin is drawn a little further away than it is. Cloth lies a few millimetres off
      // the body and its triangles cut corners over curves; without this the skin would show
      // through in specks wherever the cloth is tight.
      gl.enable(gl.POLYGON_OFFSET_FILL);
      gl.polygonOffset(6, 12);
      gl.drawElements(gl.TRIANGLES, this.body.count, gl.UNSIGNED_INT, 0);
      gl.disable(gl.POLYGON_OFFSET_FILL);
      see(1);
      if (look?.mannequin === 'mesh') {
        useLines([0.16, 0.16, 0.16], 0);
        this.drawSides(this.body);
      }
    };
    const drawCloth = () => {
      gl.useProgram(this.solid);
      plain();
      see(draw?.clothAlpha ?? 1);
      const faces = draw?.faces ?? 'both';
      if (faces === 'both') gl.disable(gl.CULL_FACE);
      else {
        gl.enable(gl.CULL_FACE);
        gl.cullFace(faces === 'outside' ? gl.BACK : gl.FRONT);
      }
      gl.uniform1f(u('back'), draw?.back ?? 0.72);
      gl.uniform1f(u('painted'), this.painted ? 1 : 0);
      gl.bindVertexArray(this.cloth.vao);
      const mesh = look?.garment === 'mesh';
      if (mesh) {
        gl.enable(gl.POLYGON_OFFSET_FILL);
        gl.polygonOffset(1, 2);
      }
      for (const piece of this.pieces) {
        const f = this.fabrics.get(piece.fabric);
        gl.uniform3fv(u('color'), f ? hexToRgb(f.color) : [0.8, 0.8, 0.8]);
        if (f && !this.painted) {
          gl.uniform3fv(u('weftColor'), hexToRgb(f.weftColor));
          gl.uniform3f(u('weave'), WEAVE_NUMBER[f.weave], f.threads / 10, f.depth);
          gl.uniform2f(u('finish'), f.fuzz, f.roughness);
        }
        gl.drawElements(gl.TRIANGLES, piece.triangles * 3, gl.UNSIGNED_INT, piece.firstTriangle * 3 * 4);
      }
      gl.disable(gl.POLYGON_OFFSET_FILL);
      see(1);
      if (mesh) {
        useLines([0.18, 0.18, 0.18], 0);
        this.drawSides(this.cloth);
      }
    };
    const drawProps = () => {
      gl.useProgram(this.solid);
      plain();
      // Objects made elsewhere may be wound either way: both sides are drawn.
      gl.disable(gl.CULL_FACE);
      gl.bindVertexArray(this.props.vao);
      for (const range of this.propRanges) {
        const c = hexToRgb(range.color);
        gl.uniform3f(u('color'), c[0], c[1], c[2]);
        gl.drawElements(gl.TRIANGLES, range.triangles * 3, gl.UNSIGNED_INT, range.firstTriangle * 3 * 4);
      }
    };
    const body = this.bodyVisible && this.body.count > 0;
    const glass = bodyAlpha < 1;
    // What is opaque first; what is see-through, from the mannequin out.
    if (body && !glass) drawBody();
    if (this.props.count > 0 && (look?.show.objects ?? true) && !look?.alone) drawProps();
    if (body && glass && (draw?.clothAlpha ?? 1) < 1) drawBody();
    if (this.cloth.count > 0) drawCloth();
    if (body && glass && (draw?.clothAlpha ?? 1) === 1) drawBody();
    gl.disable(gl.CULL_FACE);
    for (const range of this.extra.ranges) {
      const own = range.kind === 'seams' || range.kind === 'lines' || range.kind === 'baselines';
      useLines(own ? [0.05, 0.05, 0.05] : (faint.map((v, i) => v + (ink[i]! - v) * 0.25) as Vec3), own ? 0.0004 : 0, range.kind === 'section');
      gl.bindVertexArray(this.extra.vao);
      gl.drawArrays(gl.LINES, range.first, range.points);
    }
    if (this.trims.count > 0 && !look?.alone) {
      gl.useProgram(this.solid);
      plain();
      gl.disable(gl.CULL_FACE);
      gl.bindVertexArray(this.trims.vao);
      for (const range of this.trimRanges) {
        gl.uniform3fv(u('color'), hexToRgb(range.color));
        gl.uniform2f(u('finish'), 0, 1 - 0.8 * range.shine);
        gl.drawElements(gl.TRIANGLES, range.triangles * 3, gl.UNSIGNED_INT, range.firstTriangle * 3 * 4);
      }
      plain();
    }
    if (this.pins.count > 0 && (look?.show.pins ?? true)) {
      // Pins are drawn over everything: one behind the body still has to be found.
      useLines(ink, 0, true);
      gl.disable(gl.DEPTH_TEST);
      gl.bindVertexArray(this.pins.vao);
      gl.drawArrays(gl.POINTS, 0, this.pins.count);
      gl.enable(gl.DEPTH_TEST);
    }
    gl.bindVertexArray(null);
  }

  /** The ray from the camera through a point of the canvas, given in page coordinates. */
  rayAt(clientX: number, clientY: number): Ray {
    const r = this.canvas.getBoundingClientRect();
    const half = halfTan(this.camera);
    const nx = ((clientX - r.left) / Math.max(r.width, 1)) * 2 - 1;
    const ny = 1 - ((clientY - r.top) / Math.max(r.height, 1)) * 2;
    const { eye, right, up, forward } = cameraFrame(this.camera);
    const sx = nx * half * (r.width / Math.max(r.height, 1));
    const sy = ny * half;
    if (this.camera.parallel) {
      const [x, y] = [sx * this.camera.distance, sy * this.camera.distance];
      return { origin: [0, 1, 2].map((k) => eye[k]! + right[k]! * x + up[k]! * y) as Vec3, direction: forward };
    }
    return { origin: eye, direction: normalize([forward[0] + right[0] * sx + up[0] * sy, forward[1] + right[1] * sx + up[1] * sy, forward[2] + right[2] * sx + up[2] * sy]) };
  }

  /** Where a ray meets the plane through `point` that faces the camera. */
  onViewPlane(ray: Ray, point: Vec3): Vec3 {
    const { forward } = cameraFrame(this.camera);
    const t = dot(sub(point, ray.origin), forward) / (dot(ray.direction, forward) || 1e-9);
    return [ray.origin[0] + ray.direction[0] * t, ray.origin[1] + ray.direction[1] * t, ray.origin[2] + ray.direction[2] * t];
  }

  // ---- pointer ------------------------------------------------------------------------------

  private listen(): void {
    const canvas = this.canvas;
    const pointers = new Map<number, { x: number; y: number; button: number }>();
    let pinch = 0;
    let hold: Hold | null = null;
    let wheel = 0;
    const letGo = () => {
      hold?.end();
      hold = null;
      canvas.style.cursor = '';
    };
    canvas.addEventListener('contextmenu', (e) => e.preventDefault());
    canvas.addEventListener('pointerdown', (e) => {
      canvas.setPointerCapture(e.pointerId);
      pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, button: e.button });
      pinch = 0;
      // A second finger means the view is being moved, not the cloth.
      if (pointers.size > 1) letGo();
      else if (this.wayOf(e) === 'use' && this.onGrab) {
        hold = this.onGrab(this.rayAt(e.clientX, e.clientY));
        if (hold) canvas.style.cursor = 'grabbing';
      }
    });
    const release = (e: PointerEvent) => {
      const moved = pointers.delete(e.pointerId) && !hold;
      pinch = 0;
      letGo();
      if (moved) this.onCamera?.();
    };
    canvas.addEventListener('pointerup', release);
    canvas.addEventListener('pointercancel', release);
    canvas.addEventListener('pointermove', (e) => {
      const p = pointers.get(e.pointerId);
      if (!p) {
        this.onHover?.(this.rayAt(e.clientX, e.clientY));
        return;
      }
      const dx = e.clientX - p.x;
      const dy = e.clientY - p.y;
      p.x = e.clientX;
      p.y = e.clientY;
      if (hold) {
        hold.move(this.rayAt(e.clientX, e.clientY));
        return;
      }
      if (pointers.size >= 2) {
        // Two fingers: their spread zooms, their shared movement pans.
        const [a, b] = [...pointers.values()];
        if (!a || !b) return;
        const spread = Math.hypot(a.x - b.x, a.y - b.y);
        if (pinch > 0 && spread > 0) this.zoom(pinch / spread);
        pinch = spread;
        this.pan(dx / 2, dy / 2);
      } else {
        const way = this.wayOf({ button: p.button, shiftKey: e.shiftKey, altKey: e.altKey, ctrlKey: e.ctrlKey, pointerType: e.pointerType });
        if (way === 'pan') this.pan(dx, dy);
        else if (way === 'zoom') this.zoom(Math.exp((dy - dx) * 0.006));
        else if (way === 'rotate' || this.navigation === 'looma' || e.pointerType === 'touch') this.orbit(dx, dy);
      }
      this.requestDraw();
    });
    canvas.addEventListener(
      'wheel',
      (e) => {
        e.preventDefault();
        this.zoom(Math.exp(e.deltaY * 0.0012));
        this.requestDraw();
        window.clearTimeout(wheel);
        wheel = window.setTimeout(() => this.onCamera?.(), 200);
      },
      { passive: false },
    );
  }

  /** What a button means: Looma's own way, or Maya's or 3ds Max's for people used to them. */
  private wayOf(e: { button: number; shiftKey: boolean; altKey: boolean; ctrlKey: boolean; pointerType?: string }): Way {
    if (e.pointerType === 'touch') return 'use';
    if (this.navigation === 'maya') {
      if (e.altKey) return e.button === 0 ? 'rotate' : e.button === 1 ? 'pan' : 'zoom';
      return e.button === 0 ? 'use' : 'pan';
    }
    if (this.navigation === '3ds-max') {
      if (e.button === 1) return e.altKey ? (e.ctrlKey ? 'zoom' : 'rotate') : 'pan';
      return e.button === 0 ? 'use' : 'pan';
    }
    if (e.button === 0 && e.altKey) return 'rotate';
    return e.button === 0 && (!e.shiftKey || this.measuring) ? 'use' : 'pan';
  }

  orbit(dx: number, dy: number): void {
    this.camera.yaw -= dx * 0.4;
    this.camera.pitch = Math.max(-90, Math.min(90, this.camera.pitch + dy * 0.4));
    this.requestDraw();
  }

  private zoom(factor: number): void {
    this.camera.distance = Math.max(300, Math.min(20000, this.camera.distance * factor));
  }

  private pan(dx: number, dy: number): void {
    const { right, up } = cameraFrame(this.camera);
    // One pixel is this many millimetres at the target's distance.
    const scale = (2 * this.camera.distance * halfTan(this.camera)) / Math.max(this.canvas.clientHeight, 1);
    const t = this.camera.target;
    this.camera.target = [t[0] - (right[0] * dx - up[0] * dy) * scale, t[1] - (right[1] * dx - up[1] * dy) * scale, t[2] - (right[2] * dx - up[2] * dy) * scale];
  }
}
