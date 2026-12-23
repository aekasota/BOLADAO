/**
 * How hill.webp, the desktop picture of someone who has not chosen one, was drawn: a green hill on a
 * clear morning, every shape from the formulas below. Nothing in the app loads this file. To draw it
 * again, with the development page open, in its console:
 *   const { drawHill } = await import("/src/theme/nostalgia/hill.ts");
 *   open(URL.createObjectURL(await drawHill(2560, 1600)));
 * and save the PNG as a WebP of quality 95.
 */

const VERTEX = `#version 300 es
void main() {
  gl_Position = vec4(vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4.0 - 1.0, 0.0, 1.0);
}`;

const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
uniform vec2 size;
uniform sampler2D dice;
out vec4 color;

const vec3 SUN = normalize(vec3(-0.80, 0.50, -0.22));

float hash(ivec3 p) {
  uvec3 h = uvec3(p) * 1664525u + 1013904223u;
  h.x += h.y * h.z;
  h.y += h.z * h.x;
  h.z += h.x * h.y;
  h ^= h >> 16;
  return float((h.x + h.y * h.z) >> 8) / 16777215.0;
}
/* Random numbers come from a small picture of them: red is one layer, green the next one up. */
vec2 pair(ivec2 p) {
  return texelFetch(dice, p & 255, 0).rg;
}
vec2 ease(vec2 f) {
  return f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
}
vec2 layers(vec2 p, ivec2 shift) {
  ivec2 i = ivec2(floor(p)) + shift;
  vec2 f = ease(fract(p));
  return mix(mix(pair(i), pair(i + ivec2(1, 0)), f.x), mix(pair(i + ivec2(0, 1)), pair(i + ivec2(1, 1)), f.x), f.y);
}
float noise(vec2 p) {
  return layers(p, ivec2(0)).r;
}
float noise(vec3 p) {
  float z = floor(p.z), f = p.z - z;
  vec2 v = layers(p.xy, ivec2(37, 239) * int(z));
  return mix(v.r, v.g, ease(vec2(f)).x);
}
const mat2 TURN = mat2(0.80, 0.60, -0.60, 0.80);
const mat3 TURN3 = mat3(0.00, 0.80, 0.60, -0.80, 0.36, -0.48, -0.60, -0.48, 0.64);
float fbm(vec2 p, int octaves) {
  float sum = 0.0, weight = 0.5, total = 0.0;
  for (int i = 0; i < octaves; i++) {
    sum += weight * noise(p);
    total += weight;
    p = TURN * p * 2.03;
    weight *= 0.5;
  }
  return sum / total;
}
/* The rough kind, for clouds: small detail keeps more of its weight. */
float curd(vec3 p, int octaves) {
  float sum = 0.0, weight = 1.0, total = 0.0;
  for (int i = 0; i < octaves; i++) {
    sum += weight * noise(p);
    total += weight;
    p = TURN3 * p * 2.02;
    weight *= 0.57;
  }
  return sum / total;
}

/* The land, in metres. The camera stands at 0,0 and looks along +y. */
float bell(vec2 p, vec2 at, vec2 wide) {
  vec2 d = (p - at) / wide;
  return exp(-dot(d, d));
}
float land(vec2 p) {
  // A long back: up from the left, over the top, and a slow way down to the right.
  vec2 d = (p - vec2(-31.0, 92.0)) / vec2(p.x < -31.0 ? 62.0 : 74.0, 42.0);
  float h = 15.2 * exp(-dot(d, d));
  h += 3.0 * bell(p, vec2(96.0, 150.0), vec2(70.0, 40.0));
  h += 0.7 * sin(p.x * 0.050 + 0.6) * sin(p.y * 0.058 + 0.4);
  h += 0.25 * sin(p.x * 0.13 + p.y * 0.07);
  h -= 1.6 * bell(p, vec2(-6.0, 40.0), vec2(60.0, 16.0));
  return h;
}

