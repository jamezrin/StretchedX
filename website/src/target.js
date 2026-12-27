import * as THREE from 'three'

// What a click does. It is a shot: it chips the hall, or it tears a hole into the
// figure, and once that has had enough it bursts into cubes. They
// bounce, spell a word, and then put the figure back together.

const HITS = 8, MARKS = 10, SPARKS = 8, EACH = 30
const WORDS = ['GG', 'EZ', 'GG', 'WP', 'ACE']
const FONT = {
  A: '01110 10001 10001 11111 10001 10001 10001', C: '01111 10000 10000 10000 10000 10000 01111',
  E: '11111 10000 10000 11110 10000 10000 11111', G: '01111 10000 10000 10111 10001 10001 01110',
  P: '11110 10001 10001 11110 10000 10000 10000', W: '10001 10001 10001 10101 10101 11011 10001',
  Z: '11111 00001 00010 00100 01000 10000 11111',
}
const CELL = 0.045 // of the cubes
const GATHER = 1.5, READ = 2.5, RETURN = 4.6, WHOLE = 5.6 // seconds after the last hit

/** For the hall's own shaders: the marks that missed shots leave. */
export const MARK = /* glsl */ `
uniform vec4 uMarks[${MARKS}];
uniform float uNow;
// How deep a chip is here, and how hot its edge still is.
vec2 mark(vec3 p, float grid, float size){
  vec2 m = vec2(0.);
  for (int i = 0; i < ${MARKS}; i++) {
    float age = uNow - uMarks[i].w;
    if (age > 14.) continue;
    vec3 c = (floor(p / grid) + .5) * grid;
    float d = length(c - uMarks[i].xyz), r = size * (.55 + .7 * hash(c.xy * 3.1 + c.z)) * smoothstep(14., 11., age);
    m.x = max(m.x, step(d, r));
    m.y = max(m.y, smoothstep(r + grid * 2.5, r, d) * exp(-age * 1.6));
  }
  return m;
}
`

/** For the figure's shader: holes the size of pixels, with the light coming through. */
export const HOLES = /* glsl */ `
uniform vec4 uHits[${HITS}];
float torn(vec3 p){
  float edge = 0.;
  vec3 c = (floor(p / .024) + .5) * .024;
  for (int i = 0; i < ${HITS}; i++) {
    if (uHits[i].w <= 0.) continue;
    float d = length(c - uHits[i].xyz), r = uHits[i].w * (.6 + .65 * hash(c.xy * 41. + c.z * 17.));
    if (d < r) discard;
    edge = max(edge, smoothstep(r + .028, r, d));
  }
  return edge;
}
`

const CUBE_VERT = /* glsl */ `
attribute vec3 aHome, aWord, aSeed;
attribute float aRed;
uniform float uAge, uScale;
uniform vec3 uFrom, uAt;
varying vec3 vP, vN;
varying float vWord, vRed;
mat3 turn(vec3 a){
  vec3 s = sin(a), c = cos(a);
  return mat3(c.y * c.z, c.y * s.z, -s.y, s.x * s.y * c.z - c.x * s.z, s.x * s.y * s.z + c.x * c.z, s.x * c.y,
    c.x * s.y * c.z + s.x * s.z, c.x * s.y * s.z - s.x * c.z, c.x * c.y);
}
void main(){
  // Thrown away from the last hit, then down, one bounce, and still.
  vec3 away = aHome - uFrom;
  vec3 v = normalize(away + vec3(0., .02, -.05)) * (1.1 + 2.6 * aSeed.x) / (.55 + length(away)) + vec3((aSeed.y - .5) * 1.6, 1.2 + 2.4 * aSeed.z, (aSeed.x - .5) * 2.);
  float land = (v.y + sqrt(v.y * v.y + 19.6 * max(aHome.y - .022, 0.))) / 9.8;
  float t = min(uAge, land), after = max(uAge - land, 0.);
  vec3 p = aHome + vec3(v.x, 0., v.z) * (t + .35 * (1. - exp(-after * 4.)));
  p.y = max(aHome.y + v.y * t - 4.9 * t * t, .022);
  float up = .32 * (9.8 * land - v.y);
  p.y += max(0., up * after - 4.9 * after * after);
  float spin = t + .3 * (1. - exp(-after * 4.));

  float word = smoothstep(0., 1., (uAge - ${GATHER.toFixed(1)} - aSeed.y * .35) / .65);
  float back = smoothstep(0., 1., (uAge - ${RETURN.toFixed(1)} - aSeed.z * .3) / .6);
  vec3 there = uAt + aWord * uScale;
  there.y += sin(uAge * 2. + aWord.x * 2.) * .02 * uScale;
  p = mix(p, there, word) + vec3(sin(aSeed.x * 40.), 0., cos(aSeed.x * 40.)) * .5 * word * (1. - word);
  p = mix(p, aHome, back);
  float loose = (1. - word) * (1. - back);
  mat3 r = turn((aSeed - .5) * 16. * spin * loose);
  float size = mix(1., mix(uScale, 1., back), word);
  vWord = word * (1. - back); vRed = aRed;
  vN = r * normal;
  vec4 q = modelMatrix * vec4(p + r * position * size, 1.);
  vP = q.xyz;
  gl_Position = projectionMatrix * viewMatrix * q;
}`

