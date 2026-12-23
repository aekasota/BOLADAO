/**
 * The visualizations. Each one has a `paint` shader for the screen and, when it leaves trails, a
 * `step` shader that keeps drawing over its own last frame in a smaller field.
 */
import { calmSound, POINTS, type Sound } from "./signal";

export const VISUALS = ["alchemy", "water", "tunnel", "galaxy", "plasma", "bars", "scope"] as const;
export type VisualId = (typeof VISUALS)[number];

const VERTEX = `#version 300 es
in vec2 a;
out vec2 uv;
void main() {
  uv = a * .5 + .5;
  gl_Position = vec4(a, 0, 1);
}`;

const COMMON = `#version 300 es
precision highp float;
uniform sampler2D prev, snd;
uniform vec2 size;
uniform float t, flow, travel, k, bass, mid, high, beat, hue, life;
#define PI 3.14159265
float band(float x) { return texture(snd, vec2(x * .992 + .004, .17)).r; }
float wav(float x) { return texture(snd, vec2(x * .992 + .004, .5)).r; }
float peak(float x) { return texture(snd, vec2(x * .992 + .004, .83)).r; }
float hash(vec2 p) {
  p = fract(p * vec2(.1031, .1030));
  p += dot(p, p.yx + 33.33);
  return fract((p.x + p.y) * p.x * 7.13);
}
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y);
}
mat2 turn(float c) { return mat2(cos(c), -sin(c), sin(c), cos(c)); }
vec3 hsv(float h, float s, float v) {
  vec3 c = abs(fract(h + vec3(0, 2. / 3., 1. / 3.)) * 6. - 3.) - 1.;
  return v * mix(vec3(1), clamp(c, 0., 1.), s);
}`;

const FRAGMENT = `${COMMON}
in vec2 uv;
out vec4 o;
`;

/** Every picture sinks into its own colour once the song pauses: a plain dimming would turn the white to grey. */
const LIGHT = "o = vec4(c * mix(hsv(hue, .66, .60), vec3(1), life), 1);";

const ALCHEMY_LINES = `
// Distance to a zigzag that climbs the middle; its corners follow the wave.
float strand(vec2 p, float seed) {
  const float N = 13.;
  float y = (p.y / .92 + .5) * N, i = clamp(floor(y), 0., N - 1.);
  vec2 e = vec2(i, i + 1.);
  vec2 bend = sin(e / N * PI) * (.085 * sin(e * 1.75 + seed + t * 1.1) + .17 * vec2(wav(e.x / N), wav(e.y / N)));
  float slope = (bend.y - bend.x) / (.92 / N);
  float d = abs(p.x - mix(bend.x, bend.y, clamp(y - i, 0., 1.))) / sqrt(1. + slope * slope);
  return max(d, abs(p.y) - .46);
}
float lines(vec2 p, float w) {
  float r = length(p), m = abs(atan(p.y, p.x)) / PI;
  float d = abs(r - (.355 + .035 * bass + .05 * wav(m)));
  vec2 q = turn(.32 * sin(t * .17)) * p;
  d = min(d, min(strand(q, 0.), strand(-q, 0.)));
  float l = smoothstep(w * 1.5, w * .5, d);
  // The spectrum as a burst of needles on the left.
  float u = atan(p.y, -p.x) / 1.15 + .5, n = u * 54., id = floor(n);
  if (u > 0. && u < 1.) {
    float side = abs(u - .5) * 2., from = .50 - .05 * side + .05 * hash(vec2(id, 7.));
    float len = (.07 + .46 * band(side * .72)) * (.35 + .65 * hash(vec2(id, 3.))) * (1. - side * side);
    float along = (r - from) / max(len, .001), half_ = .52 * (1. - along);
    float soft = w * 54. / 1.15 / max(r, .1);
    l = max(l, step(0., along) * step(along, 1.) * smoothstep(half_ + soft * .5, half_ - soft * .5, abs(fract(n) - .5)));
  }
  return l;
}`;

