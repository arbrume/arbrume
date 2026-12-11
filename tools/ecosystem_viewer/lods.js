// Levels of detail of one variant file written by `arbrume forest` or `arbrume ecosystem
// --grow`: the child nodes `<name>_LOD<k>` of its root, each a list of parts.
import * as THREE from 'three';
import { KTX2Loader } from 'three/addons/loaders/KTX2Loader.js';

/** A KTX2 loader for the baked mip chains, set up for `renderer`. */
export function mipLoader(renderer) {
  return new KTX2Loader().detectSupport(renderer);
}

/**
 * Puts on each material whose `extras` name a baked mip chain (`base_color_mips`, a KTX2
 * file in a buffer view, `arbrume_texture::mips`) that chain as its base colour map, in
 * place of the PNG; the map is then marked `userData.bakedMips`.
 */
async function useBakedMips(gltf, ktx2) {
  const chains = new Map();
  const jobs = [];
  gltf.scene.traverse((mesh) => {
    const material = mesh.isMesh && mesh.material;
    const view = material?.userData?.base_color_mips?.bufferView;
    if (view === undefined || !material.map) return;
    if (!chains.has(view)) {
      chains.set(view, gltf.parser.getDependency('bufferView', view)
        .then((buffer) => new Promise((resolve, reject) => ktx2.parse(buffer, resolve, reject))));
    }
    jobs.push(chains.get(view).then((texture) => {
      if (material.map === texture) return;
      const png = material.map;
      texture.wrapS = png.wrapS;
      texture.wrapT = png.wrapT;
      texture.anisotropy = png.anisotropy;
      texture.minFilter = THREE.LinearMipmapLinearFilter;
      texture.magFilter = THREE.LinearFilter;
      texture.userData.bakedMips = true;
      material.map = texture;
      material.needsUpdate = true;
      png.dispose();
    }));
  });
  await Promise.all(jobs);
}

/**
 * The levels of the variant file at `url`; with `ktx2` (see `mipLoader`), the baked mip
 * chains of its alpha-masked textures replace the PNG maps.
 */
export async function variantLods(loader, url, ktx2 = null) {
  const gltf = await loader.loadAsync(url);
  if (ktx2) await useBakedMips(gltf, ktx2);
  const lods = [];
  gltf.scene.traverse((node) => {
    const match = /_LOD(\d+)$/.exec(node.name);
    if (!match) return;
    const parts = [];
    node.updateWorldMatrix(true, true);
    node.traverse((mesh) => {
      if (mesh.isMesh) parts.push({ geometry: mesh.geometry.clone().applyMatrix4(mesh.matrixWorld), material: mesh.material });
    });
    lods[Number(match[1])] = { parts, extras: node.userData };
  });
  return lods.filter(Boolean);
}

const done = new WeakSet();

function pixelsOf(image) {
  const canvas = document.createElement('canvas');
  canvas.width = image.width;
  canvas.height = image.height;
  const g = canvas.getContext('2d');
  g.drawImage(image, 0, 0);
  return g.getImageData(0, 0, image.width, image.height);
}

/**
 * Gives the empty texels of `level` the mean colour of their filled neighbours, `passes`
 * times outwards: a 2D canvas returns them black (it premultiplies alpha), which would
 * darken the edges of alpha-tested texels under bilinear filtering.
 */
function fillEmpty(level, passes = 4) {
  const { width: w, height: h, data } = level;
  let filled = Uint8Array.from({ length: w * h }, (_, i) => (data[4 * i + 3] > 0 ? 1 : 0));
  for (let pass = 0; pass < passes; pass++) {
    const next = filled.slice();
    for (let i = 0; i < w * h; i++) {
      if (filled[i]) continue;
      const x = i % w, y = (i - x) / w, sum = [0, 0, 0, 0];
      for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) {
        const nx = x + dx, ny = y + dy, j = ny * w + nx;
        if (nx < 0 || ny < 0 || nx >= w || ny >= h || !filled[j]) continue;
        for (let c = 0; c < 3; c++) sum[c] += data[4 * j + c];
        sum[3]++;
      }
      if (sum[3] === 0) continue;
      for (let c = 0; c < 3; c++) data[4 * i + c] = Math.round(sum[c] / sum[3]);
      next[i] = 1;
    }
    filled = next;
  }
}

