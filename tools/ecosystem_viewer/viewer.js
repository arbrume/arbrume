/**
 * Ecosystem viewer for the output of `arbrume ecosystem --grow`: the terrain, and the
 * forest tiles of `forest_tiles.json` streamed around the camera, every tree and young
 * plant an instance of its variant at the level of detail its screen height calls for.
 *
 * Query: ?x=&z=&size= (meters from the terrain origin) is the region the camera looks at,
 * with a 1.8 m figure and a 10 m pole at the middle of its near edge;
 * &view=overview|edge|ground picks the camera; &radius= is the distance in meters within
 * which tiles are loaded (500 by default), tiles past 1.2 times it are dropped; &taa=0
 * turns the temporal antialiasing off.
 */
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { DITHER_FRAME, LIGHTS, drawable, mipLoader, variantLods } from './lods.js';
import { Accumulator } from './taa.js';

const HYSTERESIS = 1.15;
const UNLOAD = 1.2;
const PARALLEL = 6;
const FINE_STEP = 2;
const LOD_COLORS = [0x3d7bff, 0xffc21a, 0xff3dd2];
const params = new URLSearchParams(location.search);
const panel = document.getElementById('panel');
const radius = Number(params.get('radius') ?? 500);
let lodScale = 1;
let colored = params.get('lodcolors') === '1';

const fetchJson = async (url) => (await fetch(url)).json();
const fetchBytes = async (url) => {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response.arrayBuffer();
};

async function load() {
  const terrain = await fetchJson('/data/terrain.json');
  const index = await fetchJson('/data/forest_tiles.json');
  const [sx, sz] = terrain.size;
  const size = Number(params.get('size') ?? Math.min(300, sx, sz));
  const x = Number(params.get('x') ?? (sx - size) / 2);
  const z = Number(params.get('z') ?? (sz - size) / 2);
  const step = Number(params.get('step') ?? Math.max(1, size / 300));
  const heights = new Float32Array(await fetchBytes(`/api/heights?x=${x}&z=${z}&size=${size}&step=${step}`));
  return { terrain, index, size, x, z, step, heights };
}

/**
 * Decodes a tile file (`arbrume_forest::tiles`): a 56-byte header, one run per variant,
 * then 12-byte records. Returns, per variant id, the instance matrices in the frame of
 * the viewer (`origin` subtracted, `base` below) and the height of each tree. Throws
 * when the header, the record size or the length do not match.
 */
let serial = 0;