const CUBE = /* glsl */ `
varying vec3 vP, vN;
varying float vWord, vRed;
uniform float uLit;
void main(){
  vec3 n = normalize(vN), v = normalize(uEye - vP);
  vec3 col = vec3(.085, .08, .068) * (light(vP, n) + COLD * .5 * max(dot(n, normalize(vec3(-.55, .62, .56))), 0.));
  col += GOLD * uPortal * pow(1. - max(dot(n, v), 0.), 4.) * .35;
  col += vec3(5., .4, .13) * vRed * (1. - vWord) * .7;
  vec3 bright = vec3(1., .62, .16) * (.4 + 1.15 * max(n.z, 0.));
  col = mix(col, mix(vec3(.02, .012, .006) + .03 * max(n.z, 0.), bright, uLit), vWord);
  gl_FragColor = vec4(mix(col, haze(col, vP), .1), 1.);
}`

const SPARK_VERT = /* glsl */ `
attribute float aSlot;
attribute vec3 aSeed;
uniform vec4 uSparks[${SPARKS}];
uniform vec3 uFacing[${SPARKS}];
uniform float uNow, uPx;
uniform vec3 uEye;
varying float vHeat;
void main(){
  int s = int(aSlot + .5);
  float age = uNow - uSparks[s].w, life = .25 + aSeed.x * .7;
  vec3 v = uFacing[s] * (1. + 5. * aSeed.y) + (aSeed.zxy - .5) * 5.;
  // Seen from far they would vanish, so they grow with the distance.
  float d = length(uSparks[s].xyz - uEye), big = clamp(d / 14., .25, 3.);
  vec3 p = uSparks[s].xyz + (v * age * .55 - vec3(0., 4.9 * age * age, 0.)) * big;
  p.y = abs(p.y);
  vHeat = age < 0. || age > life ? 0. : 1. - age / life;
  vec4 q = viewMatrix * vec4(p, 1.);
  gl_Position = vHeat > 0. ? projectionMatrix * q : vec4(2., 2., 2., 1.);
  // The first one is the flash of the impact.
  float size = aSeed.x > .985 ? .5 * vHeat : .035 + .035 * aSeed.z;
  gl_PointSize = clamp(uPx * size * big / -q.z, 1.5, uPx * .12);
}`

const SPARK = /* glsl */ `
varying float vHeat;
void main(){
  float a = smoothstep(.5, .0, length(gl_PointCoord - .5));
  gl_FragColor = vec4(mix(vec3(1.6, .35, .04), vec3(5., 3.4, 1.6), vHeat) * a * vHeat, 1.);
}`

