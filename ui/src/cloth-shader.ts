// The fragment shader of everything solid in the fitting room. It is the same shading, formula by formula,
// as the engine's own pictures (render.rs), with the same names, so what the command line draws matches the
// screen: a change here is a change there.

export const CLOTH_FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
in vec3 vNormal;
in vec3 vPosition;
in vec2 vFlat;
in vec3 vPaint;

// 1 when every point brings its own colour: a map, a grey, a piece's own.
uniform float painted;
uniform float alpha;
// The plane that cuts the room: a point of it, and the side that is hidden (nothing: no cut).
uniform vec3 cutAt;
uniform vec3 cutAway;

// The material. See render::Material.
uniform vec3 warp;
uniform vec3 weft;
// Weave (0 none), threads per mm, depth, fuzz.
uniform vec4 weave;
// Roughness, metalness, reflection, opacity.
uniform vec4 surface;
uniform vec3 specular;
uniform vec3 emission;
uniform int kind;
uniform vec3 colors[5];
uniform vec4 amounts;
// From the pattern to the colour picture, to the fabric, and to the other pictures: a row each for x and y.
uniform vec3 onto[2];
uniform vec3 fabric[2];
uniform vec3 laid[2];
uniform ivec3 has;
uniform sampler2D colorMap;
uniform sampler2D surfaceMap;
uniform sampler2D normalMap;

// 0 draws everything, 1 only what hides what is behind it, 2 only what does not.
uniform int pass_;
// A picture lying on the cloth: what is shown of it, whether it comes again, what is outside it.
uniform int decal;
uniform vec4 frame;
uniform ivec2 tile;
uniform int fill_;
uniform vec3 fillColor;
uniform float lift;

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
vec2 at(vec3 m[2], vec2 p) { return vec2(dot(m[0], vec3(p, 1.0)), dot(m[1], vec3(p, 1.0))); }

// A number from 0 to 1 for a place on a grid: textures::chance.
float chance(ivec2 p) {
  uint h = uint(p.x) * 374761393u + uint(p.y) * 668265263u;
  h = (h ^ (h >> 13u)) * 1274126177u;
  return float((h ^ (h >> 16u)) & 65535u) / 65535.0;
}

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

// The light and dark of the pores of leather, fading when they are too small to see.
float grain(vec2 p, float pixel) {
  ivec2 cell = ivec2(floor(p));
  float first = 9.0;
  float second = 9.0;
  for (int i = -1; i <= 1; i++) {
    for (int j = -1; j <= 1; j++) {
      ivec2 c = cell + ivec2(i, j);
      float d = length(vec2(c) + vec2(chance(c), chance(c + ivec2(71, -37))) - p);
      if (d < first) { second = first; first = d; } else { second = min(second, d); }
    }
  }
  float seen = clamp(1.4 - 1.6 * pixel, 0.0, 1.0);
  return 1.0 - 0.45 * seen * (1.0 - smoothstep(0.0, 0.28, second - first));
}

// How much of the room each kind mirrors.
const float MIRROR[12] = float[12](0.0, 0.5, 0.3, 0.0, 0.4, 1.0, 0.9, 1.0, 0.0, 0.9, 0.35, 0.0);

// The room as a surface mirrors it: lighter above, and a window where the key and the fill are.
float room(vec3 r, float rough, vec3 key, vec3 fillDir) {
  float sky = 0.16 + 0.55 * smoothstep(-0.5, 0.9, dot(r, up));
  float lo = 0.86 - 0.6 * rough;
  float sharp_ = sky + 2.4 * keyLight.w * smoothstep(lo, 0.96, dot(r, key)) + 2.0 * fillLight.w * smoothstep(lo, 0.96, dot(r, fillDir));
  return mix(sharp_, 0.45, rough * 0.6);
}