function decodeTile(buffer, origin, base, variants) {
  const view = new DataView(buffer);
  const magic = String.fromCharCode(...new Uint8Array(buffer, 0, 8));
  if (buffer.byteLength < 56 || magic !== 'ARBTILE1' || view.getUint32(8, true) !== 1) throw new Error('not a tile file');
  if (view.getUint32(12, true) !== 12) throw new Error(`record size ${view.getUint32(12, true)}, expected 12`);
  const total = view.getUint32(16, true), runs = view.getUint32(20, true);
  const expected = 56 + 8 * runs + 12 * total;
  if (buffer.byteLength !== expected) throw new Error(`${buffer.byteLength} bytes, expected ${expected}`);
  let inRuns = 0;
  for (let r = 0; r < runs; r++) inRuns += view.getUint32(56 + 8 * r + 4, true);
  if (inRuns !== total) throw new Error(`runs hold ${inRuns} trees, header ${total}`);
  const [x0, y0, z0] = [24, 32, 40].map((at) => view.getFloat64(at, true));
  const size = view.getFloat32(48, true);
  const yStep = view.getFloat32(52, true);
  const step = size / 65535;
  const up = new THREE.Vector3(0, 1, 0);
  const [axis, swing, yaw, position, scale, matrix] = [new THREE.Vector3(), new THREE.Quaternion(), new THREE.Quaternion(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Matrix4()];
  const groups = new Map();
  let at = 56 + 8 * runs;
  for (let r = 0; r < runs; r++) {
    const id = view.getUint16(56 + 8 * r, true);
    const count = view.getUint32(56 + 8 * r + 4, true);
    const group = { serial: serial++, count, tallMax: 0, matrices: new Float32Array(16 * count), positions: new Float32Array(3 * count), tall: new Float32Array(count), current: new Int8Array(count).fill(-1) };
    for (let k = 0; k < count; k++, at += 12) {
      const u = (j) => view.getUint16(at + 2 * j, true);
      const s = 2 ** ((u(4) - 32768) / 2048);
      const tx = view.getInt8(at + 10) / 127, tz = view.getInt8(at + 11) / 127;
      axis.set(tx, Math.sqrt(Math.max(0, 1 - tx * tx - tz * tz)), tz).normalize();
      swing.setFromUnitVectors(up, axis);
      yaw.setFromAxisAngle(up, (u(3) * 2 * Math.PI) / 65536);
      position.set(x0 + u(0) * step - origin[0], y0 + u(2) * yStep - base, z0 + u(1) * step - origin[1]);
      matrix.compose(position, swing.multiply(yaw), scale.set(s, s, s));
      matrix.toArray(group.matrices, 16 * k);
      position.toArray(group.positions, 3 * k);
      group.tall[k] = s * variants[id].height;
      group.tallMax = Math.max(group.tallMax, group.tall[k]);
    }
    groups.set(id, group);
  }
  return groups;
}

function gridTexture() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 128;
  const g = canvas.getContext('2d');
  g.fillStyle = '#8f9a6a';
  g.fillRect(0, 0, 128, 128);
  g.strokeStyle = 'rgba(40,40,30,0.75)';
  g.lineWidth = 3;
  g.strokeRect(0, 0, 128, 128);
  const texture = new THREE.CanvasTexture(canvas);
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.anisotropy = 8;
  return texture;
}

/** A square of `n` x `n` heights `step` apart from (x0, z0) in the viewer frame, 10 m grid. */
function heightMesh(heights, n, step, x0, z0, base, material) {
  const geometry = new THREE.PlaneGeometry(1, 1, n - 1, n - 1);
  const position = geometry.attributes.position;
  const uv = geometry.attributes.uv;
  for (let k = 0; k < position.count; k++) {
    const i = k % n, j = Math.floor(k / n);
    const px = x0 + i * step, pz = z0 + j * step;
    position.setXYZ(k, px, heights[k] - base, pz);
    uv.setXY(k, px / 10, pz / 10);
  }
  geometry.computeVertexNormals();
  geometry.computeBoundingSphere();
  const mesh = new THREE.Mesh(geometry, material);
  mesh.material.side = THREE.DoubleSide;
  return mesh;
}

function heightAt(data, base, px, pz) {
  const n = Math.round(data.size / data.step) + 1;
  const i = Math.min(n - 1, Math.max(0, Math.round(px / data.step)));
  const j = Math.min(n - 1, Math.max(0, Math.round(pz / data.step)));
  return data.heights[j * n + i] - base;
}

function references(data, base, spot) {
  const group = new THREE.Group();
  const y = heightAt(data, base, spot.x, spot.z);
  const body = new THREE.Mesh(new THREE.CapsuleGeometry(0.25, 1.3, 6, 12), new THREE.MeshLambertMaterial({ color: 0xd2342a }));
  body.position.set(spot.x, y + 0.9, spot.z);
  group.add(body);
  for (let m = 0; m < 10; m++) {
    const band = new THREE.Mesh(new THREE.CylinderGeometry(0.06, 0.06, 1, 8), new THREE.MeshLambertMaterial({ color: m % 2 ? 0xffffff : 0xcc2020 }));
    band.position.set(spot.x + 1.5, y + m + 0.5, spot.z);
    group.add(band);
  }
  return { group, base, edge: new THREE.Vector3(spot.x, y, spot.z) };
}

/**
 * The meshes of every variant, loaded on first use and grown as tiles arrive. Each level
 * has `near` meshes, refilled on every camera move, and the coarsest level also has `far`
 * meshes for the tiles all of whose trees are at that level, refilled only when that set
 * of tiles changes.
 */
