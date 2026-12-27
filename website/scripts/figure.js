// Makes src/figure.bin, the person at the end of the hall: `npm run figure`.
// There is no model file. The body is a sum of simple volumes, sampled on a fine
// grid, turned into a mesh and thinned out. That takes seconds, so it is done
// here once and not in the browser of every visitor.

import { writeFileSync } from 'node:fs'
import { MeshoptEncoder, MeshoptSimplifier } from 'meshoptimizer'

const { min, max, abs, hypot, sqrt, floor, sin, cos, exp, sign } = Math
const CLOTH = 0, NYLON = 1, SHELL = 2, RUBBER = 3, METAL = 4, LENS = 5

// ---- Volumes. Each returns the distance to its surface, below zero inside. ----

const smin = (a, b, k) => {
  const h = max(k - abs(a - b), 0) / k
  return min(a, b) - h * h * k * 0.25
}
const smax = (a, b, k) => -smin(-a, -b, k)
const clamp = (v, a, b) => max(a, min(b, v))
const near = (v, at, width) => exp(-(((v - at) / width) ** 2))

function limb(x, y, z, a, b, ra, rb) {
  const dx = b[0] - a[0], dy = b[1] - a[1], dz = b[2] - a[2]
  const px = x - a[0], py = y - a[1], pz = z - a[2]
  const t = clamp((px * dx + py * dy + pz * dz) / (dx * dx + dy * dy + dz * dz), 0, 1)
  return hypot(px - dx * t, py - dy * t, pz - dz * t) - (ra + (rb - ra) * t)
}
function egg(x, y, z, cx, cy, cz, rx, ry, rz) {
  const px = x - cx, py = y - cy, pz = z - cz
  const k0 = sqrt((px / rx) ** 2 + (py / ry) ** 2 + (pz / rz) ** 2)
  const k1 = sqrt((px / rx ** 2) ** 2 + (py / ry ** 2) ** 2 + (pz / rz ** 2) ** 2)
  return k1 < 1e-6 ? -min(rx, ry, rz) : (k0 * (k0 - 1)) / k1
}
function box(x, y, z, cx, cy, cz, hx, hy, hz, r) {
  const qx = abs(x - cx) - hx + r, qy = abs(y - cy) - hy + r, qz = abs(z - cz) - hz + r
  return hypot(max(qx, 0), max(qy, 0), max(qz, 0)) + min(max(qx, qy, qz), 0) - r
}

function hash(i, j, k) {
  let h = (i * 374761393 + j * 668265263 + k * 1274126177) | 0
  h = Math.imul(h ^ (h >>> 13), 1274126177)
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296
}
function noise(x, y, z) {
  const i = floor(x), j = floor(y), k = floor(z)
  let u = x - i, v = y - j, w = z - k
  u = u * u * (3 - 2 * u); v = v * v * (3 - 2 * v); w = w * w * (3 - 2 * w)
  const l = (a, b, t) => a + (b - a) * t
  return l(
    l(l(hash(i, j, k), hash(i + 1, j, k), u), l(hash(i, j + 1, k), hash(i + 1, j + 1, k), u), v),
    l(l(hash(i, j, k + 1), hash(i + 1, j, k + 1), u), l(hash(i, j + 1, k + 1), hash(i + 1, j + 1, k + 1), u), v), w)
}
/** Ridges as cloth makes them: long one way, sharp on top. */
const folds = (x, y, z) => {
  const a = 1 - abs(noise(x * 9 + 5, y * 24 + noise(x * 7, y * 7, z * 7) * 3, z * 9) * 2 - 1)
  const b = 1 - abs(noise(x * 20, y * 42 + x * 18, z * 20 + 9) * 2 - 1)
  return a * a * 0.72 + b * b * 0.28
}

// ---- The rifle has its own axes: along it, up from it, and out of its side. ----

const unit = (v) => v.map((c) => c / hypot(...v))
const BUTT = [-0.125, 1.375, 0.15]
const U = unit([0.5, -0.47, 0.25])
const V = unit([-U[0] * U[1], 1 - U[1] * U[1], -U[2] * U[1]])
const W = [U[1] * V[2] - U[2] * V[1], U[2] * V[0] - U[0] * V[2], U[0] * V[1] - U[1] * V[0]]
const held = (u, v, w) => BUTT.map((b, i) => b + U[i] * u + V[i] * v + W[i] * w)