void main() {
  if (dot(vPosition - cutAt, cutAway) > 0.0) discard;
  // How the room changes along the pattern, and how many millimetres a pixel covers.
  vec3 px = dFdx(vPosition);
  vec3 py = dFdy(vPosition);
  vec2 fx = dFdx(vFlat);
  vec2 fy = dFdy(vFlat);
  float det = fx.x * fy.y - fx.y * fy.x;
  vec3 alongX = vec3(0.0);
  vec3 alongY = vec3(0.0);
  if (abs(det) > 1e-12) {
    alongX = (px * fy.y - py * fx.y) / det;
    alongY = (py * fx.x - px * fy.x) / det;
  }
  vec3 n = normalize(vNormal);
  vec2 flat_ = vFlat;
  if (decal == 1) flat_ -= vec2(dot(alongX, forward), dot(alongY, forward)) * lift / max(abs(dot(n, forward)), 0.2);
  vec2 on = at(onto, flat_);
  vec2 dx = vec2(dot(onto[0].xy, fx), dot(onto[1].xy, fx));
  vec2 dy = vec2(dot(onto[0].xy, fy), dot(onto[1].xy, fy));
  bool filled = false;
  if (decal == 1) {
    vec2 size = frame.zw - frame.xy;
    if (tile.x == 1) on.x = frame.x + mod(on.x - frame.x, size.x);
    if (tile.y == 1) on.y = frame.y + mod(on.y - frame.y, size.y);
    if (on.x < frame.x || on.x > frame.z || on.y < frame.y || on.y > frame.w) discard;
    if (on.x < 0.0 || on.x > 1.0 || on.y < 0.0 || on.y > 1.0) {
      if (fill_ == 0) discard;
      if (fill_ == 1) on = clamp(on, 0.001, 0.999);
      if (fill_ == 3) filled = true;
    }
  }
  vec3 warpLin = toLinear(painted > 0.5 ? vPaint : filled ? fillColor : warp);
  vec3 cloth = warpLin;
  float relief = 1.0;
  float seeAlpha = surface.w;
  if (has.x == 1 && !filled) {
    vec4 c = textureGrad(colorMap, on, dx, dy);
    cloth = warpLin * toLinear(c.rgb);
    seeAlpha *= c.a;
  }
  vec2 onFabric = at(fabric, flat_);
  float pixel = max(length(fx), length(fy));
  if (weave.x > 0.5 && painted < 0.5) {
    vec3 weftLin = has.x == 1 ? cloth : toLinear(weft);
    vec2 threads = onFabric * weave.y;
    vec2 cell = floor(threads);
    vec2 in_ = fract(threads) - 0.5;
    float upper = warpUp(cell, weave.x);
    // Each thread is a cylinder: bright along its middle, dark where it dives under the next.
    float across = upper > 0.5 ? in_.x : in_.y;
    float round_ = 1.0 - 4.0 * across * across;
    vec3 near = mix(weftLin, cloth, upper);
    vec3 far = mix(weftLin, cloth, warpShare(weave.x));
    // Fades out as a thread gets narrower than two pixels, so the weave never shimmers.
    float seen = clamp(1.6 - 2.4 * max(fwidth(threads.x), fwidth(threads.y)), 0.0, 1.0);
    cloth = mix(far, near, seen);
    relief = mix(1.0, 0.55 + 0.6 * round_, seen * weave.z);
  }
  if (kind == 4 && has.z == 0) relief *= grain(onFabric * 1.1, pixel * 1.1);
  float rough = surface.x;
  float metal = kind == 5 ? 1.0 : surface.y;
  // Under a print the cloth's own pictures lie where the cloth has them.
  vec2 under = laid[0] == vec3(0.0) && laid[1] == vec3(0.0) ? on : at(laid, flat_);
  vec3 lay0 = laid[0] == vec3(0.0) && laid[1] == vec3(0.0) ? onto[0] : laid[0];
  vec3 lay1 = laid[0] == vec3(0.0) && laid[1] == vec3(0.0) ? onto[1] : laid[1];
  vec2 ux = vec2(dot(lay0.xy, fx), dot(lay1.xy, fx));
  vec2 uy = vec2(dot(lay0.xy, fy), dot(lay1.xy, fy));
  if (has.y == 1) {
    vec4 c = textureGrad(surfaceMap, under, ux, uy);
    rough *= c.g;
    metal *= c.b;
  }
  float tone = gl_FrontFacing ? 1.0 : back;
  if (dot(n, forward) > 0.0) n = -n;
  if (has.z == 1) {
    vec3 c = textureGrad(normalMap, under, ux, uy).rgb * 2.0 - 1.0;
    float side = sign(lay0.x * lay1.y - lay0.y * lay1.x);
    vec3 t = normalize(alongX * lay1.y * side - alongY * lay1.x * side);
    vec3 b = normalize(alongX * lay0.y * side - alongY * lay0.x * side);
    n = normalize(t * c.x + b * c.y + n * max(c.z, 0.05));
  }
  vec3 key = toRoom(keyLight);
  vec3 fillDir = toRoom(fillLight);
  float diffuse = ambient + keyLight.w * max(dot(n, key), 0.0) + fillLight.w * max(dot(n, fillDir), 0.0);
  float grazing = clamp(1.0 + dot(n, forward), 0.0, 1.0);
  float edge = pow(grazing, 3.0) * rimLight.w * max(dot(n, toRoom(rimLight)), 0.0);
  // Highlights of the key light, sharper and stronger the smoother the surface.
  float shine = 1.0 - rough;
  vec3 halfWay = normalize(key - forward);
  float glint = pow(max(dot(n, halfWay), 0.0), mix(6.0, 90.0, shine * shine)) * shine * shine * 0.55;
  float haze = pow(grazing, 2.5) * weave.w * 0.35;
  vec3 spec = toLinear(specular);
  float gain = surface.z * 2.0;
  if (kind == 2) {
    // Satin. Threads that all lie one way throw the light in a band across them.
    vec3 warpWay = alongY * fabric[0].x - alongX * fabric[0].y;
    vec3 t = normalize(warpWay - n * dot(warpWay, n));
    float across = sqrt(max(1.0 - pow(dot(t, halfWay), 2.0), 0.0));
    glint = glint * 0.4 + pow(across, 12.0 + 70.0 * shine * shine) * sqrt(max(dot(n, key), 0.0)) * (0.10 + 0.5 * shine);
  } else if (kind == 3) {
    // Velvet. The pile swallows the light that comes straight in and glows at the sides.
    cloth *= 0.42 + 0.9 * pow(grazing, 1.5);
  } else if (kind == 9) {
    float t = clamp(1.0 - grazing, 0.0, 0.9999) * 4.0;
    int k = int(t);
    cloth = mix(cloth, mix(toLinear(colors[k]), toLinear(colors[k + 1]), fract(t)), amounts.y);
  } else if (kind == 11) {
    float soft = (1.0 - amounts.x) * 0.5 + 0.005;
    float border = 0.5 + 0.5 * amounts.y;
    float day = smoothstep(border - soft, border + soft, dot(n, key) * 0.5 + 0.5);
    float rim = pow(clamp(grazing + amounts.w, 0.0, 1.0), amounts.z);
    vec3 c = cloth * mix(toLinear(colors[0]), vec3(1.0), day) * 0.95 + toLinear(colors[1]) * rim + toLinear(emission);
    if ((pass_ == 1 && seeAlpha < 0.995) || (pass_ == 2 && seeAlpha >= 0.995) || seeAlpha < 0.004) discard;
    outColor = vec4(toSrgb(min(c, vec3(1.0))), alpha * seeAlpha);
    return;
  }
  float mirror = max(max(MIRROR[kind], metal), max(gain - 1.0, 0.0) * 0.6);
  vec3 c = cloth * (diffuse * relief * tone + haze) * (1.0 - 0.85 * metal) + edge + glint * tone * gain * spec;
  if (mirror > 0.0) {
    vec3 r = forward - n * (2.0 * dot(n, forward));
    float around = room(r, rough, key, fillDir) * (0.6 + 0.4 * relief);
    float rising = pow(grazing, 5.0) * (1.0 - 0.7 * rough);
    vec3 straight = mix(vec3(0.05 * gain), cloth * (0.6 + 0.4 * gain), metal);
    c += around * mix(straight, vec3(1.0), rising) * spec * mirror * tone;
  }
  if (kind == 10) {
    float per = 0.35 + amounts.x * 0.02;
    vec2 grid = onFabric * per;
    ivec2 cell = ivec2(floor(grid));
    vec2 lean = vec2(chance(cell), chance(cell + ivec2(91, -17))) - 0.5;
    vec3 flake = normalize(n + right * lean.x + up * lean.y);
    float flash_ = smoothstep(0.955, 0.985, dot(flake, halfWay)) * 1.6 + 0.12;
    float seen = clamp(1.5 - pixel * per, 0.15, 1.0);
    if (length(fract(grid) - 0.5) < 0.36) {
      vec3 own = 1.0 + (vec3(chance(cell + ivec2(0, 311)), chance(cell + ivec2(7, 311)), chance(cell + ivec2(14, 311))) - 0.5) * 2.0 * amounts.y;
      c += toLinear(colors[0]) * own * flash_ * seen;
    }
  }
  if (kind == 7) seeAlpha *= min(amounts.x + 0.08 + pow(grazing, 3.0) + glint, 1.0);
  // Seen at a slant there is more of it to look through.
  else if (seeAlpha < 1.0 && surface.w < 1.0) seeAlpha = 1.0 - pow(max(1.0 - seeAlpha, 0.0), 1.0 / max(1.0 - grazing, 0.2));
  if (seeAlpha < 0.004 || (pass_ == 1 && seeAlpha < 0.995) || (pass_ == 2 && seeAlpha >= 0.995)) discard;
  c = min(c + toLinear(emission), vec3(1.0));
  outColor = vec4(toSrgb(c), alpha * seeAlpha);
}`;