class Variants {
  constructor(scene, index, renderer) {
    this.scene = scene;
    this.index = index;
    this.loader = new GLTFLoader();
    this.ktx2 = mipLoader(renderer);
    this.sets = new Map();
  }

  /** The set of variant `id`, loading in the background; `null` until loaded or if it failed. */
  get(id) {
    if (!this.sets.has(id)) {
      const set = { id, meshes: null, far: null, farKey: '', failed: false, capacity: 0, farCapacity: 0 };
      this.sets.set(id, set);
      const file = this.index.variants[id].file;
      const loading = file ? variantLods(this.loader, `/data/${file}`, this.ktx2) : Promise.reject(new Error('no variant file'));
      loading.then((lods) => {
        set.lods = lods.map((lod) => drawable(lod));
        set.limits = lods.map((lod) => lod.extras.max_screen_height ?? Infinity);
        set.kinds = lods.map((lod, k) => (lod.extras.lod_kind === 'impostor' ? 2 : Math.min(k, 1)));
        set.meshes = set.lods.map(() => []);
        set.far = [];
        this.fresh = true;
      }).catch((error) => {
        console.warn(`variant ${id} (${file}): ${error.message}; its trees are not drawn`);
        set.failed = true;
      });
    }
    const set = this.sets.get(id);
    return set.meshes ? set : null;
  }

  /** `true` once every set asked for is loaded or failed. */
  settled() {
    return [...this.sets.values()].every((s) => s.meshes || s.failed);
  }

  instanced(part, capacity) {
    const mesh = new THREE.InstancedMesh(part.geometry, part.material, capacity);
    mesh.count = 0;
    mesh.frustumCulled = false;
    mesh.userData.impostor = Boolean(part.impostor);
    mesh.userData.part = part;
    this.scene.add(mesh);
    return mesh;
  }

  drop(meshes) {
    meshes.forEach((mesh) => { this.scene.remove(mesh); mesh.dispose(); });
  }

  /** Makes room for `count` near instances of each level of `set`. */
  reserve(set, count) {
    if (count <= set.capacity) return;
    const capacity = 2 ** Math.ceil(Math.log2(Math.max(64, count)));
    set.meshes.forEach((parts) => this.drop(parts));
    set.meshes = set.lods.map((parts) => parts.map((p) => this.instanced(p, capacity)));
    set.capacity = capacity;
    colorSet(set, colored);
  }

  /** Makes room for `count` far instances of `set`. */
  reserveFar(set, count) {
    if (count <= set.farCapacity) return;
    const capacity = 2 ** Math.ceil(Math.log2(Math.max(64, count)));
    this.drop(set.far);
    set.far = set.lods.at(-1).map((p) => this.instanced(p, capacity));
    set.farCapacity = capacity;
    colorSet(set, colored);
  }
}

/** The tiles of the index, loaded near the camera and dropped far from it. */
class Tiles {
  constructor(scene, index, frame, terrainMaterial) {
    Object.assign(this, { scene, index, frame, terrainMaterial });
    this.loaded = new Map();
    this.failed = new Set();
    this.pending = 0;
    this.changed = false;
  }

  /** Distance from `p` to the box of `tile` in the viewer frame. */
  distance(tile, p) {
    const [x0, z0, x1, z1] = tile.bounds;
    const [ox, oz] = this.frame.origin;
    const lowY = tile.y[0] - this.frame.base, highY = tile.y[1] - this.frame.base + 40;
    const clampTo = (v, a, b) => Math.max(a, Math.min(b, v));
    const dx = p.x - clampTo(p.x, x0 - ox, x1 - ox), dz = p.z - clampTo(p.z, z0 - oz, z1 - oz);
    const dy = p.y - clampTo(p.y, lowY, highY);
    return Math.hypot(dx, dy, dz);
  }

  /** Starts loading the nearest missing tiles within the radius and drops the far ones. */
  update(camera) {
    const near = [];
    for (const tile of this.index.tiles) {
      const d = this.distance(tile, camera.position);
      const entry = this.loaded.get(tile.file);
      if (entry && d > radius * UNLOAD) this.drop(tile.file);
      else if (!entry && d <= radius && !this.failed.has(tile.file)) near.push([d, tile]);
    }
    near.sort((a, b) => a[0] - b[0]);
    for (const [, tile] of near.slice(0, PARALLEL - this.pending)) this.fetch(tile);
  }