/* Grass: how tall it is at a point, between 0 and 1. Detail finer than a pixel is left out. */
float grass(vec2 p, float pixel) {
  float near = 1.0 - smoothstep(0.003, 0.014, pixel);
  float tuft = noise(p * 3.0);
  float leaf = noise(p * 17.0 + 4.0);
  float blade = noise(TURN * p * 66.0);
  float tip = noise(p * 140.0 + 8.0);
  return clamp(0.10 + 0.30 * tuft + 0.34 * leaf + near * (0.62 * blade + 0.30 * tip - 0.40), 0.0, 1.0);
}

vec3 heaven(vec2 view) {
  float up = clamp(view.y / 0.55, 0.0, 1.0);
  vec3 low = vec3(0.330, 0.560, 0.960), mid = vec3(0.090, 0.275, 0.880), top = vec3(0.020, 0.105, 0.700);
  vec3 sky = mix(low, mid, smoothstep(0.0, 0.52, up));
  sky = mix(sky, top, smoothstep(0.34, 1.05, up + 0.10 * view.x));
  return mix(sky, low, 0.30 * smoothstep(0.0, -0.75, view.x) * (1.0 - up));
}

/* A cloud is an egg of air torn by noise; "q" counts in half heights of the cloud. */
float air(vec3 q, float wide, float seed, float grain, int octaves) {
  float round_ = min(wide, 1.5);
  vec3 e = vec3(q.x / wide, q.y < 0.0 ? q.y * 1.5 : q.y, q.z / round_);
  float body = 1.0 - length(e);
  if (body < -0.70) return 0.0;
  vec3 s = q * vec3(0.80, 1.0, 1.0) * grain + vec3(seed, seed * 1.7, seed * 0.6);
  s += 0.45 * (vec3(noise(s * 1.2 + 7.0), noise(s * 1.2 + 19.0), noise(s * 1.2 + 31.0)) - 0.5);
  float torn = curd(s * 1.35, octaves) - 0.5;
  float core = clamp((body * 0.90 + torn * 3.4 - 0.20) * 2.4, 0.0, 1.0);
  // Around the core, shreds that let the blue through.
  float shred = clamp(body * 0.60 + torn * 2.6, 0.0, 1.0);
  return (core * core * (3.0 - 2.0 * core) + 0.12 * shred) * smoothstep(-0.70, -0.20, body);
}
const vec3 LAMP = normalize(vec3(-0.50, 0.78, -0.38));
/* Paints one over what is there: centre and half height in the picture, how many times wider than tall. */
void puff(inout vec3 sky, vec2 view, vec2 at, float tall, float wide, float lean, float seed, float grain, float thick, float jitter) {
  vec2 q = (view - at) / tall;
  q = mat2(cos(lean), -sin(lean), sin(lean), cos(lean)) * q;
  if (abs(q.x) > wide * 1.70 || abs(q.y) > 1.70) return;
  const int STEPS = 64;
  float deep = 1.70 * min(wide, 1.5), stride = 2.0 * deep / float(STEPS), clear = 1.0;
  vec3 light = vec3(0.0);
  for (int i = 0; i < STEPS && clear > 0.01; i++) {
    vec3 p = vec3(q, -deep + (float(i) + jitter) * stride);
    float d = air(p, wide, seed, grain, 9);
    if (d < 0.003) continue;
    float shade = 0.0;
    for (int k = 1; k <= 5; k++) shade += air(p + LAMP * float(k) * 0.20, wide, seed, grain, 5);
    float lit = exp(-shade * 0.55);
    vec3 here = mix(vec3(0.60, 0.71, 0.92), vec3(1.42, 1.40, 1.37), lit);
    float absorb = exp(-d * stride * 4.6 * thick);
    light += here * clear * (1.0 - absorb);
    clear *= absorb;
  }
  sky = sky * clear + light;
}
/* High ice: fibres combed along one direction, frayed at the ends. */
void veil(inout vec3 sky, vec2 view, vec2 at, vec2 size, float turn, float seed, float strength) {
  float c = cos(turn), s = sin(turn);
  vec2 q = mat2(c, -s, s, c) * (view - at);
  if (abs(q.x) > size.x * 1.6 || abs(q.y) > size.y * 2.2) return;
  vec2 w = q + vec2(0.05, 0.03) * (vec2(fbm(q * 6.0 + seed, 5), fbm(q * 6.0 + seed + 40.0, 5)) - 0.5);
  float edge = 1.0 - length(w / size);
  float fibre = fbm(vec2(w.x * 7.0, w.y * 60.0) + seed, 7) - 0.5, lump = fbm(w * vec2(9.0, 20.0) + seed + 11.0, 6) - 0.5;
  float a = smoothstep(0.08, 1.45, edge * 0.90 + fibre * 1.5 + lump * 2.0);
  sky = mix(sky, vec3(1.02, 1.04, 1.08), a * strength);
}

