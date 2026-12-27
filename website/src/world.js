import * as THREE from 'three'
import { loadFigure } from './figure.js'
import { createTarget, HOLES, MARK } from './target.js'

// The set: a hall of concrete, a wet floor, and a 4:3 wall of light at its end.
// Everything is lit by formulas in the shaders, because that wall and the lamp
// strips are the only lights there are.

export const FIGURE_Z = -30
export const HEAD = { y: 1.735, width: 0.24 }
const ROWS = 16

const COMMON = /* glsl */ `
precision highp float;
uniform vec3 uEye;
uniform float uPortal, uLamps, uTime;
const vec3 GOLD = vec3(1.0, 0.47, 0.035);
const vec3 COLD = vec3(0.42, 0.62, 0.8);

float hash(vec2 p){ p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p){
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1,0)), f.x), mix(hash(i + vec2(0,1)), hash(i + vec2(1,1)), f.x), f.y);
}
float fbm(vec2 p){ float s = 0., a = .5; for (int i = 0; i < 4; i++) { s += a * noise(p); p = p * 2.03 + 17.; a *= .5; } return s; }

float lampOn(float z){
  float row = (60. - z) / 10.;
  float on = smoothstep(row, row + .12, uLamps);
  return on * (1. - .5 * step(row, uLamps) * step(uLamps, row + .5) * step(.5, fract(uTime * 17.)));
}

vec3 light(vec3 p, vec3 n){
  vec3 c = vec3(clamp(p.x, -13., 13.), clamp(p.y, 2., 22.), -70.) - p;
  float d2 = dot(c, c);
  vec3 l = c / sqrt(d2);
  vec3 sum = GOLD * uPortal * (max(dot(n, l), 0.) * .92 + .08) * 1300. / (d2 + 420.);
  float zi = floor(p.z / 10. + .5) * 10.;
  for (int r = -1; r <= 1; r++) {
    float z = zi + float(r) * 10.;
    float on = lampOn(z);
    if (on < .01 || z > 65. || z < -65.) continue;
    for (int s = 0; s < 2; s++) {
      vec3 q = vec3(s == 0 ? -16.4 : 16.4, clamp(p.y, .5, 15.), z) - p;
      float q2 = dot(q, q);
      sum += COLD * on * (max(dot(n, q / sqrt(q2)), 0.) + .06) * 3.2 / (q2 * .16 + 1.2);
    }
  }
  return sum;
}

vec3 haze(vec3 c, vec3 p){
  vec3 v = p - uEye;
  float d = length(v); v /= d;
  float f = 1. - exp(-d * .0075);
  vec3 to = normalize(vec3(0., 9., -70.) - uEye);
  float g = max(dot(v, to), 0.);
  vec3 air = vec3(.0035, .0045, .006)
    + GOLD * uPortal * (.01 + .05 * pow(g, 10.) + .1 * pow(g, 60.))
    + COLD * .016 * clamp(uLamps / 13., 0., 1.);
  return mix(c, air, f);
}
`

const VERT = /* glsl */ `
varying vec3 vP, vN, vO;
void main(){
  vec4 p = vec4(position, 1.);
  vec3 n = normal;
  #ifdef USE_INSTANCING
    p = instanceMatrix * p;
    n = mat3(instanceMatrix) * n;
  #endif
  vO = position;
  p = modelMatrix * p;
  vP = p.xyz;
  vN = mat3(modelMatrix) * n;
  gl_Position = projectionMatrix * viewMatrix * p;
}`

