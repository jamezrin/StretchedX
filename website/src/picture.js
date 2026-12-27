import * as THREE from 'three'
import { FIGURE_Z, HEAD } from './world.js'

// Draws the world and puts it on the screen like a game does. In the monitor's own
// shape the picture fits as it is. In 4:3 it is made narrower, with less at the
// sides, and the graphics card then pulls it to the edges. The screen is always full.

export const STRETCH = 4 / 3
/** How wide the head in the film is on the screen in 16:9, in pixels. */
export const HEAD_PIXELS = 12

const QUAD = `varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 0., 1.); }`

const BRIGHT = `
varying vec2 vUv; uniform sampler2D tMap; uniform vec2 uTexel;
void main(){
  vec3 c = vec3(0.);
  for (int y = 0; y < 2; y++) for (int x = 0; x < 2; x++)
    c += min(texture2D(tMap, vUv + (vec2(x, y) * 2. - 1.) * uTexel).rgb, vec3(12.));
  c *= .25;
  float l = max(c.r, max(c.g, c.b));
  gl_FragColor = vec4(c * smoothstep(.35, 1.3, l), 1.);
}`

const DOWN = `
varying vec2 vUv; uniform sampler2D tMap; uniform vec2 uTexel;
void main(){
  vec3 c = texture2D(tMap, vUv).rgb * 4.;
  c += texture2D(tMap, vUv + uTexel).rgb + texture2D(tMap, vUv - uTexel).rgb;
  c += texture2D(tMap, vUv + vec2(uTexel.x, -uTexel.y)).rgb + texture2D(tMap, vUv + vec2(-uTexel.x, uTexel.y)).rgb;
  gl_FragColor = vec4(c / 8., 1.);
}`

const UP = `
varying vec2 vUv; uniform sampler2D tMap, tMore; uniform vec2 uTexel; uniform float uMix;
void main(){
  vec3 c = vec3(0.);
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++)
    c += texture2D(tMore, vUv + vec2(x, y) * uTexel).rgb * float((2 - abs(x)) * (2 - abs(y)));
  gl_FragColor = vec4(texture2D(tMap, vUv).rgb + c / 16. * uMix, 1.);
}`

// Shafts of light: smear what is bright away from the wall of light.
const RAYS = `
varying vec2 vUv; uniform sampler2D tMap; uniform vec2 uCenter; uniform float uReach;
void main(){
  vec2 step_ = (uCenter - vUv) * uReach / 14.;
  vec2 p = vUv; vec3 c = vec3(0.); float w = 1.;
  for (int i = 0; i < 14; i++) { c += min(texture2D(tMap, p).rgb, vec3(3.)) * w; p += step_; w *= .93; }
  gl_FragColor = vec4(c / 9., 1.);
}`

const STREAK = `
varying vec2 vUv; uniform sampler2D tMap; uniform float uReach;
void main(){
  vec3 c = vec3(0.); float s = 0.;
  for (int i = -8; i <= 8; i++) { float w = exp(-float(i * i) * .03); c += texture2D(tMap, vUv + vec2(float(i) * uReach, 0.)).rgb * w; s += w; }
  gl_FragColor = vec4(c / s, 1.);
}`

const FINAL = `
varying vec2 vUv;
uniform sampler2D tMap, tBloom, tRays, tStreak;
uniform vec2 uCenter, uCell, uFocus, uScreen;
uniform float uPull, uCells, uRush, uSplit, uGlow, uFlash, uFade, uTime, uAspect;
uniform vec3 uFlashColor;
float hash(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
vec3 look(vec2 p){ return texture2D(tMap, p).rgb + texture2D(tRays, p).rgb * .34 * uGlow; }
vec3 film(vec3 x){ x *= .92; return clamp((x * (2.51 * x + .03)) / (x * (2.43 * x + .59) + .14), 0., 1.); }
void main(){
  vec2 p = vUv;
  // Real pixels: cells that are square in the picture, and get wider with it.
  vec2 cell = (p - uFocus) / uCell;
  vec2 snapped = (floor(cell) + .5) * uCell + uFocus;
  vec2 q = mix(p, snapped, step(.5, uCells));
  float grain = hash(vUv * uScreen + fract(uTime) * 91.7);
  vec3 c = vec3(0.);
  if (uRush > .002) {
    vec2 to = (uCenter - q) * uRush;
    for (int i = 0; i < 26; i++) c += look(q + to * (float(i) + grain) / 26.);
    c /= 26.;
  } else if (abs(uPull) > .002) {
    float k = (q.x - .5) * uPull;
    for (int i = 0; i < 10; i++) {
      float f = (float(i) + grain) / 10.;
      vec3 s = look(vec2(q.x - k * f, q.y));
      c += s * vec3(1.5 - f, 1., .5 + f) ;
    }
    c /= 10.;
  } else {
    vec2 o = (q - .5) * dot(q - .5, q - .5) * uSplit;
    c = vec3(look(q + o).r, look(q).g, look(q - o).b);
  }
  if (uCells > .5) {
    vec2 f = abs(fract(cell) - .5);
    c *= 1. - .22 * smoothstep(.44, .5, max(f.x, f.y));
  }
  c += (texture2D(tBloom, p).rgb * .075 + texture2D(tStreak, p).rgb * vec3(.16, .11, .07)) * uGlow;
  vec2 e = (vUv - .5) * vec2(1., .9);
  c *= 1. - dot(e, e) * .85;
  c = film(c);
  c = pow(c, vec3(1. / 2.2));
  c = mix(c, c * c * (3. - 2. * c), .3);
  c += (grain - .5) * .045;
  c = mix(c, uFlashColor, uFlash);
  gl_FragColor = vec4(c * uFade, 1.);
}`