/* The hills on the skyline, one behind the other, as seen from the camera. */
float ridge(float x, float seed, float rough) {
  return fbm(vec2(x * rough + seed, seed), 5);
}

vec3 field(vec3 eye, vec3 ray, float at, float pixel) {
  vec3 p = eye + ray * at;
  float e = 0.04 + at * 0.004;
  vec3 normal = normalize(vec3(land(p.xz - vec2(e, 0.0)) - land(p.xz + vec2(e, 0.0)), 2.0 * e,
                               land(p.xz - vec2(0.0, e)) - land(p.xz + vec2(0.0, e))));

  // Through the blades: from their tips down to the soil.
  float height = 1.0, deep = 0.0;
  float tall = 0.13;
  if (at < 90.0) {
    float back = min(tall / max(0.03, -ray.y + 0.02), at * 0.5);
    const int STEPS = 40;
    float start = at - back;
    for (int i = 0; i < STEPS; i++) {
      float s = start + back * (float(i) + 0.5) / float(STEPS);
      vec3 q = eye + ray * s;
      float above = (q.y - land(q.xz)) / tall;
      height = grass(q.xz, pixel * s);
      if (above < height) {
        p = q;
        deep = clamp(above, 0.0, 1.0);
        break;
      }
    }
  }
  float shell = 1.0 - smoothstep(45.0, 90.0, at);
  float tips = mix(0.72, smoothstep(0.0, 0.75, deep), shell);

  float patches = fbm(p.xz * 0.085, 4);
  float dry = fbm(p.xz * vec2(0.10, 0.34) + 9.0, 4);
  float streak = fbm(p.xz * vec2(0.55, 1.9) + 31.0, 5);
  vec3 deepGreen = vec3(0.060, 0.170, 0.006), fresh = vec3(0.175, 0.350, 0.010), straw = vec3(0.265, 0.420, 0.018);
  vec3 green = mix(deepGreen, fresh, smoothstep(0.22, 0.70, patches * 0.55 + streak * 0.45));
  green = mix(green, straw, smoothstep(0.48, 0.80, dry) * 0.45);

  // Daisies, thin on the ground and in loose groups.
  if (at > 13.0 && at < 40.0) {
    vec2 cell = floor(p.xz * 2.6);
    float pick = hash(ivec3(cell, 41));
    vec2 spot = (cell + 0.2 + 0.6 * vec2(hash(ivec3(cell, 42)), hash(ivec3(cell, 43)))) / 2.6;
    float gap = length((p.xz - spot) * vec2(1.0, 0.45));
    float bloom = step(pick, 0.20 * smoothstep(0.46, 0.72, fbm(p.xz * 0.16 + 60.0, 3)));
    float petals = bloom * smoothstep(0.026 + pixel * at, 0.012, gap);
    green = mix(green, mix(vec3(0.95, 0.96, 0.90), vec3(0.95, 0.62, 0.05), smoothstep(0.013, 0.006, gap)), petals);
    tips = mix(tips, 1.0, petals);
  }

  float sun = clamp(dot(normal, SUN) * 1.25 - 0.08, 0.0, 1.0);
  // A cloud passes over the near ground and another over the far right of the slope.
  float drift = fbm(p.xz * 0.030 + vec2(16.8, 12.1), 4) - 0.5;
  float shadow = 1.0 - 0.80 * smoothstep(0.35, 0.75, 1.3 * bell(p.xz, vec2(62.0, 104.0), vec2(48.0, 24.0)) + drift);
  shadow *= 1.0 - 0.35 * smoothstep(0.02, 0.20, drift);
  float front = smoothstep(8.0, 34.0, at + 34.0 * drift);
  sun *= mix(0.22, 1.0, shadow) * mix(0.16, 1.0, front);
  vec3 lit = green * (vec3(0.17, 0.24, 0.30) + vec3(2.52, 2.20, 1.25) * sun);
  lit *= mix(0.16, 1.22, tips) * mix(1.0, 0.72 + 0.56 * noise(TURN * p.xz * 66.0), shell);
  lit *= mix(0.50, 1.0, front);
  return mix(lit, vec3(0.45, 0.64, 0.86), 1.0 - exp(-at * 0.0005));
}