const WATER_DRIFT = `
// Where a point of the water was one step ago.
vec2 drift(vec2 p) {
  vec2 w = .0040 * vec2(sin(p.y * 13. + t * 1.1) + .8 * sin(p.y * 31. - t * 1.7), cos(p.x * 12. - t * .9) + .8 * cos(p.x * 27. + t * 1.3));
  return turn(-.010 * k) * p * pow(.991 - .012 * bass, k) + w * k;
}`;

interface Look {
  /** Starting hue; it drifts while the music plays. */
  hue: number;
  step?: string;
  paint: string;
  /** Points added over the field, with their vertex shader. */
  dots?: { count: number; vertex: string };
}

const LOOKS: Record<VisualId, Look> = {
  // Rays that burst from the middle, with a ragged ring, two zigzags and a jagged spectrum.
  alchemy: {
    hue: 0.963,
    step: `${FRAGMENT}${ALCHEMY_LINES}
void main() {
  vec2 asp = vec2(size.x / size.y, 1), p = (uv - .5) * asp;
  float r = length(p), m = abs(atan(p.y, p.x)) / PI;
  vec2 d = p / max(r, 1e-4), q = turn(.004 * sin(t * .21) * k) * p * pow(.957 - .04 * bass, k);
  vec4 f = texture(prev, q / asp + .5);
  float broad = noise(d * 1.15 + vec2(t * .24, -t * .19)), fine = noise(d * 6. + t * .8), hair = noise(d * 17. - t * 2.1);
  float ray = smoothstep(.34, .80, broad * .72 + fine * .34 + (hair - .5) * .62 + .5 * (band(m * .7) - .3));
  float e = .10 + .05 * bass + .04 * fine;
  float v = mix(f.r, ray, smoothstep(e * 1.7, e, r) * min(1., .5 * k));
  v += (noise(d * 46. + t * 1.7) - .5) * .085 * k * smoothstep(.12, .5, r) * life;
  v = mix(v, .52, .006 * k);
  float g = max(f.g * pow(.78, k), lines(p, 1.6 / size.y));
  o = vec4(clamp(v, 0., 1.), g, 0, 1);
}`,
    paint: `${FRAGMENT}${ALCHEMY_LINES}
void main() {
  vec2 p = (uv - .5) * vec2(size.x / size.y, 1);
  float r = length(p);
  vec2 d = p / max(r, 1e-4), f = texture(prev, uv).rg;
  float v = f.r;
  // The core: a torn dark flower with a lit heart.
  float torn = noise(d * 4. + t * .7) + .45 * noise(d * 13. - t * 1.3);
  float R = (.07 + .06 * bass + .03 * beat) * (.45 + torn * 1.1) * (1. + .6 * pow(abs(d.x), 5.));
  v = mix(v, .04, .9 * smoothstep(R * 2.5, R * 1.3, r));
  v = mix(v, 1.04 - .5 * pow(r / R, 2.), smoothstep(R * 1.08, R * .9, r));
  vec3 c = v < .5 ? mix(hsv(hue, .97, .30), hsv(hue, .86, .80), v * 2.) : mix(hsv(hue, .86, .80), hsv(hue, .09, 1.), v * 2. - 1.);
  c = mix(c, hsv(hue, .10, 1.), clamp(f.g, 0., 1.) * .42);
  c = mix(c, vec3(1), lines(p, 1.3 / size.y + .0014) * .96);
  ${LIGHT}
}`,
  },

  // A lit blob with teeth and a beam across it, melting outwards; every shape has a dark edge.
  water: {
    hue: 0.652,
    step: `${FRAGMENT}${WATER_DRIFT}
void main() {
  vec2 asp = vec2(size.x / size.y, 1), p = (uv - .5) * asp;
  float r = length(p), a = atan(p.y, p.x) / (2. * PI) + .5;
  float v = texture(prev, drift(p) / asp + .5).r * pow(.985, k) - (.020 + .045 * noise(p * 9. + vec2(t * .5, -t * .4))) * k;
  // A blob with a torn edge, inside a band of small curls: half of the curls fall under the dark edge.
  vec2 d = p / max(r, 1e-4);
  float curl = noise(p * 26. + vec2(t * .7, -t * .5)), torn = noise(p * 11. - vec2(t * .4, t * .3));
  float R = .165 + .10 * bass + .05 * (noise(d * 2.4 + t * .4) - .5) + .02 * beat;
  float edge = r + .11 * (torn - .5) + .04 * (curl - .5);
  float s = smoothstep(R + .010, R - .010, edge) * (.84 + .16 * smoothstep(R, 0., r));
  s *= 1. - .8 * smoothstep(.66, .74, curl) * smoothstep(R * .60, R * .75, r);
  float far = R + .050 + .09 * band(.12 + .5 * abs(a - .5));
  s = max(s, smoothstep(.50, .66, curl) * (.55 + .4 * torn) * smoothstep(far, far - .02, edge) * step(R, edge));
  // Two fans: over the beam on one side and under it on the other.
  float x = abs(p.x), y = p.y * sign(p.x);
  float top = pow(max(x - .24, 0.), 1.25) * (.22 + .62 * band(.06 + x * .35)) + .03 * noise(vec2(p.x * 9., t * .8)) * smoothstep(.2, .4, x);
  s = max(s, step(0., y) * smoothstep(top, top * .8, y) * mix(.92, .56, clamp(y / max(top, .001), 0., 1.)));
  s = max(s, smoothstep(.02 + .02 * high, .004, abs(p.y - .035 * wav(uv.x))) * .98);
  o = vec4(clamp(max(v, s), 0., 1.), 0, 0, 1);
}`,
    paint: `${FRAGMENT}${WATER_DRIFT}
void main() {
  vec2 asp = vec2(size.x / size.y, 1), p = (uv - .5) * asp;
  // Each step prints the shapes once: averaged over the way of one step, the prints join into one surface.
  vec2 way = (p - drift(p)) / asp;
  float v = 0., r = length(p);
  for (float i = -.6; i < .7; i += .2) v += texture(prev, uv + way * i).r / 7.;
  float deep = 1.08 - .62 * r + .13 * sin(r * 13. - t * 1.4) + .30 * (noise(p * 2.4 + t * .15) - .5);
  vec3 c = mix(hsv(hue, 1., .34), hsv(hue, .87, 1.), clamp(deep, 0., 1.));
  vec3 lit = mix(hsv(hue, .62, .90), hsv(hue, .02, 1.), smoothstep(.48, .92, v));
  c = mix(c, hsv(hue + .01, 1., .34), .85 * smoothstep(.30, .40, v));
  c = mix(c, lit, smoothstep(.43, .49, v));
  float line = abs(p.y - .035 * wav(uv.x));
  c = mix(c, vec3(1), smoothstep(1.4 / size.y + .004, .001, line));
  ${LIGHT}
}`,
  },

  // A flight down a tube whose tiles carry the last seconds of the spectrum towards the viewer.
  tunnel: {
    hue: 0.52,
    // The field is a history: x is the pitch, y the age.
    step: `${FRAGMENT}
void main() {
  float shift = k * life / size.y;
  o = uv.y < max(shift, 1. / size.y) ? vec4(band(uv.x), beat, 0, 1) : texture(prev, uv - vec2(0, shift));
}`,
    paint: `${FRAGMENT}
void main() {
  vec2 p = (uv - .5) * vec2(size.x / size.y, 1);
  float r0 = length(p);
  p -= .17 * vec2(sin(t * .43), .7 * cos(t * .31)) * (1. - smoothstep(0., 1., r0));
  float r = max(length(p), .002), Z = .62 / r, far = 11.;
  float a = atan(p.y, p.x) / (2. * PI) + t * .012 + .06 * sin(Z * .22 - t * .3);
  const float SIDES = 28.;
  float ring = Z * 1.6 + travel, u = fract(a) * SIDES, id = floor(ring);
  float pitch = abs(fract((floor(u) + .5) / SIDES * 2.) * 2. - 1.);
  float age = (far - (id + .5 - travel) / 1.6) * 15. / float(textureSize(prev, 0).y);
  vec2 past = texture(prev, vec2(pitch * .86, clamp(age, .004, .99))).rg;
  float lit = pow(past.r, 1.8) * (.65 + .6 * hash(vec2(floor(u), id)));
  // Joints between tiles, gone where they would be thinner than a pixel.
  float wz = fwidth(Z) * 1.6, wu = SIDES / (2. * PI * r) / size.y;
  vec2 f = vec2(fract(u), fract(ring));
  vec2 edge = smoothstep(vec2(0), vec2(.03 + wu, .03 + wz), min(f, 1. - f) - vec2(.018));
  float tile = mix(1., edge.x * edge.y, smoothstep(.7, .25, max(wz, wu)));
  float fog = smoothstep(far, 1.5, Z);
  float h = hue + .13 * (1. - fog) + .05 * lit;
  vec3 c = mix(hsv(h, .95, .24), hsv(h, .85, .95), smoothstep(.02, .70, lit));
  c = mix(c, hsv(h, .15, 1.), smoothstep(.62, 1., lit));
  c *= mix(.10, 1., tile) * (.30 + .85 * fog);
  // Glass: a highlight along the top of each tile.
  c *= 1.10 - .30 * f.y + (.10 + .35 * lit) * (1. - 2.4 * length(f - .5));
  c += hsv(h, .4, .22) * tile * smoothstep(.10, .03, abs(f.y - .12)) * fog;
  c += hsv(h, .35, 1.) * past.g * .25 * tile;
  float glow = .62 / Z;
  c = mix(c, hsv(hue + .16, .22, 1.), smoothstep(.15 + .05 * bass, .035, glow));
  ${LIGHT}
}`,
  },

  // A tilted spiral of dust; every grain belongs to a pitch and flies out with it.
  galaxy: {
    hue: 0.76,
    step: `${FRAGMENT}
void main() {
  vec2 asp = vec2(size.x / size.y, 1), p = (uv - .5) * asp;
  vec2 q = turn(-.008 * k) * p * pow(.990, k);
  o = vec4(texture(prev, q / asp + .5).rg * pow(.86, k), 0, 1);
}`,
    dots: {
      count: 1500,
      vertex: `${COMMON}
out vec2 tone;
void main() {
  float i = float(gl_VertexID), u = hash(vec2(i, 1.)), s = hash(vec2(i, 5.)), w = hash(vec2(i, 9.));
  float b = texture(snd, vec2(u * .8, .17)).r;
  float arm = floor(w * 3.) / 3. * 2. * PI, R = .05 + .85 * pow(u, .8);
  float a = arm + R * 5.2 + (s - .5) * (1.5 - R) * 1.1 - flow * (.24 + .16 / (R + .25));
  R += .20 * b * (.4 + .6 * s) + .05 * bass;
  vec3 at = vec3(R * cos(a), (hash(vec2(i, 13.)) - .5) * (.10 + .30 * b), R * sin(a));
  float lean = .95 + .22 * sin(t * .13);
  at.yz = mat2(cos(lean), -sin(lean), sin(lean), cos(lean)) * at.yz;
  float near = 1. / (1.75 - at.z);
  vec2 xy = at.xy * near * 1.62;
  gl_Position = vec4(xy.x * 2. * size.y / size.x, xy.y * 2., 0, 1);
  gl_PointSize = max(1.5, (.0052 + .017 * b * s) * near * 1.7 * size.y);
  tone = vec2(.16 + 1.15 * b * b, u) * (.45 + near);
}`,
    },
    paint: `${FRAGMENT}
void main() {
  vec2 p = (uv - .5) * vec2(size.x / size.y, 1), f = texture(prev, uv).rg;
  vec2 q = p * vec2(1., 1.7);
  float v = 1. - exp(-f.r * 1.5), out_ = clamp(f.g / max(f.r, .001), 0., 1.);
  float heart = exp(-dot(q, q) * (62. - 26. * bass)) * (.75 + .5 * beat), haze = exp(-dot(q, q) * 5.);
  float h = hue + .16 * out_;
  vec3 c = hsv(hue + .04, .9, .20) * haze + hsv(hue, .9, .05);
  c += v < .5 ? hsv(h, .82, v * 1.9) : mix(hsv(h, .82, .95), vec3(1), v * 2. - 1.);
  // Fixed stars behind it.
  vec2 g = floor(uv * vec2(150. * size.x / size.y, 150.));
  float star = step(.9965, hash(g)) * (.35 + .35 * sin(t * 2. + hash(g.yx) * 40.));
  c += star * (1. - haze) * (1. - v);
  c += hsv(hue + .10, .55, 1.) * heart + exp(-dot(q, q) * 190.) * (.9 + .5 * beat);
  ${LIGHT}
}`,
  },

  // Liquid metal of moving waves with cycling colours.
  plasma: {
    hue: 0.86,
    paint: `${FRAGMENT}
float height(vec2 q) {
  float v = sin(q.x * 1.9 + flow * .55 + 1.2 * sin(q.y * 1.1 - t * .21));
  v += sin(q.y * 2.6 - flow * .42 + 1.5 * sin(q.x * 1.4 + t * .33));
  v += sin((q.x - q.y) * 1.7 + t * .37);
  vec2 c = q - 1.1 * vec2(sin(t * .29), cos(t * .23));
  v += 1.3 * sin(length(c) * (3.4 + 1.2 * bass) - flow * 1.5);
  v += .8 * mid * sin(q.x * 6. + sin(q.y * 5. + t) * 1.4);
  return v / 5.;
}
void main() {
  vec2 p = (uv - .5) * vec2(size.x / size.y, 1), q = p * (3.0 - .6 * bass);
  float v = height(q);
  vec2 e = vec2(.03, 0), g = vec2(height(q + e.xy) - v, height(q + e.yx) - v) / e.x;
  vec3 n = normalize(vec3(-g * 1.35, 1.)), l = normalize(vec3(-.55, .75, .75));
  float lit = max(dot(n, l), 0.), shine = pow(max(dot(n, normalize(l + vec3(0, 0, 1))), 0.), 38.);
  float cycle = v * 1.5 + flow * .07, h = hue + .13 * sin(cycle * 2. * PI);
  vec3 c = hsv(h, .90 - .15 * v, .30 + .85 * lit) * (.72 + .42 * sin(cycle * 4. * PI + 1.));
  c = max(c, hsv(h, 1., .12));
  float band_ = abs(fract(v * 7. - flow * .12) - .5) / (fwidth(v * 7.) + .001);
  c += hsv(h + .08, .35, .5) * smoothstep(1.6, .4, band_) * (.25 + .75 * high);
  c += vec3(1., .98, .95) * shine * (.55 + .55 * beat);
  ${LIGHT}
}`,
  },

  // Columns of small blocks with falling caps and a reflection.
  bars: {
    hue: 0.57,
    paint: `${FRAGMENT}
void main() {
  // Whole pixels, so every block of every column has the same size.
  float u = max(1., floor(size.y / 150. + .5)), pitch = 8. * u;
  float n = floor(size.x / pitch), left = floor((size.x - n * pitch + u) / 2.);
  vec2 g = gl_FragCoord.xy - vec2(left, 0.);
  float i = floor(g.x / pitch), x = (i + .5) / n, on = step(0., i) * step(i, n - 1.) * step(mod(g.x, pitch), 7. * u - .5);
  float floor_ = floor(size.y * .15), tall = size.y * .80, y = g.y - floor_;
  float below = step(y, 0.);
  y = abs(y);
  float level = max(band(x * .97), .012), rows = 3. * u;
  float h = floor(level * tall / rows + .5) * rows, cap = max(floor(peak(x * .97) * tall / rows + .5), 1.) * rows;
  float block = step(mod(y, rows), 2. * u - .5) * on, up = y / tall;
  vec3 low = hsv(hue + .03, .92, .72), top = hsv(hue - .10, .55, 1.);
  vec3 c = vec3(0);
  c += hsv(hue, .8, .10) * block * step(y, tall);
  vec3 lit = mix(low, top, smoothstep(0., .85, up));
  // Rounded light across each column.
  float across = mod(g.x, pitch) / (7. * u);
  lit *= .82 + .42 * smoothstep(.75, .15, abs(across - .32));
  c = mix(c, lit, block * step(y, h));
  c = mix(c, vec3(.92, .97, 1.), step(cap + u, y) * step(y, cap + 2. * u + .5) * on);
  c *= mix(1., .55 * smoothstep(.24, 0., up), below);
  c += hsv(hue, .7, .35) * step(abs(g.y - floor_), .5 * u);
  c += hsv(hue, .9, .10) * (1. - block) * (.3 + .7 * bass) * smoothstep(.9, 0., up);
  ${LIGHT}
}`,
  },

  // A green tube with the wave drawn by its beam; old traces open like a curtain.
  scope: {
    hue: 0.36,
    step: `${FRAGMENT}
void main() {
  vec2 q = vec2(.5 + (uv.x - .5) * pow(.997, k), .5 + (uv.y - .5) * pow(.968 - .02 * bass, k));
  float v = texture(prev, q).r * pow(.925, k), w = 1.3 / size.y, e = 1. / size.x;
  float a = .5 + .40 * wav(uv.x), slope = .40 * (wav(uv.x + e) - wav(uv.x - e)) * size.x / 2. / (size.x / size.y);
  float d = abs(uv.y - a) / sqrt(1. + slope * slope);
  o = vec4(max(v, smoothstep(w * 2.2, w * .4, d) * .9), 0, 0, 1);
}`,
    paint: `${FRAGMENT}
void main() {
  float v = texture(prev, uv).r, e = 1.5 / size.x, w = 1.2 / size.y + .0022, wide = size.x / size.y;
  float a = .5 + .40 * wav(uv.x), slope = .40 * (wav(uv.x + e) - wav(uv.x - e)) / (2. * e) / wide;
  float d = abs(uv.y - a) / sqrt(1. + slope * slope);
  // Graticule: ten squares tall, with ticks on the axes.
  vec2 g = (uv - .5) * vec2(wide, 1.) * 8., px = vec2(8. / size.y);
  vec2 near = abs(fract(g + .5) - .5), tick = abs(fract(g * 5. + .5) - .5) / 5.;
  float grid = max(step(near.x, px.x * .5), step(near.y, px.y * .5)) * .30;
  grid = max(grid, .5 * max(step(abs(g.x), px.x * .5), step(abs(g.y), px.y * .5)));
  grid = max(grid, .5 * max(step(tick.x, px.x * .5) * step(abs(g.y), .10), step(tick.y, px.y * .5) * step(abs(g.x), .10)));
  float glass = 1. - .55 * dot(uv - .5, (uv - .5) * 1.7);
  vec3 c = hsv(hue, .92, .085 + .05 * bass) * glass + hsv(hue, .75, .42) * grid * glass;
  c += hsv(hue, .92, .85) * pow(v, 1.5) * .75;
  c += hsv(hue, .75, 1.) * exp(-d * d * 1500.) * .45;
  c = mix(c, hsv(hue, .16, 1.), smoothstep(w * 1.5, w * .5, d));
  ${LIGHT}
}`,
  },
};