  async fetch(tile) {
    const entry = { tile, groups: null, ground: null };
    this.loaded.set(tile.file, entry);
    this.pending++;
    try {
      const { origin, base } = this.frame;
      const groups = decodeTile(await fetchBytes(`/data/${tile.file}`), origin, base, this.index.variants);
      const [x0, z0] = tile.bounds;
      const n = Math.round(this.index.tile_size / FINE_STEP) + 1;
      const query = `x=${x0 - this.frame.terrainOrigin[0]}&z=${z0 - this.frame.terrainOrigin[1]}&size=${this.index.tile_size}&step=${FINE_STEP}`;
      const heights = new Float32Array(await fetchBytes(`/api/heights?${query}`));
      if (this.loaded.get(tile.file) !== entry) return;
      entry.ground = heightMesh(heights, n, FINE_STEP, x0 - origin[0], z0 - origin[1], base, this.terrainMaterial);
      this.scene.add(entry.ground);
      groups.forEach((g) => { g.tile = tile; });
      entry.groups = groups;
      this.changed = true;
    } catch (error) {
      console.warn(`${tile.file}: ${error.message}; skipped`);
      this.failed.add(tile.file);
      if (this.loaded.get(tile.file) === entry) this.loaded.delete(tile.file);
    } finally {
      this.pending--;
    }
  }

  drop(file) {
    const entry = this.loaded.get(file);
    this.loaded.delete(file);
    if (entry.ground) {
      this.scene.remove(entry.ground);
      entry.ground.geometry.dispose();
    }
    this.changed = true;
  }

  /** Instance groups of the loaded tiles, by variant id. */
  byVariant() {
    const out = new Map();
    for (const { groups } of this.loaded.values()) {
      if (!groups) continue;
      for (const [id, group] of groups) {
        if (!out.has(id)) out.set(id, []);
        out.get(id).push(group);
      }
    }
    return out;
  }
}

// The coarsest level whose screen-size limit still covers `pixels`, kept as it was
// while the tree stays within `HYSTERESIS` of the limit it crossed.
function chooseLevel(limits, pixels, current) {
  let level = 0;
  while (level + 1 < limits.length && limits[level + 1] * lodScale >= pixels) level++;
  if (current < 0 || level === current) return level;
  const finer = level < current;
  const edge = finer ? limits[current] * lodScale : limits[level] * lodScale;
  return (finer ? pixels > edge * HYSTERESIS : pixels < edge / HYSTERESIS) ? level : current;
}

/**
 * Puts every loaded tree in the mesh of its level; returns the counts per kind. A group (the
 * trees of one variant in one tile) whose tallest tree, at the nearest point of its tile,
 * is under every limit past level 0 by the hysteresis factor has all its trees at the coarsest
 * level: it goes whole into the far meshes, which are refilled only when the far groups
 * change. The other trees choose their level one by one into the near meshes.
 */
function assignLods(variants, tiles, camera) {
  const counts = [0, 0, 0];
  const pixelsPerMeter = innerHeight / (2 * Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)));
  const eye = camera.position;
  const present = tiles.byVariant();
  const nearest = new Map();
  const distance = (tile) => {
    if (!nearest.has(tile)) nearest.set(tile, Math.max(0.1, tiles.distance(tile, eye)));
    return nearest.get(tile);
  };
  for (const [id, groups] of present) {
    const set = variants.get(id);
    if (!set) continue;
    const last = set.limits.length - 1;
    const coarsest = (Math.min(...set.limits.slice(1)) * lodScale) / HYSTERESIS;
    const isFar = (g) => window.forceLod === undefined && (g.tallMax * pixelsPerMeter) / distance(g.tile) < coarsest;
    const far = groups.filter(isFar), near = groups.filter((g) => !isFar(g));
    counts[set.kinds[last]] += fillFar(variants, set, far);
    fillNear(variants, set, near, { pixelsPerMeter, eye, counts });
  }
  for (const [id, set] of variants.sets) {
    if (!set.meshes || present.has(id)) continue;
    set.meshes.forEach((parts) => parts.forEach((mesh) => { mesh.count = 0; }));
    set.far.forEach((mesh) => { mesh.count = 0; });
    set.farKey = '';
  }
  return counts;
}