export function createTarget({ shader, figure, hall, uPx, head }) {
  const v4 = (n, w) => Array.from({ length: n }, () => new THREE.Vector4(0, 0, 0, w))
  const now = { value: 0 }
  const holes = { value: v4(HITS, 0) }, marks = { value: v4(MARKS, -99) }
  const sparkAt = { value: v4(SPARKS, -99) }, facing = { value: Array.from({ length: SPARKS }, () => new THREE.Vector3()) }

  const seeds = new Float32Array(SPARKS * EACH * 3).map(() => Math.random())
  const slots = new Float32Array(SPARKS * EACH).map((_, i) => Math.floor(i / EACH))
  for (let i = 0; i < SPARKS; i++) seeds[i * EACH * 3] = 0.99
  const sparkGeometry = new THREE.BufferGeometry()
  sparkGeometry.setAttribute('position', new THREE.BufferAttribute(new Float32Array(seeds.length), 3))
  sparkGeometry.setAttribute('aSeed', new THREE.BufferAttribute(seeds.map((v, i) => (i % (EACH * 3) === 0 ? v : v * 0.98)), 3))
  sparkGeometry.setAttribute('aSlot', new THREE.BufferAttribute(slots, 1))
  const sparkMaterial = shader(SPARK, { uSparks: sparkAt, uFacing: facing, uNow: now, uPx }, SPARK_VERT)
  Object.assign(sparkMaterial, { transparent: true, depthWrite: false, blending: THREE.AdditiveBlending })
  const sparks = new THREE.Points(sparkGeometry, sparkMaterial)
  sparks.frustumCulled = false

  const age = { value: 0 }, scale = { value: 1 }, lit = { value: 1 }
  const from = { value: new THREE.Vector3() }, spot = { value: new THREE.Vector3() }
  const cubes = new THREE.Mesh(new THREE.BufferGeometry(), shader(CUBE, { uAge: age, uScale: scale, uFrom: from, uAt: spot, uLit: lit }, CUBE_VERT))
  cubes.frustumCulled = false
  cubes.visible = false
  cubes.position.copy(figure.position)

  let count = 0, wordAt = null
  /** One cube for every cell the figure's surface goes through. */
  function build(geometry) {
    const p = geometry.attributes.position.array, kind = geometry.attributes.aKind.array, cells = new Map()
    for (let i = 0; i < p.length; i += 3) {
      const c = [p[i], p[i + 1], p[i + 2]].map((v) => Math.floor(v / CELL))
      const key = c.join()
      if (!cells.has(key)) cells.set(key, [...c, 0])
      if (kind[i] > 4.5) cells.get(key)[3] = 1
    }
    const all = [...cells.values()]
    count = all.length
    const box = new THREE.BoxGeometry(CELL * 0.9, CELL * 0.9, CELL * 0.9)
    const g = new THREE.InstancedBufferGeometry()
    g.index = box.index
    g.attributes.position = box.attributes.position
    g.attributes.normal = box.attributes.normal
    g.instanceCount = count
    const put = (name, values, size) => g.setAttribute(name, new THREE.InstancedBufferAttribute(new Float32Array(values), size))
    put('aHome', all.flatMap((c) => c.slice(0, 3).map((v) => (v + 0.5) * CELL)), 3)
    put('aSeed', all.flatMap(() => [Math.random(), Math.random(), Math.random()]), 3)
    put('aRed', all.map((c) => c[3]), 1)
    put('aWord', new Array(count * 3).fill(0), 3)
    wordAt = g.attributes.aWord
    cubes.geometry = g
  }

  function spell(word) {
    const dots = []
    ;[...word].forEach((letter, l) => FONT[letter].split(' ').forEach((row, y) => [...row].forEach((on, x) => {
      if (on === '1') dots.push([l * 6 + x - (word.length * 6 - 2) / 2, 3 - y])
    })))
    // Three by three cubes for each dot, and as many layers as there are cubes for.
    for (let i = 0; i < count; i++) {
      const [x, y] = dots[i % dots.length], n = Math.floor(i / dots.length)
      wordAt.setXYZ(i, (x * 3 + (n % 3) - 1) * CELL, (y * 3 + (Math.floor(n / 3) % 3) - 1) * CELL, (1 - Math.floor(n / 9)) * CELL)
    }
    wordAt.needsUpdate = true
  }

  const ray = new THREE.Raycaster()
  const spin = new THREE.Vector3()
  let health = 100, kills = 0, diedAt = -99, hitAt = -99, kick = -99, mark = 0, spark = 0, hole = 0, side = 1, lastHit = -99
  const dead = () => now.value - diedAt < WHOLE

  function heal() {
    health = 100
    hole = 0
    for (const h of holes.value) h.w = 0
  }

  return {
    objects: [sparks, cubes],
    holes, marks, now,
    build,
    get health() { return health },
    get dead() { return dead() },
    /** Seconds since the last hit, for the bar above the head. */
    get calm() { return now.value - lastHit },
    reset() {
      heal()
      diedAt = -99
      for (const m of marks.value) m.w = -99
    },
    /**
     * A shot at a point of the picture, -1 to 1 both ways. `loose` is how far beside
     * the figure still counts. Returns 'miss', 'hit', 'head' or 'dead'.
     */
    shoot(camera, x, y, { loose = [0, 0], mercy = false, close = false } = {}) {
      kick = now.value
      const aim = (dx, dy, things) => {
        ray.setFromCamera({ x: x + dx * loose[0], y: y + dy * loose[1] }, camera)
        return ray.intersectObjects(things, false)[0]
      }
      const alive = figure.visible && !dead()
      let hit = null
      if (alive) for (const [dx, dy] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7], [-0.7, -0.7]])
        if ((hit = aim(dx, dy, [figure]))) break
      const solid = hit || aim(0, 0, hall)
      if (solid) {
        const n = facing.value[spark]
        n.copy(ray.ray.direction).negate()
        if (!hit && solid.normal) {
          n.copy(solid.normal).transformDirection(solid.object.matrixWorld)
          if (n.dot(ray.ray.direction) > 0) n.negate()
        }
        sparkAt.value[spark].set(...solid.point.clone().addScaledVector(n, 0.05).toArray(), now.value)
        spark = (spark + 1) % SPARKS
      }
      if (!hit) {
        if (solid) {
          marks.value[mark].set(...solid.point.toArray(), now.value)
          mark = (mark + 1) % MARKS
        }
        return 'miss'
      }

      const local = figure.worldToLocal(hit.point.clone())
      const face = local.y > head.y - 0.19
      holes.value[hole++ % HITS].set(local.x, local.y, local.z, face ? 0.05 : 0.075)
      health -= face ? 45 : 20
      if (mercy) health = Math.max(health, 10)
      hitAt = lastHit = now.value
      side = local.x > 0 ? 1 : -1
      if (health > 0) return face ? 'head' : 'hit'

      health = 0
      diedAt = now.value
      from.value.copy(local)
      from.value.z += 0.1
      spell(WORDS[kills++ % WORDS.length])
      // Close up the word has to fit where the head was, dark on the light.
      scale.value = close ? 0.42 : camera.aspect < 0.8 ? 1.15 : 1.5
      lit.value = close ? 0 : 1
      spot.value.set(0, close ? head.y - 0.1 : 3.1, 0)
      return 'dead'
    },
    update(seconds, calmly) {
      now.value = seconds
      const since = seconds - hitAt, gone = seconds - diedAt
      if (health === 0 && gone >= WHOLE) heal()
      const away = health === 0
      figure.visible = count > 0 && !away
      cubes.visible = away
      age.value = gone
      // Hit from the front it rocks back, and finds its feet again.
      const rock = calmly ? 0 : Math.exp(-since * 6) * Math.sin(Math.min(since * 22, 40))
      spin.set(-0.07 * rock, 0.09 * rock * side, 0)
      const recoil = calmly ? 0 : Math.exp(-(seconds - kick) * 11)
      return {
        lean: spin, recoil,
        // The light jumps with the last hit, and once more when the figure is whole.
        light: 1 + 1.1 * Math.exp(-gone * 3.5) + (gone > WHOLE ? 0.7 * Math.exp(-(gone - WHOLE) * 4) : 0),
        // A figure that is nearly done flickers.
        visor: health > 45 || Math.sin(seconds * 47) * Math.sin(seconds * 19) > -0.2 ? 1 : 0.15,
      }
    },
  }
}