const LINEAR = Float32Array.from({ length: 256 }, (_, c) => (c / 255) ** 2.2);
const toLinear = (c) => LINEAR[c];
const toCode = (l) => Math.round(255 * Math.min(1, l) ** (1 / 2.2));

// Half-size image: alpha averaged, colour averaged in linear light weighted by alpha.
function half(level) {
  const w = Math.max(1, level.width >> 1), h = Math.max(1, level.height >> 1);
  const out = new ImageData(w, h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const sum = [0, 0, 0, 0, 0, 0, 0];
      for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
        const sx = Math.min(level.width - 1, 2 * x + dx), sy = Math.min(level.height - 1, 2 * y + dy);
        const at = 4 * (sy * level.width + sx), a = level.data[at + 3] / 255;
        for (let c = 0; c < 3; c++) { sum[c] += toLinear(level.data[at + c]) * a; sum[4 + c] += toLinear(level.data[at + c]); }
        sum[3] += a;
      }
      const at = 4 * (y * w + x);
      for (let c = 0; c < 3; c++) out.data[at + c] = toCode(sum[3] > 0 ? sum[c] / sum[3] : sum[4 + c] / 4);
      out.data[at + 3] = Math.round(255 * sum[3] / 4);
    }
  }
  return out;
}

// Counts of the alpha values of `level`, 256 bins.
function histogram(level) {
  const counts = new Uint32Array(256);
  for (let i = 3; i < level.data.length; i += 4) counts[level.data[i]]++;
  return counts;
}

function coverageAt(counts, total, cutoff, scale) {
  let n = 0;
  for (let a = 0; a < 256; a++) if (a * scale > cutoff * 255) n += counts[a];
  return n / total;
}

// Scales the alpha of `level` so that the share of its texels passing `cutoff` is
// `target` (Castaño 2010, coverage-preserving mipmaps).
function keepCoverage(level, cutoff, target) {
  const counts = histogram(level);
  const total = level.width * level.height;
  let [lo, hi] = [0, 64];
  for (let k = 0; k < 20; k++) {
    const mid = 0.5 * (lo + hi);
    if (coverageAt(counts, total, cutoff, mid) < target) lo = mid; else hi = mid;
  }
  for (let i = 3; i < level.data.length; i += 4) level.data[i] = Math.min(255, Math.round(level.data[i] * hi));
}

/**
 * Makes each alpha of `level` 255 with probability alpha / 255 and 0 otherwise, by a
 * threshold of interleaved gradient noise: unlike scaling, it keeps the alpha-weighted
 * colour, as the impostor bake does for its frames.
 */
function ditherAlpha(level) {
  for (let i = 0; i < level.width * level.height; i++) {
    const x = i % level.width, y = (i - x) / level.width;
    const noise = (52.9829189 * ((0.06711056 * x + 0.00583715 * y) % 1)) % 1;
    level.data[4 * i + 3] = level.data[4 * i + 3] / 255 > noise ? 255 : 0;
  }
}

/**
 * Gives the base colour texture of an alpha-masked material a mipmap chain whose alpha
 * keeps the coverage of the full-size image, so a far crown does not thin out or fill in.
 * Levels halve aligned blocks, so the frames of an impostor atlas stay apart. `dither`
 * (for impostors, whose texels mix leaves and bark) dithers each level instead.
 */
export function preserveCoverage(material, dither = false) {
  const map = material.map;
  if (!material.alphaTest || !map || !map.image || map.userData.bakedMips || done.has(map)) return;
  done.add(map);
  const levels = [pixelsOf(map.image)];
  fillEmpty(levels[0]);
  const target = coverageAt(histogram(levels[0]), levels[0].width * levels[0].height, material.alphaTest, 1);
  while (levels.at(-1).width > 1 || levels.at(-1).height > 1) {
    const next = half(levels.at(-1));
    if (dither) ditherAlpha(next);
    else keepCoverage(next, material.alphaTest, target);
    levels.push(next);
  }
  map.mipmaps = levels;
  map.generateMipmaps = false;
  map.needsUpdate = true;
}