vec3 scene(vec2 at, float jitter) {
  float wide = size.x / size.y;
  vec3 eye = vec3(0.0, land(vec2(0.0)) + 2.7, 0.0);
  vec2 view = (at / size - vec2(0.5, 0.375)) * vec2(wide, 1.0) * 0.86;
  vec3 ray = normalize(vec3(view, 1.0));
  float pixel = 0.86 / size.y;

  // Meet the land.
  float s = 0.6, before = s;
  bool hit = false;
  for (int i = 0; i < 220; i++) {
    vec3 p = eye + ray * s;
    float gap = p.y - land(p.xz);
    if (gap < 0.0) { hit = true; break; }
    before = s;
    s += max(0.05, min(gap * 0.6, 0.02 * s + 0.4));
    if (s > 230.0 || (ray.y > 0.0 && p.y > 26.0)) break;
  }
  if (hit) {
    for (int i = 0; i < 12; i++) {
      float half_ = 0.5 * (before + s);
      vec3 p = eye + ray * half_;
      if (p.y < land(p.xz)) s = half_; else before = half_;
    }
    return field(eye, ray, s, pixel);
  }

  vec3 sky = heaven(view);
  veil(sky, view, vec2(-0.06, 0.44), vec2(0.32, 0.085), -0.46, 12.0, 0.95);
  veil(sky, view, vec2(-0.46, 0.235), vec2(0.15, 0.034), -0.22, 33.0, 1.0);
  veil(sky, view, vec2(0.36, 0.150), vec2(0.28, 0.020), -0.06, 57.0, 0.95);
  veil(sky, view, vec2(0.60, 0.115), vec2(0.22, 0.014), 0.02, 71.0, 0.90);
  puff(sky, view, vec2(0.60, 0.465), 0.105, 2.2, 0.10, 3.0, 1.7, 1.0, jitter);
  puff(sky, view, vec2(-0.60, 0.455), 0.040, 2.9, -0.10, 21.0, 1.0, 0.8, jitter);
  puff(sky, view, vec2(0.41, 0.265), 0.045, 2.2, -0.04, 150.0, 1.1, 1.0, jitter);
  puff(sky, view, vec2(0.13, 0.215), 0.026, 2.5, -0.08, 131.0, 1.0, 0.9, jitter);
  puff(sky, view, vec2(-0.27, 0.335), 0.013, 3.0, -0.15, 75.0, 0.9, 0.7, jitter);
  puff(sky, view, vec2(0.225, 0.345), 0.010, 2.6, -0.30, 82.0, 0.9, 0.6, jitter);
  puff(sky, view, vec2(0.62, 0.225), 0.020, 3.4, 0.04, 90.0, 1.0, 0.9, jitter);

  // The skyline: a blue range in the right corner, then wooded hills.
  float x = view.x;
  float edge = pixel * 1.2;
  float far = -0.022 + 0.055 * ridge(x, 103.0, 5.0) + 0.012 * ridge(x, 11.0, 40.0) + 0.056 * smoothstep(0.24, 0.62, x);
  // Spurs run down from the crest, each its own way; the air thickens toward the foot.
  float drop = far - view.y;
  vec2 fold = vec2(x * 38.0 + (fbm(vec2(x * 14.0, drop * 9.0) + 3.0, 3) - 0.5) * 4.0 * smoothstep(0.0, 0.05, drop), drop * 30.0);
  float relief = fbm(fold + vec2(0.35, -0.12), 6) - fbm(fold, 6);
  vec3 stone = mix(vec3(0.135, 0.225, 0.500), vec3(0.200, 0.305, 0.600), smoothstep(-0.18, 0.18, relief));
  stone = mix(stone, vec3(0.290, 0.440, 0.800), smoothstep(0.0, 0.10, drop) * 0.6);
  sky = mix(sky, stone, smoothstep(edge, -edge, view.y - far));
  float near = -0.036 + 0.050 * ridge(x, 63.0, 4.4) + 0.006 * ridge(x, 29.0, 90.0) + 0.040 * smoothstep(0.34, 0.72, x);
  vec3 slope = mix(vec3(0.055, 0.115, 0.200), vec3(0.105, 0.195, 0.270), smoothstep(0.38, 0.62, fbm(vec2(x * 150.0 - view.y * 60.0, view.y * 260.0) + 15.0, 5)));
  sky = mix(sky, slope, smoothstep(edge, -edge, view.y - near));
  return sky;
}

