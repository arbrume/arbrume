// Ecosystem viewer: one tile of the output of `arbrume ecosystem --grow`, with the
// terrain, every tree and young plant as instances of its variant, a 10 m grid, a 1.8 m
// figure and a 10 m pole at the middle of the near edge of the tile. Query: ?x=&z=&size=
// (meters from the terrain origin), &view=overview|edge|ground.
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';

const RECORD = 40;
const LOD_DISTANCES = [60, 200];
const params = new URLSearchParams(location.search);
const panel = document.getElementById('panel');

const fetchJson = async (url) => (await fetch(url)).json();
const fetchBytes = async (url) => (await fetch(url)).arrayBuffer();

async function load() {
  const terrain = await fetchJson('/data/terrain.json');
  const forest = await fetchJson('/data/forest.json');
  const [sx, sz] = terrain.size;
  const size = Number(params.get('size') ?? Math.min(300, sx, sz));
  const x = Number(params.get('x') ?? (sx - size) / 2);
  const z = Number(params.get('z') ?? (sz - size) / 2);
  const step = Number(params.get('step') ?? Math.max(1, size / 300));
  const tile = `x=${x}&z=${z}&size=${size}`;
  const heights = new Float32Array(await fetchBytes(`/api/heights?${tile}&step=${step}`));
  const records = await fetchBytes(`/api/instances?${tile}`);
  return { terrain, forest, size, x, z, step, heights, records };
}