const DOT = `#version 300 es
precision highp float;
in vec2 tone;
out vec4 o;
void main() {
  vec2 p = gl_PointCoord * 2. - 1.;
  float v = max(0., 1. - dot(p, p));
  o = vec4(v * v * tone, 0, 1);
}`;

/** The picture before a change, giving way from the middle outwards. */
const VEIL = `#version 300 es
precision highp float;
uniform sampler2D prev;
uniform float t;
in vec2 uv;
out vec4 o;
void main() {
  vec2 p = uv - .5;
  float r = length(p) * 1.4;
  o = vec4(texture(prev, .5 + p * (1. - .10 * t)).rgb, 1. - smoothstep(r * .75, r * .75 + .3, t * 1.1));
}`;

const CHANGE_SECONDS = 1.1;
/** Tall enough for the trails; the sharp lines are drawn over it at the size of the screen. */
const FIELD_HEIGHT = 540;
const MAX_WIDTH = 1920;

export interface Visual {
  readonly canvas: HTMLCanvasElement;
  readonly lost: boolean;
  /** Changes the picture; `soft` keeps the old one fading over it. */
  show(id: VisualId, soft?: boolean): void;
  frame(sound: Sound, dt: number): void;
  /** One settled picture without music: the loop is off. */
  still(id: VisualId, life: number): void;
  /** Size in device pixels; what was on the screen is drawn again. */
  resize(width: number, height: number): void;
  destroy(): void;
}