const IMPOSTOR_VERTEX = /* glsl */ `
uniform vec3 center;
uniform float radius;
uniform float frames;
varying vec3 frameA, frameB, frameC;
varying vec3 weights;
varying vec2 uvA, uvB, uvC;
varying vec2 shiftA, shiftB, shiftC;
varying mat3 rotation;

vec2 gridPoint(vec3 d) {
  d.y = max(d.y, 0.0);
  float sum = max(abs(d.x) + d.y + abs(d.z), 1e-6);
  vec2 xz = d.xz / sum;
  return vec2(xz.x + xz.y, xz.x - xz.y);
}

vec3 direction(vec2 g) {
  float x = 0.5 * (g.x + g.y), z = 0.5 * (g.x - g.y);
  return normalize(vec3(x, max(1.0 - abs(x) - abs(z), 0.0), z));
}

// Where the view ray through p meets the plane of frame cell, in units of the
// radius; shift moves it to a surface at height h (in radii) above that plane.
vec2 frameUv(vec2 cell, vec3 p, vec3 view, out vec2 shift) {
  vec3 d = direction(2.0 * cell / (frames - 1.0) - 1.0);
  vec3 right = cross(vec3(0.0, 1.0, 0.0), d);
  right = dot(right, right) < 1e-8 ? cross(vec3(0.0, 0.0, -1.0), d) : normalize(right);
  vec3 up = cross(d, right);
  float facing = max(dot(view, d), 0.05);
  vec3 q = p - view * (dot(p, d) / facing);
  shift = vec2(dot(view, right), dot(view, up)) / facing;
  return vec2(dot(q, right), dot(q, up)) / radius;
}

void main() {
  mat3 m = mat3(instanceMatrix);
  float scale = length(m[0]);
  rotation = m / scale;
  vec3 worldCenter = (modelMatrix * instanceMatrix * vec4(center, 1.0)).xyz;
  vec3 toEye = normalize(cameraPosition - worldCenter);
  vec3 right = cross(vec3(0.0, 1.0, 0.0), toEye);
  right = dot(right, right) < 1e-8 ? vec3(1.0, 0.0, 0.0) : normalize(right);
  vec3 up = cross(toEye, right);
  vec3 world = worldCenter + (position.x * right + position.y * up) * radius * scale;
  vec3 view = transpose(rotation) * toEye;
  vec3 local = transpose(rotation) * (world - worldCenter) / scale;
  vec2 g = (gridPoint(view) * 0.5 + 0.5) * (frames - 1.0);
  vec2 base = min(floor(g), vec2(frames - 2.0));
  vec2 f = g - base;
  if (f.x + f.y < 1.0) {
    frameA = vec3(base, 0.0); frameB = vec3(base + vec2(1.0, 0.0), 0.0); frameC = vec3(base + vec2(0.0, 1.0), 0.0);
    weights = vec3(1.0 - f.x - f.y, f.x, f.y);
  } else {
    frameA = vec3(base + 1.0, 0.0); frameB = vec3(base + vec2(0.0, 1.0), 0.0); frameC = vec3(base + vec2(1.0, 0.0), 0.0);
    weights = vec3(f.x + f.y - 1.0, 1.0 - f.x, 1.0 - f.y);
  }
  uvA = frameUv(frameA.xy, local, view, shiftA);
  uvB = frameUv(frameB.xy, local, view, shiftB);
  uvC = frameUv(frameC.xy, local, view, shiftC);
  gl_Position = projectionMatrix * viewMatrix * vec4(world, 1.0);
}`;