const CONCRETE = /* glsl */ `
${MARK}
varying vec3 vP, vN, vO;
uniform float uStrip, uDash;
void main(){
  vec3 n = normalize(vN), a = abs(n);
  vec2 uv = a.x > a.y && a.x > a.z ? vP.zy : (a.y > a.z ? vP.xz : vP.xy);
  float stain = fbm(uv * vec2(.5, .16)) * .7 + fbm(uv * 3.) * .3;
  vec2 cell = abs(fract(uv / vec2(4., 3.) + .5) - .5) * vec2(4., 3.);
  float joint = smoothstep(.0, .05, min(cell.x, cell.y));
  float holes = smoothstep(.05, .08, length(cell - vec2(1.1, .8)));
  vec3 col = vec3(.3, .29, .28) * (.45 + stain) * (.45 + .55 * joint) * (.5 + .5 * holes);
  vec2 chip = mark(vP, .16, .55);
  col *= light(vP, n) * (1. - .85 * chip.x);
  col += GOLD * chip.y * 1.6;
  // The lamp is a slit in the side of each column that faces the hall.
  float slit = uStrip * step(.5, -n.x * sign(vP.x)) * step(abs(vP.z - floor(vP.z / 10. + .5) * 10.), .09)
    * step(.6, vP.y) * step(vP.y, 15.)
    // Short dashes smear into lines when the camera races, a whole slit into a sheet.
    * mix(1., 4. * step(.94, fract(vP.y / 3.)), uDash);
  col += slit * COLD * 9. * lampOn(vP.z);
  gl_FragColor = vec4(haze(col, vP), 1.);
}`

const FLOOR = /* glsl */ `
varying vec3 vP, vN, vO;
uniform sampler2D uMirror;
uniform vec2 uSize;
void main(){
  float d = length(vP - uEye);
  float puddle = smoothstep(.36, .6, fbm(vP.xz * vec2(.16, .1) + 3.));
  float near = exp(-d * .03);
  vec2 rip = vec2(noise(vP.xz * 5. + uTime * .3), noise(vP.xz * 5. - uTime * .25 + 9.)) - .5;
  vec2 grit = vec2(noise(vP.xz * 23.), noise(vP.xz * 23. + 40.)) - .5;
  vec2 bend = mix(grit * .02, rip * .006, puddle) * (.25 + near);
  vec2 uv = gl_FragCoord.xy / uSize;
  float rough = mix(.075, .012, puddle);
  vec3 r = vec3(0.); float w = 0.;
  for (int i = 0; i < 9; i++) {
    float o = (float(i) + hash(gl_FragCoord.xy + float(i)) - 4.5) / 4.5;
    float k = 1. - .75 * abs(o);
    vec4 m = texture2D(uMirror, uv + bend + vec2(o * rough * .12, o * rough));
    // Above its horizon the mirror is empty, and that must not darken the edge.
    k *= m.a; r += min(m.rgb, vec3(6.)) * k; w += k;
  }
  r /= max(w, .001);
  vec3 v = normalize(uEye - vP);
  float fres = .1 + .9 * pow(1. - max(v.y, 0.), 4.);
  vec2 cell = abs(fract(vP.xz / 5. + .5) - .5) * 5.;
  float joint = smoothstep(.0, .06, min(cell.x, cell.y));
  vec3 col = vec3(.1) * (.4 + fbm(vP.xz * 1.4)) * joint * light(vP, vec3(0., 1., 0.));
  // The figure stands in the light and throws a long shadow.
  float s = vP.z - (${FIGURE_Z.toFixed(1)});
  float shade = s > 0. ? exp(-pow(abs(vP.x) / (.3 + s * .035), 2.)) * exp(-s * .05) * uPortal : 0.;
  col = mix(col, vec3(0.), shade * .85);
  col += r * fres * mix(.42, .95, puddle) * (.5 + .5 * joint) * (1. - shade * .45);
  gl_FragColor = vec4(haze(col, vP), 1.);
}`