void main() {
  float grain = hash(ivec3(gl_FragCoord.yx, 5));
  vec3 sum = vec3(0.0);
  for (int i = 0; i < 16; i++) {
    vec2 shift = vec2(float(i & 3), float(i >> 2)) * 0.25 - 0.375;
    sum += scene(gl_FragCoord.xy + shift, fract(float(i) * 0.0625 + grain));
  }
  vec3 light = sum * 0.0625;
  light = max(mix(vec3(dot(light, vec3(0.21, 0.72, 0.07))), light, 1.05), 0.0);
  light = light * (1.0 + light * 0.10) / (1.0 + light * 0.22);
  vec3 out_ = pow(max(light, 0.0), vec3(1.0 / 2.2));
  out_ += (hash(ivec3(gl_FragCoord.xy, 90)) - 0.5) * 0.012;
  color = vec4(out_, 1.0);
}`;

/** Rows drawn at a time: short bites keep the computer answering meanwhile. */
const BAND = 24;

/** 256 by 256 random numbers, always the same ones, so the hill is the same hill everywhere. */
export function dice() {
  const side = 256;
  const roll = new Uint8Array(side * side);
  let seed = 20011025;
  for (let i = 0; i < roll.length; i++) {
    seed = (seed * 48271) % 2147483647;
    roll[i] = seed >> 16;
  }
  const pairs = new Uint8Array(roll.length * 2);
  for (let y = 0; y < side; y++)
    for (let x = 0; x < side; x++) {
      const i = y * side + x;
      pairs[i * 2] = roll[i];
      pairs[i * 2 + 1] = roll[((y + 239) % side) * side + ((x + 37) % side)];
    }
  return pairs;
}

const pause = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

function build(gl: WebGL2RenderingContext) {
  const program = gl.createProgram();
  for (const [type, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  return gl.getProgramParameter(program, gl.LINK_STATUS) ? program : null;
}

/** Null when this computer cannot draw it. */
export async function drawHill(width: number, height: number): Promise<Blob | null> {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, preserveDrawingBuffer: true });
  if (!gl) return null;
  try {
    const program = build(gl);
    if (!program) return null;
    gl.useProgram(program);
    gl.uniform2f(gl.getUniformLocation(program, "size"), width, height);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RG8, 256, 256, 0, gl.RG, gl.UNSIGNED_BYTE, dice());
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.viewport(0, 0, width, height);
    gl.enable(gl.SCISSOR_TEST);
    for (let y = 0; y < height; y += BAND) {
      gl.scissor(0, y, width, BAND);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      gl.flush();
      await pause(12);
    }
    if (gl.isContextLost()) return null;
    return await new Promise((done) => canvas.toBlob(done, "image/png"));
  } finally {
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