function decode(records, origin, base) {
  const view = new DataView(records);
  const trees = [];
  for (let at = 0; at < records.byteLength; at += RECORD) {
    const f = (k) => view.getFloat32(at + 4 * k, true);
    trees.push({
      position: new THREE.Vector3(f(0) - origin[0], f(1) - base, f(2) - origin[1]),
      rotation: new THREE.Quaternion(f(3), f(4), f(5), f(6)),
      scale: f(7),
      species: view.getUint16(at + 32, true),
      variant: view.getUint16(at + 34, true),
    });
  }
  return trees;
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

function terrainMesh(data, base) {
  const n = Math.round(data.size / data.step) + 1;
  const geometry = new THREE.PlaneGeometry(data.size, data.size, n - 1, n - 1);
  geometry.rotateX(-Math.PI / 2);
  geometry.translate(data.size / 2, 0, data.size / 2);
  const position = geometry.attributes.position;
  for (let k = 0; k < position.count; k++) position.setY(k, data.heights[k] - base);
  geometry.computeVertexNormals();
  const map = gridTexture();
  map.repeat.set(data.size / 10, data.size / 10);
  return new THREE.Mesh(geometry, new THREE.MeshLambertMaterial({ map }));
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
  return { group, base, head: new THREE.Vector3(spot.x, y + 1.7, spot.z), edge: new THREE.Vector3(spot.x, y, spot.z) };
}


async function variantLods(loader, file) {
  const gltf = await loader.loadAsync(`/data/${file}`);
  const lods = [];
  gltf.scene.traverse((node) => {
    const match = /_LOD(\d+)$/.exec(node.name);
    if (!match) return;
    const parts = [];
    node.updateWorldMatrix(true, true);
    node.traverse((mesh) => {
      if (mesh.isMesh) parts.push({ geometry: mesh.geometry.clone().applyMatrix4(mesh.matrixWorld), material: mesh.material });
    });
    lods[Number(match[1])] = parts;
  });
  return lods.filter(Boolean);
}

async function instances(scene, forest, trees) {
  const loader = new GLTFLoader();
  const byVariant = new Map();
  for (const t of trees) {
    const key = `${t.species}/${t.variant}`;
    if (!byVariant.has(key)) byVariant.set(key, []);
    byVariant.get(key).push(t);
  }
  const sets = [];
  await Promise.all([...byVariant].map(async ([key, members]) => {
    const [s, v] = key.split('/').map(Number);
    const file = forest.species[s].variants[v].file;
    const lods = await variantLods(loader, file);
    const meshes = lods.map((parts) => parts.map((p) => {
      const mesh = new THREE.InstancedMesh(p.geometry, p.material, members.length);
      mesh.count = 0;
      mesh.frustumCulled = false;
      scene.add(mesh);
      return mesh;
    }));
    sets.push({ members, meshes, matrices: members.map((t) => new THREE.Matrix4().compose(t.position, t.rotation, new THREE.Vector3(t.scale, t.scale, t.scale))) });
  }));
  return sets;
}

function assignLods(sets, camera) {
  const counts = [0, 0, 0];
  for (const set of sets) {
    const fill = set.meshes.map(() => 0);
    set.members.forEach((t, k) => {
      const d = camera.position.distanceTo(t.position);
      const lod = Math.min(set.meshes.length - 1, d < LOD_DISTANCES[0] ? 0 : d < LOD_DISTANCES[1] ? 1 : 2);
      for (const mesh of set.meshes[lod]) mesh.setMatrixAt(fill[lod], set.matrices[k]);
      fill[lod]++;
      counts[Math.min(lod, 2)]++;
    });
    set.meshes.forEach((parts, lod) => parts.forEach((mesh) => { mesh.count = fill[lod]; mesh.instanceMatrix.needsUpdate = true; }));
  }
  return counts;
}

function edgeHeight(data, base, px) {
  return heightAt(data, base, px, data.size);
}

function place(camera, controls, view, data, refs) {
  const top = Math.max(...data.heights) - Math.min(...data.heights);
  const middle = data.size / 2;
  const edge = edgeHeight(data, refs.base, middle);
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
  controls.update();
}

async function main() {
  const data = await load();
  const base = Math.min(...data.heights);
  const origin = [data.terrain.origin[0] + data.x, data.terrain.origin[1] + data.z];
  const trees = decode(data.records, origin, base);
  const renderer = new THREE.WebGLRenderer({ canvas: document.getElementById('view'), antialias: true, preserveDrawingBuffer: true });
  renderer.setPixelRatio(window.devicePixelRatio);
  renderer.setSize(innerWidth, innerHeight);
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0xc9d9e8);
  scene.fog = new THREE.Fog(0xc9d9e8, data.size * 1.5, data.size * 4);
  scene.add(new THREE.HemisphereLight(0xeef4ff, 0x5a5440, 1.6));
  const sun = new THREE.DirectionalLight(0xffffff, 1.8);
  sun.position.set(-0.5, 1, 0.3);
  scene.add(sun);
  const camera = new THREE.PerspectiveCamera(50, innerWidth / innerHeight, 0.1, data.size * 8);
  const controls = new OrbitControls(camera, renderer.domElement);
  scene.add(terrainMesh(data, base));
  const refs = references(data, base, { x: data.size / 2, z: data.size - 1 });
  scene.add(refs.group);
  const sets = await instances(scene, data.forest, trees);
  place(camera, controls, params.get('view') ?? 'overview', data, refs);
  const names = data.forest.species.map((s) => s.name);
  const young = trees.filter((t) => names[t.species].includes('_young')).length;
  const tallest = trees.reduce((m, t) => Math.max(m, t.scale * data.forest.species[t.species].variants[t.variant].height), 0);
  let counts = assignLods(sets, camera);
  const report = () => {
    const p = camera.position;
    panel.innerHTML = `<b>Tile</b> ${data.size} m × ${data.size} m at (${data.x}, ${data.z})<br>`
      + `<b>Trees</b> ${trees.length - young} mature, ${young} young (${(10000 * (trees.length - young) / data.size ** 2).toFixed(0)} mature/ha)<br>`
      + `<b>Tallest</b> ${tallest.toFixed(1)} m · <b>LOD</b> ${counts.join(' / ')}<br>`
      + `<b>Camera</b> ${p.x.toFixed(1)}, ${p.y.toFixed(1)}, ${p.z.toFixed(1)} m (above tile low point)<br>`
      + `<b>Red figure</b> 1.8 m · <b>pole</b> 10 m, 1 m bands`;
  };
  let pending = false;
  controls.addEventListener('change', () => {
    if (pending) return;
    pending = true;
    setTimeout(() => { counts = assignLods(sets, camera); pending = false; }, 200);
  });
  addEventListener('keydown', (e) => {
    const views = { 1: 'overview', 2: 'edge', 3: 'ground' };
    if (views[e.key]) place(camera, controls, views[e.key], data, refs);
  });
  addEventListener('resize', () => {
    camera.aspect = innerWidth / innerHeight;
    camera.updateProjectionMatrix();
    renderer.setSize(innerWidth, innerHeight);
  });
  const bar = document.getElementById('bar');
  renderer.setAnimationLoop(() => {
    controls.update();
    renderer.render(scene, camera);
    report();
    const distance = camera.position.distanceTo(controls.target);
    const pixelsPerMeter = innerHeight / (2 * distance * Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)));
    const meters = [1, 2, 5, 10, 20, 50, 100, 200, 500].find((m) => m * pixelsPerMeter > 80) ?? 1000;
    bar.style.width = `${meters * pixelsPerMeter}px`;
    document.getElementById('scalelabel').textContent = `${meters} m at the orbit target`;
  });
  window.viewerReady = true;
}

main().catch((error) => { panel.textContent = `Error: ${error.message}`; console.error(error); });