const PORTAL = /* glsl */ `
${MARK}
varying vec3 vP, vN, vO;
void main(){
  vec2 q = vO.xy / vec2(16., 12.);
  float edge = smoothstep(1., .93, abs(q.x)) * smoothstep(1., .93, abs(q.y));
  float sweep = .93 + .07 * sin(vO.y * 1.4 - uTime * 1.7);
  vec3 col = GOLD * (1.0 + .75 * exp(-dot(q, q) * 1.6)) * (.55 + .45 * edge) * sweep * uPortal;
  // It is a screen, so a shot leaves dead pixels.
  vec2 chip = mark(vP, .2, .7);
  col = mix(col, vec3(.004), chip.x) + vec3(1.4, .5, .2) * chip.y * (1. - chip.x);
  gl_FragColor = vec4(col + vec3(.002), 1.);
}`

const FIGURE_VERT = /* glsl */ `
attribute vec3 aKind;
varying vec3 vP, vN, vO, vKind;
void main(){
  vec4 p = modelMatrix * vec4(position, 1.);
  vO = position; vKind = aKind; vP = p.xyz;
  vN = mat3(modelMatrix) * normal;
  gl_Position = projectionMatrix * viewMatrix * p;
}`

// vKind: what it is made of, how open the spot is, and how much of the wall of light it sees.
const FIGURE = /* glsl */ `
${HOLES}
varying vec3 vP, vN, vO, vKind;
uniform float uVisor;
void main(){
  float edge = torn(vO);
  int kind = int(vKind.x + .5);
  float open = vKind.y, seen = vKind.z;
  vec3 n = normalize(vN), v = normalize(uEye - vP);
  vec3 base = vec3(.105, .1, .085); float rough = .85, shine = .025;
  if (kind == 1) { base = vec3(.15, .13, .09); rough = .7; shine = .035; }
  if (kind == 2) { base = vec3(.085, .082, .072); rough = .42; shine = .05; }
  if (kind == 3) { base = vec3(.032); rough = .5; shine = .045; }
  if (kind == 4) { base = vec3(.03, .031, .034); rough = .28; shine = .2; }
  if (kind == 5) { base = vec3(.008); rough = .06; shine = .08; }
  if (kind < 3) {
    // Weave, wear and dust. Too small to see from far, so it fades out there.
    float close = smoothstep(14., 3., length(vP - uEye));
    base *= .72 + .56 * fbm(vO.xy * 9. + vO.z * 7.);
    n = normalize(n + close * .16 * (vec3(noise(vO.xy * 420.), noise(vO.yz * 420.), noise(vO.zx * 420.)) - .5));
  }
  float nv = max(dot(n, v), 0.);

  // The wall behind: some light wraps around, and at a slant everything mirrors it.
  vec3 wall = GOLD * uPortal * 1.5;
  vec3 l = normalize(vec3(clamp(vP.x, -13., 13.), 9., -70.) - vP);
  vec3 col = base * wall * max(dot(n, l) + .12, 0.) * 1.5 * seen;
  vec3 r = reflect(-v, n);
  float far = (-70. - vP.z) / min(r.z, -.02);
  vec2 hit = abs(vP.xy + r.xy * far - vec2(0., 12.)) - vec2(16., 12.);
  float blur = 3. + 46. * rough * rough;
  float lit = smoothstep(blur, -blur, max(hit.x, hit.y)) * smoothstep(0., .25, -r.z);
  float fresnel = shine + (1. - shine) * pow(1. - nv, 5.) * (1. - .72 * rough);
  col += wall * lit * fresnel * seen * 1.5;

  // From the front only what the hall gives back: cool from above, gold from the wet floor.
  vec3 key = normalize(vec3(-.55, .62, .56));
  vec3 fill = COLD * (.5 * pow(max(dot(n, key), 0.), 1.4) + .035) + GOLD * uPortal * (.1 * max(.35 - n.y, 0.) + .05 * abs(n.x));
  col += base * fill * open * open * 1.3;
  float gloss = pow(max(dot(n, normalize(key + v)), 0.), mix(180., 9., rough));
  col += COLD * gloss * mix(.3, .012, rough) * open * step(1.5, vKind.x);

  if (kind == 5) {
    vec2 g = vec2(vO.x / .066, (vO.y - 1.6735) / .022);
    // The mesh is rough along the rim of the glass, so the light stops before it.
    float glow = exp(-g.y * g.y * 5.) * smoothstep(.98, .5, abs(g.x));
    float glass = smoothstep(.95, .8, abs(g.y)) * smoothstep(1., .95, abs(g.x));
    col += (vec3(5.4, .42, .13) * glow + vec3(.4, .016, .006)) * glass * uVisor;
  }
  col += vec3(1.5, .5, .06) * edge;
  gl_FragColor = vec4(mix(col, haze(col, vP), .1), 1.);
}`