/** Copies the far groups of `set` into its far meshes if they changed; returns their trees. */
function fillFar(variants, set, far) {
  const total = far.reduce((n, g) => n + g.count, 0);
  const key = far.map((g) => g.serial).join(',');
  if (key === set.farKey) return total;
  set.farKey = key;
  variants.reserveFar(set, total);
  let at = 0;
  for (const g of far) {
    g.current.fill(set.limits.length - 1);
    for (const mesh of set.far) mesh.instanceMatrix.array.set(g.matrices, 16 * at);
    at += g.count;
  }
  set.far.forEach((mesh) => { mesh.count = total; mesh.instanceMatrix.needsUpdate = true; });
  return total;
}

/** Chooses the level of each tree of the near groups of `set` and fills the near meshes. */
function fillNear(variants, set, near, { pixelsPerMeter, eye, counts }) {
  variants.reserve(set, near.reduce((n, g) => n + g.count, 0));
  const fill = set.meshes.map(() => 0);
  const arrays = set.meshes.map((parts) => parts.map((mesh) => mesh.instanceMatrix.array));
  const forced = window.forceLod === undefined ? undefined : Math.min(window.forceLod, set.limits.length - 1);
  for (const g of near) {
    const p = g.positions;
    for (let k = 0; k < g.count; k++) {
      const d = Math.max(0.1, Math.hypot(p[3 * k] - eye.x, p[3 * k + 1] - eye.y, p[3 * k + 2] - eye.z));
      const lod = forced ?? chooseLevel(set.limits, (g.tall[k] * pixelsPerMeter) / d, g.current[k]);
      g.current[k] = lod;
      const matrix = g.matrices.subarray(16 * k, 16 * k + 16);
      for (const array of arrays[lod]) array.set(matrix, 16 * fill[lod]);
      fill[lod]++;
      counts[set.kinds[lod]]++;
    }
  }
  set.meshes.forEach((parts, lod) => parts.forEach((mesh) => {
    if (mesh.count === 0 && fill[lod] === 0) return;
    mesh.count = fill[lod];
    mesh.instanceMatrix.needsUpdate = true;
  }));
}

// Tints every level of `set` with its colour of `LOD_COLORS`, or restores the materials;
// a part has one tinted copy of its material, shared by its meshes and disposed when off.
function colorSet(set, on) {
  const meshes = [...set.meshes.flatMap((parts, lod) => parts.map((mesh) => [mesh, lod])), ...set.far.map((mesh) => [mesh, set.lods.length - 1])];
  for (const [mesh, lod] of meshes) {
    const tint = new THREE.Color(on ? LOD_COLORS[set.kinds[lod]] : 0xffffff);
    const part = mesh.userData.part;
    if (mesh.userData.impostor) {
      mesh.material.uniforms.tint.value = tint;
      continue;
    }
    if (on && !part.tinted) {
      part.tinted = part.material.clone();
      part.tinted.color = tint;
      part.tinted.map = part.material.map;
    }
    mesh.material = on ? part.tinted : part.material;
  }
  if (on) return;
  for (const parts of set.lods) {
    for (const part of parts) {
      part.tinted?.dispose();
      part.tinted = null;
    }
  }
}

function place(camera, controls, view, data, refs) {
  const top = Math.max(...data.heights) - Math.min(...data.heights);
  const middle = data.size / 2;
  const edge = heightAt(data, refs.base, middle, data.size);
  if (view === 'ground') {
    camera.position.set(refs.edge.x + 4, refs.edge.y + 1.6, refs.edge.z + 9);
    controls.target.set(refs.edge.x, refs.edge.y + 4, refs.edge.z - 4);
  } else if (view === 'edge') {
    camera.position.set(middle + 25, edge + 22, data.size + 70);
    controls.target.set(middle, edge + 10, data.size - 10);
  } else {
    camera.position.set(data.size * 1.25, top + data.size * 0.75, data.size * 1.25);
    controls.target.set(middle, top * 0.5, middle);
  }
  if (view !== 'ground' && data.ground) {
    const p = camera.position;
    p.y = Math.max(p.y, data.ground(p.x, p.z) + 20);
  }
  controls.update();
}