const IMPOSTOR_FRAGMENT = /* glsl */ `
#include <common>
uniform sampler2D albedo;
uniform sampler2D normals;
uniform float frames;
uniform float cutoff;
uniform vec3 skyColor, groundColor, sunColor, sunDirection, tint;
uniform float unlit;
uniform float ditherFrame;
varying vec3 frameA, frameB, frameC;
varying vec3 weights;
varying vec2 uvA, uvB, uvC;
varying vec2 shiftA, shiftB, shiftC;
varying mat3 rotation;

vec2 atlasUv(vec3 frame, vec2 uv) {
  vec2 inFrame = clamp(vec2(uv.x * 0.5 + 0.5, 0.5 - uv.y * 0.5), 0.0, 1.0);
  return (frame.xy + inFrame) / frames;
}

// One parallax step (Brucks 2018): the frame point under the view ray at the height
// stored in the normal alpha.
vec2 parallaxUv(vec3 frame, vec2 uv, vec2 shift) {
  float height = texture2D(normals, atlasUv(frame, uv)).a * 2.0 - 1.0;
  return atlasUv(frame, uv + height * shift);
}

void main() {
  vec2 a = parallaxUv(frameA, uvA, shiftA), b = parallaxUv(frameB, uvB, shiftB), c = parallaxUv(frameC, uvC, shiftC);
  vec4 ca = texture2D(albedo, a), cb = texture2D(albedo, b), cc = texture2D(albedo, c);
  vec3 kept = weights * step(vec3(cutoff), vec3(ca.a, cb.a, cc.a));
  float covered = kept.x + kept.y + kept.z;
  vec2 pixel = gl_FragCoord.xy + 5.588238 * ditherFrame;
  float noise = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
  if (covered <= noise) discard;
  kept /= covered;
  vec3 color = ca.rgb * kept.x + cb.rgb * kept.y + cc.rgb * kept.z;
  vec3 n = texture2D(normals, a).xyz * kept.x + texture2D(normals, b).xyz * kept.y + texture2D(normals, c).xyz * kept.z;
  n = rotation * (n * 2.0 - 1.0);
  vec3 irradiance = mix(groundColor, skyColor, 0.5 * n.y + 0.5) + sunColor * max(dot(n, sunDirection), 0.0);
  gl_FragColor = vec4(color * tint * mix(irradiance * RECIPROCAL_PI, vec3(1.0), unlit), 1.0);
  #include <colorspace_fragment>
}`;

/**
 * Offset of the screen-space dither of every impostor material, shared: a temporal
 * antialiasing pass sets it to the index of its sample (modulo 64), which moves the
 * interleaved gradient noise by 5.588238 pixels per sample (Jimenez 2014) so that the
 * average of the samples is the coverage. 0 draws the same pattern every frame.
 */
export const DITHER_FRAME = { value: 0 };

// The material that draws an impostor level (`lod_kind` "impostor") from the atlas of
// its fallback material, for the lights of `lights` (a hemisphere and a sun).
export function impostorMaterial(fallback, layout, lights) {
  const uniform = (value) => ({ value });
  return new THREE.ShaderMaterial({
    vertexShader: IMPOSTOR_VERTEX,
    fragmentShader: IMPOSTOR_FRAGMENT,
    side: THREE.DoubleSide,
    uniforms: {
      albedo: uniform(fallback.map),
      normals: uniform(fallback.normalMap),
      frames: uniform(layout.frames),
      center: uniform(new THREE.Vector3(...layout.center)),
      radius: uniform(layout.radius),
      cutoff: uniform(fallback.alphaTest || 0.5),
      skyColor: uniform(lights.sky),
      groundColor: uniform(lights.ground),
      sunColor: uniform(lights.sun),
      sunDirection: uniform(lights.direction),
      tint: uniform(new THREE.Color(1, 1, 1)),
      unlit: uniform(0),
      ditherFrame: DITHER_FRAME,
    },
  });
}

// Quad of the impostor: corners at (+-1, +-1), placed and sized by the shader.
export const impostorQuad = () => new THREE.PlaneGeometry(2, 2);

// Lights of the viewer, which the impostor shader reproduces.
export const LIGHTS = {
  sky: new THREE.Color(0xeef4ff).multiplyScalar(1.6),
  ground: new THREE.Color(0x5a5440).multiplyScalar(1.6),
  sun: new THREE.Color(0xffffff).multiplyScalar(1.8),
  direction: new THREE.Vector3(-0.5, 1, 0.3).normalize(),
};

// The parts of one level ready to instance: leaf textures with coverage-preserving
// mipmaps (built here unless baked), and the impostor shader for an impostor level.
export function drawable(lod) {
  if (lod.extras.lod_kind === 'impostor') {
    const fallback = lod.parts[0].material;
    const layout = lod.extras.impostor;
    preserveCoverage(fallback, true);
    fallback.map.minFilter = THREE.NearestMipmapLinearFilter;
    return [{ geometry: impostorQuad(), material: impostorMaterial(fallback, layout, LIGHTS), impostor: true }];
  }
  return lod.parts.map((p) => {
    preserveCoverage(p.material);
    return p;
  });
}