const DUST_VERT = /* glsl */ `
attribute float aSeed;
uniform float uTime, uPx;
uniform vec3 uEye;
varying float vA;
void main(){
  vec3 p = position;
  p.x += sin(uTime * .13 + aSeed * 40.) * 1.2;
  p.y = mod(p.y + uTime * (.08 + aSeed * .12), 22.);
  // Dust goes along with the camera, so there is always some close to it.
  p.z = uEye.z - mod(uEye.z - p.z, 60.);
  vec4 q = viewMatrix * vec4(p, 1.);
  gl_Position = projectionMatrix * q;
  float d = -q.z;
  gl_PointSize = clamp(uPx * (.02 + .05 * aSeed * aSeed) / d, 1., uPx * .012);
  vA = smoothstep(.4, 3., d) * smoothstep(60., 20., d) * (.25 + aSeed) * (.6 + .4 * sin(uTime * (1. + aSeed * 2.) + aSeed * 90.));
}`

const DUST_FRAG = /* glsl */ `
varying float vA;
void main(){
  float a = smoothstep(.5, .1, length(gl_PointCoord - .5));
  gl_FragColor = vec4((GOLD * uPortal * .5 + COLD * .05 * clamp(uLamps / 13., 0., 1.)) * a * vA, 1.);
}`