const NAMES = ["prev", "snd", "size", "t", "flow", "travel", "k", "bass", "mid", "high", "beat", "hue", "life"] as const;
interface Program {
  p: WebGLProgram;
  at: Record<(typeof NAMES)[number], WebGLUniformLocation | null>;
}

/** Null when WebGL 2 or float targets are missing. */
export function createVisual(): Visual | null {
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, depth: false, powerPreference: "low-power" });
  if (!gl || !gl.getExtension("EXT_color_buffer_float")) return null;

  function build(vertex: string, fragment: string): Program | null {
    if (!gl) return null;
    const p = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]] as const) {
      const shader = gl.createShader(kind);
      if (!shader) return null;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(p, shader);
      gl.deleteShader(shader);
    }
    gl.bindAttribLocation(p, 0, "a");
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) {
      if (import.meta.env?.DEV) console.error(gl.getProgramInfoLog(p), ...(gl.getAttachedShaders(p) ?? []).map((s) => gl.getShaderInfoLog(s)));
      return null;
    }
    const at = Object.fromEntries(NAMES.map((name) => [name, gl.getUniformLocation(p, name)])) as Program["at"];
    return { p, at };
  }

  const triangle = gl.createVertexArray(),
    none = gl.createVertexArray();
  gl.bindVertexArray(triangle);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);

  const texture = () => {
    const t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return t;
  };
  const field = (w: number, h: number) => {
    const image = texture(),
      buffer = gl.createFramebuffer();
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, w, h, 0, gl.RGBA, gl.HALF_FLOAT, null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, buffer);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, image, 0);
    return { image, buffer };
  };
  const fields = [field(1, 1), field(1, 1)];
  const old = texture(),
    sounds = texture();
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R16F, POINTS, 3, 0, gl.RED, gl.FLOAT, null);

  const programs = new Map<string, Program | null>();
  /** Compiled on first use: the shaders of a picture nobody opens cost nothing. */
  const use = (key: string, vertex: string, fragment: string) => {
    if (!programs.has(key)) programs.set(key, build(vertex, fragment));
    return programs.get(key) ?? null;
  };

  let id: VisualId = "alchemy",
    current = 0,
    width = 0,
    height = 0,
    fieldWidth = 0,
    fieldHeight = 0;
  let t = 0,
    flow = 0,
    travel = 0,
    age = 0,
    change = 1,
    /** Length of the last step, in sixtieths of a second. */
    pace = 1;

  function clear() {
    for (const { buffer } of fields) {
      gl!.bindFramebuffer(gl!.FRAMEBUFFER, buffer);
      gl!.clearColor(0, 0, 0, 1);
      gl!.clear(gl!.COLOR_BUFFER_BIT);
    }
  }

  function bind({ p, at }: Program, source: WebGLTexture | null, w: number, h: number, sound: Sound, k: number) {
    gl!.useProgram(p);
    gl!.viewport(0, 0, w, h);
    gl!.activeTexture(gl!.TEXTURE0);
    gl!.bindTexture(gl!.TEXTURE_2D, source);
    gl!.uniform1i(at.prev, 0);
    gl!.uniform1i(at.snd, 1);
    gl!.uniform2f(at.size, w, h);
    const values = {
      t,
      flow,
      travel,
      k,
      bass: sound.bass,
      mid: sound.mid,
      high: sound.high,
      beat: sound.beat,
      // A slow walk through the colours, there and back, so no picture stays in one forever.
      hue: LOOKS[id].hue + 0.31 * (1 - Math.cos(age * 0.05)),
      life: sound.life,
    };
    for (const [name, value] of Object.entries(values)) gl!.uniform1f(at[name as keyof typeof values], value);
  }

  function upload(sound: Sound) {
    gl!.activeTexture(gl!.TEXTURE1);
    gl!.bindTexture(gl!.TEXTURE_2D, sounds);
    gl!.texSubImage2D(gl!.TEXTURE_2D, 0, 0, 0, POINTS, 3, gl!.RED, gl!.FLOAT, sound.data);
  }

  function advance(sound: Sound, dt: number) {
    const look = LOOKS[id],
      k = (pace = dt * 60);
    // The motion slows down with the light and stops with it.
    t += dt * sound.life;
    age += dt * sound.life;
    flow += dt * sound.life * (0.35 + 1.5 * sound.bass + 0.9 * sound.mid);
    // Tile rings per history row: 15 rows a unit of depth, 1.6 rings a unit.
    travel += (k * sound.life * 1.6) / 15;
    const step = look.step ? use(id + ":step", VERTEX, look.step) : null;
    if (!step) return;
    const from = fields[current],
      to = fields[1 - current];
    gl!.bindFramebuffer(gl!.FRAMEBUFFER, to.buffer);
    bind(step, from.image, fieldWidth, fieldHeight, sound, k);
    gl!.drawArrays(gl!.TRIANGLES, 0, 3);
    const dots = look.dots && use(id + ":dots", look.dots.vertex, DOT);
    if (look.dots && dots) {
      bind(dots, from.image, fieldWidth, fieldHeight, sound, k);
      gl!.bindVertexArray(none);
      gl!.enable(gl!.BLEND);
      gl!.blendFunc(gl!.ONE, gl!.ONE);
      gl!.drawArrays(gl!.POINTS, 0, look.dots.count);
      gl!.disable(gl!.BLEND);
      gl!.bindVertexArray(triangle);
    }
    current = 1 - current;
  }

  function paint(sound: Sound) {
    const program = use(id + ":paint", VERTEX, LOOKS[id].paint);
    gl!.bindFramebuffer(gl!.FRAMEBUFFER, null);
    if (program) {
      bind(program, fields[current].image, width, height, sound, pace);
      gl!.drawArrays(gl!.TRIANGLES, 0, 3);
    }
    const veil = change < 1 && use("veil", VERTEX, VEIL);
    if (!veil) return;
    gl!.useProgram(veil.p);
    gl!.activeTexture(gl!.TEXTURE0);
    gl!.bindTexture(gl!.TEXTURE_2D, old);
    gl!.uniform1i(veil.at.prev, 0);
    gl!.uniform1f(veil.at.t, change);
    gl!.enable(gl!.BLEND);
    gl!.blendFunc(gl!.SRC_ALPHA, gl!.ONE_MINUS_SRC_ALPHA);
    gl!.drawArrays(gl!.TRIANGLES, 0, 3);
    gl!.disable(gl!.BLEND);
  }

  let last: Sound = calmSound(0),
    drawn = false;

  return {
    canvas,
    get lost() {
      return gl.isContextLost();
    },
    show(next, soft = true) {
      if (next === id && drawn) return;
      if (soft && drawn && width) {
        // The canvas keeps its pixels only until it is shown, so the old picture is drawn again to be copied.
        paint(last);
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, old);
        gl.copyTexImage2D(gl.TEXTURE_2D, 0, gl.RGB, 0, 0, width, height, 0);
        change = 0;
      }
      id = next;
      age = 0;
      clear();
    },
    frame(sound, dt) {
      if (!width) return;
      upload(sound);
      advance(sound, dt);
      change = Math.min(1, change + dt / CHANGE_SECONDS);
      paint(sound);
      last = sound;
      drawn = true;
    },
    still(next, life) {
      if (!width) return;
      const awake = calmSound(1);
      id = next;
      change = 1;
      age = 0;
      clear();
      upload(awake);
      for (let i = 0; i < 90; i++) advance(awake, 1 / 60);
      last = calmSound(life);
      paint(last);
      drawn = true;
    },
    resize(w, h) {
      const scale = Math.min(1, MAX_WIDTH / w);
      w = Math.max(1, Math.round(w * scale));
      h = Math.max(1, Math.round(h * scale));
      if (w === width && h === height) return;
      canvas.width = width = w;
      canvas.height = height = h;
      const small = Math.min(1, FIELD_HEIGHT / h);
      w = Math.round(w * small);
      h = Math.round(h * small);
      gl.activeTexture(gl.TEXTURE0);
      // The trails stretch to the new size instead of starting over.
      fields.forEach((from, i) => {
        const to = field(w, h);
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, from.buffer);
        gl.blitFramebuffer(0, 0, fieldWidth || 1, fieldHeight || 1, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.LINEAR);
        gl.deleteFramebuffer(from.buffer);
        gl.deleteTexture(from.image);
        fields[i] = to;
      });
      fieldWidth = w;
      fieldHeight = h;
      change = 1;
      if (drawn) paint(last);
    },
    destroy() {
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },
  };
}