const R = { shoulder: [-0.182, 1.435, -0.015], elbow: [-0.3, 1.19, 0.02], wrist: held(0.2, -0.105, 0.03) }
const L = { shoulder: [0.182, 1.435, 0.0], elbow: [0.262, 1.185, 0.1], wrist: held(0.45, -0.075, -0.01) }
const LEGS = [
  { side: 1, hip: [0.092, 0.92, 0.005], knee: [0.128, 0.5, 0.06], ankle: [0.15, 0.1, 0.03], turn: 0.3 },
  { side: -1, hip: [-0.092, 0.92, 0], knee: [-0.158, 0.5, 0.0], ankle: [-0.205, 0.1, -0.075], turn: -0.62 },
]

let best = 0, what = 0
const add = (d, material) => { if (d < best) { best = d; what = material } }

function body(x, y, z) {
  best = 1e9
  const m = abs(x)

  // ---- Clothes: one surface, with folds where joints bunch them up. ----
  let trunk = egg(x, y, z, 0, 0.955, -0.012, 0.166, 0.125, 0.122)
  trunk = smin(trunk, egg(x, y, z, 0, 1.12, 0, 0.143, 0.17, 0.104), 0.09)
  trunk = smin(trunk, egg(x, y, z, 0, 1.33, -0.005, 0.166, 0.165, 0.118), 0.09)
  trunk = smin(trunk, limb(m, y, z, [0.03, 1.525, -0.02], [0.16, 1.455, -0.015], 0.045, 0.048), 0.06)
  let d = trunk
  for (const leg of LEGS) {
    let l = limb(x, y, z, leg.hip, leg.knee, 0.094, 0.063)
    // Calf at the back, cloth hanging over the boot.
    l = smin(l, limb(x, y, z, leg.knee, leg.ankle, 0.06, 0.052), 0.03)
    const kx = leg.knee[0] * 0.6 + leg.ankle[0] * 0.4, kz = leg.knee[2] * 0.6 + leg.ankle[2] * 0.4
    l = smin(l, egg(x, y, z, kx, 0.355, kz - 0.026, 0.056, 0.115, 0.055), 0.05)
    const bx = leg.knee[0] * 0.33 + leg.ankle[0] * 0.67, bz = leg.knee[2] * 0.33 + leg.ankle[2] * 0.67
    l = smin(l, egg(x, y, z, bx, 0.245, bz, 0.065, 0.034, 0.068), 0.03)
    l = max(l, 0.215 - y)
    d = smin(d, l, 0.045)
    // Cargo pocket.
    const px = leg.hip[0] * 0.45 + leg.knee[0] * 0.55 + leg.side * 0.07
    d = smin(d, box(x, y, z, px, 0.69, leg.hip[2] * 0.45 + leg.knee[2] * 0.55 - 0.012, 0.022, 0.075, 0.055, 0.012), 0.012)
  }
  for (const arm of [R, L]) {
    let a = egg(x, y, z, arm.shoulder[0], arm.shoulder[1] - 0.012, arm.shoulder[2], 0.062, 0.072, 0.066)
    a = smin(a, limb(x, y, z, arm.shoulder, arm.elbow, 0.06, 0.054), 0.03)
    a = smin(a, limb(x, y, z, arm.elbow, arm.wrist, 0.056, 0.041), 0.016)
    // Pocket on the upper arm.
    const mid = arm.shoulder.map((c, i) => c * 0.58 + arm.elbow[i] * 0.42)
    a = smin(a, box(x, y, z, mid[0] + sign(mid[0]) * 0.047, mid[1], mid[2], 0.017, 0.048, 0.036, 0.008), 0.008)
    d = smin(d, a, 0.035)
  }
  if (d < 0.03) {
    let bunch = 0.35
    for (const leg of LEGS) bunch += (0.75 * near(y, 0.5, 0.09) + 1.0 * near(y, 0.25, 0.055)) * near(x, leg.knee[0], 0.12)
    bunch += 0.6 * near(y, 0.86, 0.07) + 1.2 * near(y, 1.075, 0.05)
    let sleeve = 0
    for (const arm of [R, L]) {
      const upper = limb(x, y, z, arm.shoulder, arm.elbow, 0.06, 0.054), lower = limb(x, y, z, arm.elbow, arm.wrist, 0.056, 0.041)
      sleeve = max(sleeve, 1 - clamp(min(upper, lower) / 0.03, 0, 1))
      bunch += 0.7 * exp(-((x - arm.elbow[0]) ** 2 + (y - arm.elbow[1]) ** 2 + (z - arm.elbow[2]) ** 2) / 0.007)
    }
    const f = folds(x, y, z), g = folds(y * 0.55 + 3, x * 0.95 + z * 0.4, z * 0.8)
    d -= ((f + (max(f, g) - f) * sleeve) - 0.42) * 0.0125 * min(bunch + sleeve * 0.6, 1.4)
  }
  add(d, CLOTH)

  // ---- Boots. ----
  for (const leg of LEGS) {
    const [ax, , az] = leg.ankle
    let b = limb(x, y, z, [ax, 0.24, az - 0.004], [ax, 0.09, az], 0.05, 0.045)
    const c = cos(leg.turn), s = sin(leg.turn)
    const fx = (x - ax) * c - (z - az) * s, fz = (x - ax) * s + (z - az) * c
    b = smin(b, limb(fx, y, fz, [0, 0.062, -0.028], [0, 0.05, 0.13], 0.042, 0.038), 0.05)
    b = smin(b, egg(fx, y, fz, 0, 0.045, 0.125, 0.045, 0.04, 0.062), 0.03)
    // Laces, and a sole that sticks out with a heel.
    b -= 0.0022 * max(0, sin(y * 260)) * near(fx, 0, 0.018) * (fz > 0.01 && y > 0.07 ? 1 : 0)
    b = max(b, 0.018 - y)
    const outline = hypot(fx, fz - clamp(fz, -0.026, 0.132)) - 0.049 + 0.007 * near(fz, 0.03, 0.035)
    let sole = smax(outline, abs(y - 0.013) - 0.014, 0.005)
    sole = max(sole, -box(fx, y, fz, 0, 0, 0.018, 0.1, 0.009, 0.026, 0.002))
    add(b, RUBBER)
    add(sole, RUBBER)
    // Knee pad, on a strap.
    const [kx, ky, kz] = leg.knee
    let pad = egg(x, y, z, kx, ky, kz + 0.034, 0.056, 0.078, 0.045)
    pad = max(pad, kz + 0.022 - z)
    pad = smax(pad, -(abs(y - ky + 0.012) - 0.003), 0.004) < 0 && z > kz + 0.074 ? pad + 0.002 : pad
    add(pad, SHELL)
    add(max(limb(x, y, z, leg.hip, leg.knee, 0.1, 0.0685), abs(y - ky - 0.055) - 0.009), NYLON)
  }

  // ---- Belt and what hangs on it. ----
  const hips = egg(x, y, z, 0, 0.99, -0.008, 0.169, 0.2, 0.126)
  add(smax(abs(hips) - 0.007, abs(y - 0.995) - 0.021, 0.006), NYLON)
  add(box(x, y, z, 0, 0.995, 0.124, 0.024, 0.017, 0.007, 0.004), METAL)
  add(box(x, y, z, 0.158, 0.965, 0.045, 0.026, 0.05, 0.036, 0.012), NYLON)
  add(box(x, y, z, 0.172, 0.955, -0.045, 0.03, 0.062, 0.042, 0.016), NYLON)
  // Holster, tied to the thigh.
  {
    const t = 0.13, hx = (x + 0.187) * cos(t) - (y - 0.83) * sin(t), hy = (x + 0.187) * sin(t) + (y - 0.83) * cos(t)
    add(box(hx, hy, z, 0, 0, 0.012, 0.018, 0.085, 0.034, 0.01), SHELL)
    add(box(hx, hy + z * 0.25, z, 0, 0.105, -0.008, 0.014, 0.034, 0.02, 0.007), METAL)
    add(box(hx, hy, z, 0.004, 0.13, 0.0, 0.008, 0.075, 0.022, 0.005), NYLON)
    add(max(limb(x, y, z, LEGS[1].hip, LEGS[1].knee, 0.099, 0.068), abs(y - 0.79) - 0.011), NYLON)
  }

  // ---- Plate carrier: curved plates, cummerbund, straps, pouches. ----
  const bend = x * x * 1.7
  let plate = box(x, y, z + bend, 0, 1.315, 0.128, 0.132, 0.152, 0.02, 0.014)
  // Cut corners at the top, where the arms need room.
  plate = smax(plate, (m - 0.088) * 0.72 + (y - 1.42) * 0.69, 0.012)
  add(plate, NYLON)
  let rear = box(x, y, z - bend, 0, 1.31, -0.13, 0.135, 0.16, 0.022, 0.014)
  rear = smax(rear, (m - 0.095) * 0.72 + (y - 1.42) * 0.69, 0.012)
  add(rear, NYLON)
  const chest = egg(x, y, z, 0, 1.22, -0.002, 0.171, 0.34, 0.13)
  add(smax(abs(chest) - 0.008, abs(y - 1.225) - 0.058, 0.008), NYLON)
  add(max(limb(m, y, z, [0.085, 1.47, 0.09], [0.088, 1.507, -0.01], 0.021, 0.024), 0.0), NYLON)
  add(limb(m, y, z, [0.085, 1.43, 0.118], [0.088, 1.5, 0.045], 0.018, 0.022), NYLON)
  add(limb(m, y, z, [0.088, 1.503, 0.04], [0.09, 1.47, -0.11], 0.023, 0.02), NYLON)
  // Webbing: rows of tape across the plate.
  if (abs(z + bend - 0.15) < 0.02 && m < 0.12)
    for (const row of [1.27, 1.308, 1.346, 1.384]) add(box(x, y, z + bend, 0, row, 0.147, 0.108, 0.0095, 0.0045, 0.002), NYLON)
  // Magazines in their pouches.
  for (const at of [-0.082, 0, 0.082]) {
    const zz = z + at * at * 1.7
    add(box(x, y, zz, at, 1.205, 0.165, 0.035, 0.06, 0.017, 0.008), NYLON)
    add(box(x, y, zz, at, 1.268, 0.164, 0.029, 0.02, 0.0105, 0.004), RUBBER)
    add(box(x, y, zz, at, 1.235, 0.184, 0.011, 0.042, 0.003, 0.002), NYLON)
  }
  // Radio, and a small pack on the back.
  add(box(x, y, z, 0.146, 1.36, -0.105, 0.024, 0.062, 0.022, 0.008), RUBBER)
  add(smin(box(x, y, z, 0, 1.32, -0.2, 0.112, 0.15, 0.052, 0.035), box(x, y, z, 0, 1.25, -0.255, 0.085, 0.07, 0.026, 0.02), 0.02), NYLON)

  // ---- Neck, mask and face. ----
  let neck = limb(x, y, z, [0, 1.47, -0.018], [0, 1.6, 0.0], 0.063, 0.057)
  neck = smin(neck, egg(x, y, z, 0, 1.505, -0.008, 0.085, 0.03, 0.08), 0.025)
  let face = egg(x, y, z, 0, 1.675, 0.004, 0.074, 0.105, 0.092)
  face = smin(face, egg(x, y, z, 0, 1.592, 0.042, 0.043, 0.036, 0.044), 0.055)
  face = smin(face, egg(x, y, z, 0, 1.634, 0.092, 0.015, 0.024, 0.02), 0.03)
  let mask = smin(neck, face, 0.03)
  if (mask < 0.02) mask -= (folds(x * 1.2, y * 1.25, z * 1.2) - 0.4) * 0.007 * near(y, 1.545, 0.05)
  add(mask, CLOTH)

  // ---- Helmet, cut high over the ears. ----
  const rim = 1.7 - clamp((-z - 0.01) * 0.62, 0, 0.055) + 0.008 * near(z, 0.03, 0.05) - 0.006 * near(z, 0.12, 0.03)
  const dome = egg(x, y, z, 0, 1.712, -0.006, 0.108, 0.114, 0.134)
  let hat = smax(dome, rim - y, 0.006)
  hat = smax(hat, -(dome + 0.016), 0.004)
  add(hat, SHELL)
  add(smax(abs(dome - 0.001) - 0.0035, abs(y - rim - 0.004) - 0.0035, 0.003), RUBBER)
  add(box(m, y, z + 0, 0.108, 1.731, -0.012, 0.006, 0.0095, 0.055, 0.003), RUBBER)
  add(box(x, y, z, 0, 1.752, 0.122, 0.019, 0.025, 0.009, 0.004), METAL)
  add(box(x, y, z, 0, 1.768, 0.133, 0.012, 0.011, 0.009, 0.003), METAL)
  add(box(x, y, z, 0, 1.795, -0.098, 0.034, 0.02, 0.012, 0.006), RUBBER)
  // Ear cups, a microphone, chin strap.
  add(smax(smin(box(m, y, z, 0.096, 1.662, -0.008, 0.017, 0.041, 0.031, 0.015), box(m, y, z, 0.113, 1.662, -0.008, 0.007, 0.028, 0.019, 0.006), 0.008), 0.07 - m, 0.004), RUBBER)
  add(limb(m, y, z, [0.105, 1.69, -0.01], [0.107, 1.735, -0.012], 0.006, 0.006), METAL)
  add(limb(x, y, z, [0.1, 1.638, 0.012], [0.066, 1.606, 0.088], 0.0045, 0.0045), RUBBER)
  add(egg(x, y, z, 0.055, 1.604, 0.098, 0.012, 0.009, 0.009), RUBBER)
  add(smax(abs(face) - 0.0045, abs(z * 0.93 + (y - 1.62) * 0.55 - 0.018) - 0.007, 0.003) + (y > 1.7 ? 1 : 0), NYLON)

  // ---- Goggles. ----
  const wrap = z + m * m * 4.6
  let frame = box(x, y, wrap, 0, 1.672, 0.092, 0.076, 0.031, 0.02, 0.016)
  frame = smax(frame, -limb(x, y, wrap, [0, 1.625, 0.09], [0, 1.64, 0.12], 0.012, 0.012), 0.012)
  add(frame, RUBBER)
  let glass = box(x, y, wrap, 0, 1.6735, 0.106, 0.067, 0.0225, 0.0105, 0.0095)
  glass = smax(glass, -limb(x, y, wrap, [0, 1.625, 0.09], [0, 1.643, 0.13], 0.014, 0.014), 0.01)
  add(glass, LENS)
  add(smax(abs(egg(x, y, z, 0, 1.675, 0.004, 0.081, 0.11, 0.098)) - 0.003, abs(y - 1.675) - 0.011, 0.003) + (z > 0.075 ? 1 : 0), NYLON)

  // ---- Rifle, held low across the body. ----
  const qx = x - BUTT[0], qy = y - BUTT[1], qz = z - BUTT[2]
  const u = qx * U[0] + qy * U[1] + qz * U[2]
  const v = qx * V[0] + qy * V[1] + qz * V[2]
  const w = qx * W[0] + qy * W[1] + qz * W[2]
  if (abs(v) < 0.24 && abs(w) < 0.14 && u > -0.08 && u < 0.98) {
    let stock = box(u, v, w, 0.075, -0.022, 0, 0.07, 0.044, 0.0155, 0.008)
    stock = smax(stock, -(v + 0.1 + u * -0.42) * 0.92, 0.01)
    add(stock, RUBBER)
    add(box(u, v, w, 0.003, -0.022, 0, 0.007, 0.055, 0.018, 0.006), RUBBER)
    add(limb(u, v, w, [0.1, 0, 0], [0.24, 0, 0], 0.0145, 0.0145), METAL)
    add(box(u, v, w, 0.315, 0.006, 0, 0.095, 0.024, 0.0145, 0.005), METAL)
    add(box(u, v, w, 0.31, -0.024, 0, 0.075, 0.017, 0.0125, 0.005), METAL)
    add(box(u, v, w, 0.32, 0.006, 0.015, 0.032, 0.008, 0.002, 0.001), RUBBER)
    // Grip, trigger guard and a curved magazine.
    add(limb(u, v, w, [0.258, -0.04, 0], [0.228, -0.12, 0], 0.0165, 0.0165), RUBBER)
    add(smax(abs(box(u, v, w, 0.297, -0.045, 0, 0.026, 0.017, 0.02, 0.01)) - 0.003, abs(w) - 0.005, 0.002), METAL)
    const arc = u - 0.352 - (v + 0.03) ** 2 * 1.9
    add(box(arc, v, w, 0, -0.105, 0, 0.0295, 0.078, 0.0115, 0.004), RUBBER)
    add(box(arc, v, w, 0, -0.18, 0, 0.033, 0.007, 0.0145, 0.004), RUBBER)
    // Handguard with slots, rail on top, barrel and brake.
    let guard = box(u, v, w, 0.545, 0.004, 0, 0.137, 0.0235, 0.0205, 0.009)
    const slot = abs(((u + 0.012) % 0.044) - 0.022)
    guard = smax(guard, -max(slot - 0.014, abs(v - 0.004) - 0.0055, 0.0165 - abs(w)), 0.002)
    add(guard, METAL)
    add(box(u, v, w, 0.45, 0.032, 0, 0.23, 0.0055, 0.0105, 0.002) + 0.0018 * (sin(u * 620) > 0 ? 1 : 0), METAL)
    add(limb(u, v, w, [0.66, 0.004, 0], [0.8, 0.004, 0], 0.0088, 0.0084), METAL)
    add(limb(u, v, w, [0.795, 0.004, 0], [0.845, 0.004, 0], 0.013, 0.013), METAL)
    // Sight, fore sight, and a lamp on the side.
    add(box(u, v, w, 0.335, 0.046, 0, 0.03, 0.011, 0.0125, 0.003), METAL)
    let optic = limb(u, v, w, [0.285, 0.075, 0], [0.385, 0.075, 0], 0.0205, 0.0205)
    optic = min(optic, limb(u, v, w, [0.385, 0.075, 0], [0.41, 0.075, 0], 0.0205, 0.0265))
    add(smax(optic, max(0.27 - u, u - 0.42), 0.003), METAL)
    add(limb(u, v, w, [0.335, 0.075, 0], [0.335, 0.102, 0], 0.009, 0.009), METAL)
    add(box(u, v, w, 0.655, 0.053, 0, 0.007, 0.017, 0.007, 0.002), METAL)
    add(limb(u, v, w, [0.6, 0.012, 0.036], [0.685, 0.012, 0.036], 0.011, 0.014), METAL)

    // Gloves. The right hand is on the grip, the left one under the handguard.
    let hand = egg(u, v, w, 0.232, -0.078, 0.014, 0.027, 0.046, 0.026)
    hand = smin(hand, limb(u, v, w, [0.215, -0.1, 0.026], [0.235, -0.06, 0.02], 0.028, 0.022), 0.02)
    for (let i = 0; i < 3; i++) {
      const fv = -0.066 - i * 0.0195, fu = 0.279 - i * 0.007
      hand = smin(hand, limb(u, v, w, [fu - 0.03, fv, 0.026], [fu, fv, 0.014], 0.0108, 0.0104), 0.006)
      hand = smin(hand, limb(u, v, w, [fu, fv, 0.014], [fu - 0.008, fv, -0.024], 0.0104, 0.0095), 0.005)
    }
    hand = smin(hand, limb(u, v, w, [0.255, -0.04, 0.026], [0.325, -0.026, 0.024], 0.0112, 0.009), 0.008)
    add(hand, RUBBER)
    let palm = egg(u, v, w, 0.505, -0.04, 0.0, 0.05, 0.019, 0.036)
    palm = smin(palm, limb(u, v, w, [0.45, -0.066, -0.008], [0.49, -0.045, 0], 0.028, 0.022), 0.022)
    for (let i = 0; i < 4; i++) {
      const fu = 0.488 + i * 0.0215
      palm = smin(palm, limb(u, v, w, [fu, -0.036, 0.022], [fu + 0.004, -0.014, 0.034], 0.0112, 0.0106), 0.006)
      palm = smin(palm, limb(u, v, w, [fu + 0.004, -0.014, 0.034], [fu + 0.008, 0.017, 0.029], 0.0106, 0.0092), 0.005)
    }
    palm = smin(palm, limb(u, v, w, [0.475, -0.034, -0.026], [0.53, 0.014, -0.031], 0.0135, 0.0105), 0.01)
    add(palm, RUBBER)
  }
  // Cuffs, a watch, and the sling over the shoulder.
  for (const arm of [R, L]) {
    const at = arm.elbow.map((e, i) => e + (arm.wrist[i] - e) * 0.9)
    add(limb(x, y, z, at, arm.wrist, 0.037, 0.033), RUBBER)
  }
  {
    const a = held(0.19, 0.0, 0.01), b = [0.075, 1.49, 0.105]
    add(limb(x, y, z, a, b, 0.0085, 0.0085), NYLON)
  }
  return best
}

