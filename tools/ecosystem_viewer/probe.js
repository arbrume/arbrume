/**
 * Coverage probe: how much of the screen one variant covers at each level of detail and
 * distance, against level 0 rendered without mipmaps at `REFERENCE` times the resolution.
 * A pixel's coverage is 1 - (white background - black background), so antialiasing counts.
 */
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { LIGHTS, drawable, mipLoader, variantLods } from './lods.js';

const FRAME = 1000;
const REFERENCE = 4;
const FOV = 50;
const renderer = new THREE.WebGLRenderer({ canvas: document.getElementById('view'), antialias: true });
const loader = new GLTFLoader();
const ktx2 = mipLoader(renderer);
const cache = new Map();

async function lodsOf(file) {
  if (!cache.has(file)) {
    cache.set(file, variantLods(loader, `/data/${file}`, ktx2).then((lods) => {
      return lods.map((lod) => ({ ...lod, parts: drawable(lod) }));
    }));
  }
  return cache.get(file);
}

function sceneOf(parts, lit = false) {
  const scene = new THREE.Scene();
  if (lit) {
    scene.add(new THREE.HemisphereLight(0xeef4ff, 0x5a5440, 1.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.8);
    sun.position.copy(LIGHTS.direction);
    scene.add(sun);
  } else {
    scene.add(new THREE.HemisphereLight(0xffffff, 0xffffff, 3));
  }
  for (const p of parts) {
    let material = p.material;
    if (material.uniforms) material.uniforms.unlit.value = window.unlit ? 1 : 0;
    else if (window.unlit) material = new THREE.MeshBasicMaterial({ map: material.map, color: material.color, vertexColors: material.vertexColors, alphaTest: material.alphaTest, side: material.side });
    const mesh = new THREE.InstancedMesh(p.geometry, material, 1);
    mesh.setMatrixAt(0, new THREE.Matrix4());
    mesh.frustumCulled = false;
    scene.add(mesh);
  }
  return scene;
}

function crop(box, camera, frame) {
  const corners = [];
  for (let k = 0; k < 8; k++) corners.push(new THREE.Vector3(k & 1 ? box.max.x : box.min.x, k & 2 ? box.max.y : box.min.y, k & 4 ? box.max.z : box.min.z).project(camera));
  const clamp = (v) => Math.min(frame, Math.max(0, v));
  const xs = corners.map((c) => clamp((c.x * 0.5 + 0.5) * frame));
  const ys = corners.map((c) => clamp((0.5 - c.y * 0.5) * frame));
  const x0 = Math.floor(Math.min(...xs)), y0 = Math.floor(Math.min(...ys));
  return [x0, y0, Math.max(1, Math.ceil(Math.max(...xs)) - x0), Math.max(1, Math.ceil(Math.max(...ys)) - y0)];
}

function coverage(scene, box, distance, elevation, frame) {
  const camera = new THREE.PerspectiveCamera(FOV, 1, 0.1, 5000);
  const center = box.getCenter(new THREE.Vector3());
  const e = THREE.MathUtils.degToRad(elevation);
  camera.position.set(center.x, center.y + distance * Math.sin(e), center.z + distance * Math.cos(e));
  camera.lookAt(center);
  camera.updateMatrixWorld();
  const [x, y, w, h] = crop(box, camera, frame);
  camera.setViewOffset(frame, frame, x, y, w, h);
  const target = new THREE.WebGLRenderTarget(w, h, { samples: 4 });
  const pixels = [new Uint8Array(4 * w * h), new Uint8Array(4 * w * h)];
  [0x000000, 0xffffff].forEach((background, k) => {
    scene.background = new THREE.Color(background);
    renderer.setRenderTarget(target);
    renderer.render(scene, camera);
    renderer.readRenderTargetPixels(target, 0, 0, w, h, pixels[k]);
  });
  renderer.setRenderTarget(null);
  target.dispose();
  let sum = 0;
  const color = [0, 0, 0];
  for (let i = 0; i < w * h; i++) {
    const delta = (pixels[1][4 * i] - pixels[0][4 * i] + pixels[1][4 * i + 1] - pixels[0][4 * i + 1] + pixels[1][4 * i + 2] - pixels[0][4 * i + 2]) / 765;
    sum += 1 - delta;
    for (let c = 0; c < 3; c++) color[c] += pixels[0][4 * i + c];
  }
  lastColor = color.map((c) => Math.round(c / Math.max(sum, 1e-6)));
  return sum;
}

let lastColor = [0, 0, 0];

// Coverage of every level at `distance`, as a fraction of the reference.
async function measure(file, distance, elevation = 10) {
  const lods = await lodsOf(file);
  const box = new THREE.Box3();
  lods[0].parts.forEach((p) => { p.geometry.computeBoundingBox(); box.union(p.geometry.boundingBox); });
  const maps = lods[0].parts.map((p) => p.material.map).filter(Boolean);
  const filters = maps.map((map) => map.minFilter);
  maps.forEach((map) => { map.minFilter = THREE.LinearFilter; map.needsUpdate = true; });
  const coverage2c = lods[0].parts.map((p) => p.material.alphaToCoverage);
  lods[0].parts.forEach((p) => { p.material.alphaToCoverage = false; p.material.needsUpdate = true; });
  const reference = coverage(sceneOf(lods[0].parts, true), box, distance, elevation, FRAME * REFERENCE) / REFERENCE ** 2;
  const referenceColor = lastColor;
  maps.forEach((map, k) => { map.minFilter = filters[k]; map.needsUpdate = true; });
  lods[0].parts.forEach((p, k) => { p.material.alphaToCoverage = coverage2c[k]; p.material.needsUpdate = true; });
  const levels = [];
  const colors = [];
  for (const lod of lods) {
    levels.push(coverage(sceneOf(lod.parts, true), box, distance, elevation, FRAME) / reference);
    colors.push(lastColor);
  }
  return { reference, referenceColor, levels, colors };
}

window.probe = { measure };
window.probeReady = true;