/**
 * The whole terrain, coarse, drawn behind the tile grounds; sets `data.ground`, its
 * height (nearest sample) at a point of the viewer frame.
 */
async function coarseTerrain(data, frame, map) {
  const side = Math.max(...data.terrain.size);
  const step = Math.max(FINE_STEP, side / 600);
  const n = Math.round(side / step) + 1;
  const heights = new Float32Array(await fetchBytes(`/api/heights?x=0&z=0&size=${side}&step=${step}`));
  data.ground = (px, pz) => {
    const i = Math.min(n - 1, Math.max(0, Math.round((px + data.x) / step)));
    const j = Math.min(n - 1, Math.max(0, Math.round((pz + data.z) / step)));
    return heights[j * n + i] - frame.base;
  };
  const material = new THREE.MeshLambertMaterial({ map, polygonOffset: true, polygonOffsetFactor: 4, polygonOffsetUnits: 4 });
  return heightMesh(heights, n, step, -data.x, -data.z, frame.base, material);
}

function setup(data) {
  const renderer = new THREE.WebGLRenderer({ canvas: document.getElementById('view'), antialias: true, preserveDrawingBuffer: true });
  renderer.setPixelRatio(window.devicePixelRatio);
  renderer.setSize(innerWidth, innerHeight);
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0xc9d9e8);
  scene.add(new THREE.HemisphereLight(0xeef4ff, 0x5a5440, 1.6));
  const sun = new THREE.DirectionalLight(0xffffff, 1.8);
  sun.position.copy(LIGHTS.direction);
  scene.add(sun);
  const far = 3 * Math.max(...data.terrain.size);
  const camera = new THREE.PerspectiveCamera(50, innerWidth / innerHeight, 0.1, far);
  const controls = new OrbitControls(camera, renderer.domElement);
  const onSample = (index) => { DITHER_FRAME.value = index % 64; };
  const taa = params.get('taa') === '0' ? null : new Accumulator(renderer, { onSample });
  addEventListener('resize', () => {
    camera.aspect = innerWidth / innerHeight;
    camera.updateProjectionMatrix();
    renderer.setSize(innerWidth, innerHeight);
    const size = renderer.getDrawingBufferSize(new THREE.Vector2());
    taa?.setSize(size.x, size.y);
  });
  return { renderer, scene, camera, controls, taa };
}

function report(state) {
  const { data, tiles, camera, counts } = state;
  let mature = 0, young = 0, ready = 0;
  for (const { groups } of tiles.loaded.values()) {
    if (!groups) continue;
    ready++;
    for (const [id, g] of groups) {
      if (data.index.variants[id].name.includes('_young')) young += g.count; else mature += g.count;
    }
  }
  const p = camera.position;
  panel.innerHTML = `<b>Tiles</b> ${ready} of ${data.index.tiles.length} loaded (${data.index.tile_size} m, within ${radius} m)${tiles.pending ? `, ${tiles.pending} loading` : ''}<br>`
    + `<b>Trees loaded</b> ${mature} mature, ${young} young<br>`
    + `<b>LOD</b> mesh ${counts[0]} / reduced ${counts[1]} / impostor ${counts[2]}${colored ? ' (blue: level 0, yellow: reduced mesh, magenta: impostor)' : ''} · bias ${lodScale.toFixed(2)}<br>`
    + `<b>Camera</b> ${(p.x + data.x).toFixed(1)}, ${p.y.toFixed(1)}, ${(p.z + data.z).toFixed(1)} m (from the terrain origin; height above the region low point)<br>`
    + `<b>Red figure</b> 1.8 m · <b>pole</b> 10 m, 1 m bands`;
}