export function createPicture(canvas, world) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: false, powerPreference: 'high-performance', alpha: false })
  renderer.outputColorSpace = THREE.LinearSRGBColorSpace
  renderer.toneMapping = THREE.NoToneMapping
  renderer.setClearColor(0x000000, 0)

  const eye = new THREE.PerspectiveCamera(40, 1, 0.3, 260)
  const flip = new THREE.Matrix4().makeScale(1, -1, 1)
  const under = new THREE.PerspectiveCamera(40, 1, 0.3, 260)

  const target = (samples = 0, depthBuffer = false) =>
    new THREE.WebGLRenderTarget(4, 4, { type: THREE.HalfFloatType, samples, depthBuffer })
  const main = target(4, true), mirror = target(0, true)
  const down = [0, 1, 2, 3, 4].map(() => target()), up = [0, 1, 2, 3].map(() => target())
  const rays = [target(), target()], streak = [target(), target()]

  const flat = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1)
  const quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2))
  quad.frustumCulled = false
  const stage = new THREE.Scene().add(quad)
  const pass = (fragmentShader, uniforms) =>
    new THREE.ShaderMaterial({
      vertexShader: QUAD, fragmentShader, depthTest: false, depthWrite: false,
      uniforms: Object.fromEntries(Object.entries(uniforms).map(([k, value]) => [k, { value }])),
    })
  const v2 = () => new THREE.Vector2()
  const bright = pass(BRIGHT, { tMap: null, uTexel: v2() })
  const shrink = pass(DOWN, { tMap: null, uTexel: v2() })
  const grow = pass(UP, { tMap: null, tMore: null, uTexel: v2(), uMix: 1 })
  const shafts = pass(RAYS, { tMap: null, uCenter: v2(), uReach: 0.5 })
  const wipe = pass(STREAK, { tMap: null, uReach: 0.01 })
  const final = pass(FINAL, {
    tMap: main.texture, tBloom: up[0].texture, tRays: rays[1].texture, tStreak: streak[1].texture,
    uCenter: v2(), uCell: v2().set(1, 1), uFocus: v2(), uScreen: v2(), uPull: 0, uCells: 0,
    uRush: 0, uSplit: 0, uGlow: 1, uFlash: 0, uFade: 1, uTime: 0, uAspect: 1, uFlashColor: new THREE.Vector3(0.941, 0.788, 0.227),
  })
  const draw = (material, to) => {
    quad.material = material
    renderer.setRenderTarget(to)
    renderer.render(stage, flat)
  }
  const texel = (m, t) => m.uniforms.uTexel.value.set(1 / t.width, 1 / t.height)

  let w = 1, h = 1, quality = 1
  function resize() {
    w = canvas.clientWidth || innerWidth
    h = canvas.clientHeight || innerHeight
    const most = 2.6e6 * quality
    const ratio = Math.min(devicePixelRatio || 1, 2, Math.sqrt(most / (w * h)))
    renderer.setPixelRatio(ratio)
    renderer.setSize(w, h, false)
    const W = Math.round(w * ratio), H = Math.round(h * ratio)
    main.setSize(W, H)
    mirror.setSize(W >> 1, H >> 1)
    down.forEach((t, i) => t.setSize(Math.max(W >> (i + 1), 2), Math.max(H >> (i + 1), 2)))
    up.forEach((t, i) => t.setSize(down[i].width, down[i].height))
    rays.forEach((t) => t.setSize(W >> 2, H >> 2))
    streak.forEach((t) => t.setSize(W >> 3, H >> 3))
    world.size.value.set(W, H)
    world.uPx.value = H
    final.uniforms.uScreen.value.set(W, H)
  }

  const point = new THREE.Vector3()
  const project = (x, y, z) => {
    point.set(x, y, z).project(eye)
    return [point.x * 0.5 + 0.5, point.y * 0.5 + 0.5]
  }

  function render(shot, time, pull) {
    const aspect = w / h / shot.stretch
    // A narrow window has to step back to keep the scene in the picture.
    const tall = Math.max(Math.tan((shot.fov * Math.PI) / 360), (shot.wide * STRETCH * h) / w)
    eye.fov = (Math.atan(tall) * 360) / Math.PI
    eye.aspect = aspect
    eye.position.set(...shot.eye)
    eye.up.set(Math.sin(shot.roll), Math.cos(shot.roll), 0)
    eye.lookAt(...shot.at)
    eye.updateProjectionMatrix()
    eye.updateMatrixWorld()
    world.set(shot, time, eye.position)

    // The world upside down, seen by the wet floor.
    under.matrixAutoUpdate = false
    under.projectionMatrix.copy(eye.projectionMatrix)
    under.projectionMatrixInverse.copy(eye.projectionMatrixInverse)
    world.floor.visible = false
    world.dust.visible = false
    renderer.setRenderTarget(mirror)
    under.matrixWorld.copy(eye.matrixWorld)
    under.matrixWorldInverse.multiplyMatrices(eye.matrixWorldInverse, flip)
    under.matrixWorldAutoUpdate = false
    renderer.render(world.scene, under)
    world.floor.visible = true
    world.dust.visible = true
    world.mirror.value = mirror.texture
    renderer.setRenderTarget(main)
    renderer.render(world.scene, eye)

    bright.uniforms.tMap.value = main.texture
    texel(bright, main)
    draw(bright, down[0])
    for (let i = 1; i < down.length; i++) {
      shrink.uniforms.tMap.value = down[i - 1].texture
      texel(shrink, down[i - 1])
      draw(shrink, down[i])
    }
    for (let i = up.length - 1; i >= 0; i--) {
      const from = i === up.length - 1 ? down[i + 1] : up[i + 1]
      grow.uniforms.tMap.value = down[i].texture
      grow.uniforms.tMore.value = from.texture
      texel(grow, from)
      draw(grow, up[i])
    }
    const center = project(0, 11, -70)
    shafts.uniforms.uCenter.value.set(...center)
    shafts.uniforms.tMap.value = down[2].texture
    shafts.uniforms.uReach.value = 0.75
    draw(shafts, rays[0])
    shafts.uniforms.tMap.value = rays[0].texture
    shafts.uniforms.uReach.value = 0.12
    draw(shafts, rays[1])
    wipe.uniforms.tMap.value = down[3].texture
    wipe.uniforms.uReach.value = 0.012
    draw(wipe, streak[0])
    wipe.uniforms.tMap.value = streak[0].texture
    wipe.uniforms.uReach.value = 0.035
    draw(wipe, streak[1])

    // The grid of pixels hangs on the head, so that is always 12 of them wide.
    const left = project(-HEAD.width / 2, HEAD.y, FIGURE_Z), right = project(HEAD.width / 2, HEAD.y, FIGURE_Z)
    const cell = (right[0] - left[0]) / HEAD_PIXELS
    const u = final.uniforms
    u.uCenter.value.set(...center)
    u.uPull.value = pull
    u.uCells.value = shot.cell > 0 ? 1 : 0
    u.uCell.value.set(cell, cell * aspect)
    u.uFocus.value.set(...left)
    u.uRush.value = shot.rush
    u.uSplit.value = shot.cell > 0 ? 0 : 0.012 + shot.split
    u.uGlow.value = shot.glow
    u.uFlash.value = shot.flash
    u.uFade.value = shot.fade
    u.uTime.value = time
    draw(final, null)
    // Where the head is on the screen, from 0 to 1.
    return { left: left[0], right: right[0], top: 1 - project(0, HEAD.y + 0.13, FIGURE_Z)[1] }
  }

  resize()
  return {
    render, resize, project, eye,
    advance: world.advance,
    target: world.target,
    /** A shot at a point of the window. `near` is how many pixels beside the figure still count. */
    shoot(x, y, near, how) {
      return world.target.shoot(eye, (x / w) * 2 - 1, 1 - (y / h) * 2, { ...how, loose: [(near * 2) / w, (near * 2) / h] })
    },
    // Without its figure the film still works, so a lost file does not stop it.
    ready: world.ready.catch((error) => console.warn('The figure is missing.', error)),
    lower() {
      if (quality < 0.3) return
      quality *= 0.7
      resize()
    },
  }
}