// ---- Sample, mesh, thin out. ----

const cell = 0.0042, B = 8
const lo = [-0.42, -0.012, -0.32], hi = [0.46, 1.86, 0.5]
const n = lo.map((v, i) => Math.ceil((hi[i] - v) / cell / B) * B + 1)
const at = (i, j, k) => i + n[0] * (j + n[1] * k)
const field = new Float32Array(n[0] * n[1] * n[2]).fill(1)
// Far from the surface nothing has to be sampled, only which side it is on.
const reach = (B * cell * sqrt(3)) / 2 + 0.03
for (let k = 0; k < n[2]; k += B) for (let j = 0; j < n[1]; j += B) for (let i = 0; i < n[0]; i += B) {
  const h = B / 2
  const d = body(lo[0] + (i + h) * cell, lo[1] + (j + h) * cell, lo[2] + (k + h) * cell)
  for (let c = k; c < min(k + B, n[2]); c++) for (let b = j; b < min(j + B, n[1]); b++) for (let a = i; a < min(i + B, n[0]); a++)
    field[at(a, b, c)] = abs(d) > reach ? d : body(lo[0] + a * cell, lo[1] + b * cell, lo[2] + c * cell)
}

const ids = new Int32Array(field.length).fill(-1), points = [], materials = []
const corner = new Float32Array(8)
for (let k = 0; k < n[2] - 1; k++) for (let j = 0; j < n[1] - 1; j++) for (let i = 0; i < n[0] - 1; i++) {
  let inside = 0
  for (let c = 0; c < 8; c++) {
    corner[c] = field[at(i + (c & 1), j + ((c >> 1) & 1), k + (c >> 2))]
    if (corner[c] < 0) inside++
  }
  if (inside === 0 || inside === 8) continue
  let x = 0, y = 0, z = 0, count = 0
  for (let a = 0; a < 8; a++) for (const bit of [1, 2, 4]) {
    const b = a | bit
    if (b === a || corner[a] < 0 === corner[b] < 0) continue
    const t = corner[a] / (corner[a] - corner[b])
    x += (a & 1) + (bit === 1 ? t : 0)
    y += ((a >> 1) & 1) + (bit === 2 ? t : 0)
    z += (a >> 2) + (bit === 4 ? t : 0)
    count++
  }
  const p = [lo[0] + (i + x / count) * cell, lo[1] + (j + y / count) * cell, lo[2] + (k + z / count) * cell]
  ids[at(i, j, k)] = points.length / 3
  points.push(...p)
  body(...p)
  materials.push(what)
}