export function createWorld() {
  const scene = new THREE.Scene()
  const shared = {
    uEye: { value: new THREE.Vector3() },
    uPortal: { value: 0 },
    uLamps: { value: 0 },
    uTime: { value: 0 },
  }
  const shader = (fragment, more = {}, vertexShader = VERT) =>
    new THREE.ShaderMaterial({
      vertexShader,
      fragmentShader: COMMON + fragment,
      uniforms: { ...shared, ...more },
      // The mirror image in the floor turns every triangle around.
      side: THREE.DoubleSide,
    })

  const uDash = { value: 0 }
  // Filled in by what the shots do.
  const uMarks = { value: [] }, uNow = { value: 0 }, uHits = { value: [] }
  const concrete = shader(CONCRETE, { uStrip: { value: 1 }, uDash, uMarks, uNow })
  const plain = shader(CONCRETE, { uStrip: { value: 0 }, uDash, uMarks, uNow })
  const place = new THREE.Matrix4()

  const columns = new THREE.InstancedMesh(new THREE.BoxGeometry(3.4, 44, 3.4), concrete, 26)
  const beams = new THREE.InstancedMesh(new THREE.BoxGeometry(52, 3, 3), plain, 13)
  for (let i = 0; i < 13; i++) {
    const z = 60 - i * 10
    columns.setMatrixAt(i * 2, place.makeTranslation(-18.4, 22, z))
    columns.setMatrixAt(i * 2 + 1, place.makeTranslation(18.4, 22, z))
    beams.setMatrixAt(i, place.makeTranslation(0, 31, z))
  }
  const wallGeometry = new THREE.BoxGeometry(2, 50, 170)
  const walls = [-27, 27].map((x) => {
    const wall = new THREE.Mesh(wallGeometry, plain)
    wall.position.set(x, 25, 5)
    return wall
  })
  const back = new THREE.Mesh(new THREE.BoxGeometry(60, 50, 2), plain)
  back.position.set(0, 25, -71.4)
  const roof = new THREE.Mesh(new THREE.BoxGeometry(60, 2, 170), plain)
  roof.position.set(0, 41, 5)

  const portal = new THREE.Mesh(new THREE.PlaneGeometry(32, 24), shader(PORTAL, { uMarks, uNow }))
  portal.position.set(0, 12, -70)

  // The X from the app's icon, with both arms reaching from edge to edge.
  const outline = (points) => {
    const s = new THREE.Shape()
    points.forEach(([x, y], i) => s[i ? 'lineTo' : 'moveTo']((x / 512 - 0.5) * 32, (1 - (y - 96) / 320) * 21))
    return s
  }
  const xGeometry = new THREE.ExtrudeGeometry(
    [
      outline([[0, 96], [168, 96], [512, 416], [344, 416]]),
      outline([[344, 96], [512, 96], [168, 416], [0, 416]]),
    ],
    { depth: 3, bevelEnabled: true, bevelSize: 0.12, bevelThickness: 0.12, bevelSegments: 1 },
  )
  const letter = new THREE.Mesh(xGeometry, plain)
  letter.position.z = -66

  const visor = { value: 0 }
  const figure = new THREE.Mesh(new THREE.BufferGeometry(), shader(FIGURE, { uVisor: visor, uHits }, FIGURE_VERT))
  figure.position.z = FIGURE_Z
  figure.visible = false
  const ready = loadFigure().then((geometry) => {
    figure.geometry = geometry
    target.build(geometry)
  })

  const N = 2200
  const spots = new Float32Array(N * 3), seeds = new Float32Array(N)
  for (let i = 0; i < N; i++) {
    spots.set([(Math.random() - 0.5) * 30, Math.random() * 22, Math.random() * 60], i * 3)
    seeds[i] = Math.random()
  }
  const dustGeometry = new THREE.BufferGeometry()
  dustGeometry.setAttribute('position', new THREE.BufferAttribute(spots, 3))
  dustGeometry.setAttribute('aSeed', new THREE.BufferAttribute(seeds, 1))
  const uPx = { value: 900 }
  const dustMaterial = shader(DUST_FRAG, { uPx }, DUST_VERT)
  Object.assign(dustMaterial, { transparent: true, depthWrite: false, blending: THREE.AdditiveBlending })
  const dust = new THREE.Points(dustGeometry, dustMaterial)
  dust.frustumCulled = false

  const mirror = { value: null }
  const size = { value: new THREE.Vector2(1, 1) }
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(60, 170), shader(FLOOR, { uMirror: mirror, uSize: size }))
  floor.rotation.x = -Math.PI / 2
  floor.position.z = 5

  const target = createTarget({ shader, figure, hall: [columns, beams, ...walls, back, roof, portal, letter, floor], uPx, head: HEAD })
  uMarks.value = target.marks.value
  uHits.value = target.holes.value
  let state = target.update(0)

  scene.add(...target.objects, columns, beams, ...walls, back, roof, portal, letter, figure, dust, floor)

  return {
    /** Moves what the shots did on to this second. Returns the recoil. */
    advance(seconds, calmly) {
      state = target.update(seconds, calmly)
      uNow.value = seconds
      return state.recoil
    },
    scene, ready, target, floor, dust, mirror, size, uPx,
    set(shot, time, eye) {
      shared.uEye.value.copy(eye)
      shared.uPortal.value = shot.portal * state.light
      shared.uLamps.value = shot.lamps * ROWS
      shared.uTime.value = time
      visor.value = shot.visor * state.visor
      uDash.value = shot.dash
      letter.visible = shot.x > 0.001
      letter.scale.set(Math.max(shot.x, 0.001), 1, 1)
      letter.position.y = shot.lift
      figure.rotation.set(state.lean.x, shot.turn + state.lean.y, 0)
      figure.scale.y = 1 + Math.sin(time * 1.6) * 0.0025
    },
  }
}