/**
 * Milliseconds per frame over `frames` frames, each waited for with a one-pixel read:
 * `plain` renders the scene to the canvas, `accumulating` is a frame of the temporal
 * antialiasing before it converges (a render, a blend and a copy), `converged` one after
 * it (a copy).
 */
function benchmark({ renderer, scene, camera, taa }, frames = 100) {
  const gl = renderer.getContext();
  const pixel = new Uint8Array(4);
  const time = (draw) => {
    draw();
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    const start = performance.now();
    for (let i = 0; i < frames; i++) {
      draw();
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    }
    return (performance.now() - start) / frames;
  };
  const result = { plain: time(() => renderer.render(scene, camera)) };
  if (taa) {
    result.accumulating = time(() => { taa.count = Math.min(taa.count, 1); taa.render(scene, camera); });
    result.converged = time(() => { taa.count = taa.samples; taa.render(scene, camera); });
    taa.reset();
  }
  return result;
}

async function main() {
  const data = await load();
  const base = Math.min(...data.heights);
  const terrainOrigin = data.terrain.origin;
  const frame = { origin: [terrainOrigin[0] + data.x, terrainOrigin[1] + data.z], base, terrainOrigin };
  const { renderer, scene, camera, controls, taa } = setup(data);
  const map = gridTexture();
  scene.add(await coarseTerrain(data, frame, map));
  const refs = references(data, base, { x: data.size / 2, z: data.size - 1 });
  scene.add(refs.group);
  const variants = new Variants(scene, data.index, renderer);
  const tiles = new Tiles(scene, data.index, frame, new THREE.MeshLambertMaterial({ map }));
  place(camera, controls, params.get('view') ?? 'overview', data, refs);
  const state = { data, tiles, camera, counts: [0, 0, 0] };
  const relod = () => {
    state.counts = assignLods(variants, tiles, camera);
    taa?.reset();
  };
  let moved = true;
  let updates = 0;
  controls.addEventListener('change', () => { moved = true; });
  setInterval(() => {
    tiles.update(camera);
    updates++;
    if (moved || tiles.changed || variants.fresh) {
      tiles.changed = false;
      variants.fresh = false;
      moved = false;
      relod();
    }
  }, 250);
  addEventListener('keydown', (e) => {
    const views = { 1: 'overview', 2: 'edge', 3: 'ground' };
    if (views[e.key]) place(camera, controls, views[e.key], data, refs);
    if (e.key === 'l' || e.key === 'L') { colored = !colored; variants.sets.forEach((s) => s.meshes && colorSet(s, colored)); taa?.reset(); }
    if (e.key === '[' || e.key === ']') { lodScale *= e.key === ']' ? 1.25 : 0.8; relod(); }
  });
  const bar = document.getElementById('bar');
  renderer.setAnimationLoop(() => {
    controls.update();
    if (taa) taa.render(scene, camera);
    else renderer.render(scene, camera);
    report(state);
    const distance = camera.position.distanceTo(controls.target);
    const pixelsPerMeter = innerHeight / (2 * distance * Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)));
    const meters = [1, 2, 5, 10, 20, 50, 100, 200, 500].find((m) => m * pixelsPerMeter > 80) ?? 1000;
    bar.style.width = `${meters * pixelsPerMeter}px`;
    document.getElementById('scalelabel').textContent = `${meters} m at the orbit target`;
  });
  const idle = () => updates > 1 && tiles.pending === 0 && [...tiles.loaded.values()].every((e) => e.groups) && variants.settled() && !tiles.changed && !variants.fresh;
  window.viewer = {
    scene, renderer, camera, controls, tiles, variants, relod, idle, taa,
    converged: () => !taa || taa.converged,
    benchmark: (frames) => benchmark({ renderer, scene, camera, taa }, frames),
    place: (view) => { place(camera, controls, view, data, refs); moved = true; },
    colorLods: (on) => { colored = on; variants.sets.forEach((s) => s.meshes && colorSet(s, on)); taa?.reset(); },
  };
  window.viewerReady = true;
}

main().catch((error) => { panel.textContent = `Error: ${error.message}`; console.error(error); });