// Two materials do not share a corner, so the border between them stays sharp.
const corners = new Map(), from = [], index = []
const take = (v, material) => {
  const key = v * 8 + material
  let id = corners.get(key)
  if (id === undefined) { corners.set(key, (id = from.length)); from.push([v, material]) }
  return id
}
const face = (a, b, c) => {
  const m = [a, b, c].map((v) => materials[v])
  const material = m[0] === m[1] || m[0] === m[2] ? m[0] : m[1]
  index.push(take(a, material), take(b, material), take(c, material))
}
const stride = [1, n[0], n[0] * n[1]]
for (let k = 1; k < n[2] - 1; k++) for (let j = 1; j < n[1] - 1; j++) for (let i = 1; i < n[0] - 1; i++) {
  const o = at(i, j, k)
  for (let a = 0; a < 3; a++) {
    const f0 = field[o], f1 = field[o + stride[a]]
    if (f0 < 0 === f1 < 0) continue
    const u = stride[(a + 1) % 3], v = stride[(a + 2) % 3]
    const q = [ids[o - u - v], ids[o - v], ids[o], ids[o - u]]
    if (f0 >= 0) q.reverse()
    face(q[0], q[1], q[2])
    face(q[0], q[2], q[3])
  }
}

await Promise.all([MeshoptEncoder.ready, MeshoptSimplifier.ready])
const positions = new Float32Array(from.length * 3)
from.forEach(([v], i) => positions.set(points.slice(v * 3, v * 3 + 3), i * 3))
const [thin, error] = MeshoptSimplifier.simplify(new Uint32Array(index), positions, 3, 62000 * 3, 0.002)
const [order, used] = MeshoptEncoder.reorderMesh(thin, true, true)

