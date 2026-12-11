/**
 * Temporal antialiasing by accumulation, for a viewer whose scene is still most of the
 * time. Each frame renders the scene once to the canvas as usual (multisampled, sRGB),
 * with the camera moved by a sub-pixel offset of the Halton (2, 3) sequence and
 * `onSample(index)` called first (the viewer moves its dither there), copies it, and
 * folds it into a history target as a running mean in linear light. A moving camera or a
 * call to `reset()` restarts the mean from the next frame, so nothing ghosts: in motion
 * the frame is the plain one. After `samples` frames the history is the mean of all of
 * them and is only shown again. There is no reprojection: the average is over the still
 * frames only. Each sample being an ordinary frame, the mean has the colours of the
 * frames, only without their grain.
 */
import * as THREE from 'three';
import { FullScreenQuad } from 'three/addons/postprocessing/Pass.js';

const VERTEX = /* glsl */ `
varying vec2 vUv;
void main() {
  vUv = uv;
  gl_Position = vec4(position.xy, 0.0, 1.0);
}`;

// The copied frame holds sRGB codes: decoded to linear light before averaging.
const BLEND = /* glsl */ `
uniform sampler2D frame;
uniform float weight;
varying vec2 vUv;
void main() {
  vec3 c = texture2D(frame, vUv).rgb;
  vec3 linear = mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
  gl_FragColor = vec4(linear, weight);
}`;

const SHOW = /* glsl */ `
uniform sampler2D history;
varying vec2 vUv;
void main() {
  gl_FragColor = vec4(texture2D(history, vUv).rgb, 1.0);
  #include <colorspace_fragment>
}`;

/** Element `index` (from 1) of the van der Corput sequence in `base`, in `[0, 1)`. */
function halton(index, base) {
  let result = 0, fraction = 1 / base;
  for (let i = index; i > 0; i = Math.floor(i / base), fraction /= base) result += fraction * (i % base);
  return result;
}

export class Accumulator {
  constructor(renderer, { samples = 32, onSample = () => {} } = {}) {
    Object.assign(this, { renderer, samples, onSample });
    this.count = 0;
    this.key = new Float64Array(32);
    this.history = new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, depthBuffer: false });
    this.blend = new FullScreenQuad(new THREE.ShaderMaterial({
      uniforms: { frame: { value: null }, weight: { value: 1 } },
      vertexShader: VERTEX,
      fragmentShader: BLEND,
      blending: THREE.CustomBlending,
      blendSrc: THREE.SrcAlphaFactor,
      blendDst: THREE.OneMinusSrcAlphaFactor,
      depthTest: false,
      depthWrite: false,
    }));
    this.show = new FullScreenQuad(new THREE.ShaderMaterial({
      uniforms: { history: { value: this.history.texture } },
      vertexShader: VERTEX,
      fragmentShader: SHOW,
      depthTest: false,
      depthWrite: false,
    }));
    const size = renderer.getDrawingBufferSize(new THREE.Vector2());
    this.setSize(size.x, size.y);
  }

  /** Restarts the mean at the next frame. */
  reset() {
    this.count = 0;
  }

  /** `true` once the history holds every sample of a still view. */
  get converged() {
    return this.count >= this.samples;
  }

  /** Sizes the targets to the drawing buffer, `width` by `height` pixels. */
  setSize(width, height) {
    this.history.setSize(width, height);
    this.frame?.dispose();
    this.frame = new THREE.FramebufferTexture(width, height);
    this.blend.material.uniforms.frame.value = this.frame;
    this.reset();
  }

  /** Whether the camera moved since the last frame (its world and projection matrices). */
  moved(camera) {
    const now = [...camera.matrixWorld.elements, ...camera.projectionMatrix.elements];
    const moved = now.some((v, i) => v !== this.key[i]);
    this.key.set(now);
    return moved;
  }

  /** Renders the next sample to the canvas and folds it into the history. */
  sample(scene, camera) {
    const { renderer } = this;
    const size = renderer.getDrawingBufferSize(new THREE.Vector2());
    const index = this.count + 1;
    camera.setViewOffset(size.x, size.y, halton(index, 2) - 0.5, halton(index, 3) - 0.5, size.x, size.y);
    this.onSample(this.count);
    renderer.setRenderTarget(null);
    renderer.render(scene, camera);
    camera.clearViewOffset();
    this.key.set(camera.projectionMatrix.elements, 16);
    renderer.copyFramebufferToTexture(this.frame);
    this.blend.material.uniforms.weight.value = 1 / index;
    const autoClear = renderer.autoClear;
    renderer.autoClear = false;
    renderer.setRenderTarget(this.history);
    this.blend.render(renderer);
    renderer.autoClear = autoClear;
    this.count = index;
  }

  /** Draws one frame of `scene` seen by `camera` to the canvas. */
  render(scene, camera) {
    camera.updateMatrixWorld();
    if (this.moved(camera)) this.reset();
    if (this.count < this.samples) this.sample(scene, camera);
    this.renderer.setRenderTarget(null);
    this.show.render(this.renderer);
  }
}