// Each corner: place (3 × 16 bits), material, how open it is, normal, how much of the wall of light it sees.
const size = max(...hi.map((v, i) => v - lo[i]))
const bytes = new Uint8Array(used * 12), view = new DataView(bytes.buffer)
for (let v = 0; v < from.length; v++) {
  const to = order[v]
  if (to === 0xffffffff) continue
  const p = [...positions.subarray(v * 3, v * 3 + 3)], e = 0.002
  const g = unit([0, 1, 2].map((a) => {
    const q = [...p], r = [...p]
    q[a] += e; r[a] -= e
    return body(...q) - body(...r)
  }).map((c) => c || 1e-9))
  let open = 0, sum = 0
  for (const s of [0.008, 0.02, 0.045, 0.09, 0.15]) {
    open += clamp(body(p[0] + g[0] * s, p[1] + g[1] * s, p[2] + g[2] * s) / s, 0, 1)
    sum++
  }
  let seen = 0
  for (const [dx, dy] of [[0, 0.1], [-0.3, 0.25], [0.3, 0.25], [0, 0.5], [-0.2, 0], [0.2, 0]]) {
    const dir = unit([dx, dy, -1])
    let s = 0.012, light = 1
    while (s < 0.6 && light > 0) {
      const d = body(p[0] + g[0] * 0.006 + dir[0] * s, p[1] + g[1] * 0.006 + dir[1] * s, p[2] + g[2] * 0.006 + dir[2] * s)
      light = min(light, clamp((d * 9) / s, 0, 1))
      if (d < 0.0005) light = 0
      s += max(d, 0.006)
    }
    seen += light / 6
  }
  const o = to * 12
  for (let a = 0; a < 3; a++) view.setUint16(o + a * 2, Math.round(((p[a] - lo[a]) / size) * 65535), true)
  bytes[o + 6] = from[v][1]
  bytes[o + 7] = Math.round((open / sum) * 255)
  for (let a = 0; a < 3; a++) view.setInt8(o + 8 + a, Math.round(g[a] * 127))
  bytes[o + 11] = Math.round(seen * 255)
}
const vertices = MeshoptEncoder.encodeVertexBuffer(bytes, used, 12)
const triangles = MeshoptEncoder.encodeIndexBuffer(new Uint8Array(thin.buffer, thin.byteOffset, thin.byteLength), thin.length, 4)
const head = new ArrayBuffer(32), h = new DataView(head)
h.setUint32(0, used, true)
h.setUint32(4, thin.length, true)
h.setUint32(8, vertices.length, true)
lo.forEach((v, i) => h.setFloat32(12 + i * 4, v, true))
h.setFloat32(24, size, true)
const file = Buffer.concat([Buffer.from(head), vertices, triangles])
writeFileSync(new URL('../src/figure.bin', import.meta.url), file)
console.log(`${from.length} → ${used} corners, ${thin.length / 3} triangles, off by ${(error * 1000).toFixed(2)}‰, ${(file.length / 1024).toFixed(0)} KB`)
