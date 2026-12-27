import { FIGURE_Z, HEAD } from './world.js'

// The film as a function of time: ask for any second and get everything the
// camera needs for it. Nothing is remembered from frame to frame, so it can be
// skipped, replayed and looked at one still at a time.

/** How much wider than in the monitor's own shape: 16:9 as it is, and 4:3 stretched over it. */
export const FIT = 1
export const FULL = 4 / 3
export const END = 23.4
/** How fast it plays. All times here are the film's own, before this. */
export const SPEED = 1.3

export const CUTS = {
  lamps: 0.9, dark: 3.7, ignite: 4.15, sight: 6.9, strain: 10.3, slam: 12.6, run: 15.2, wall: 18.6, x: 18.95, reveal: 20.0,
}

export const CAPTIONS = [
  [1.1, 3.6, 'Somewhere down there'],
  [4.4, 6.75, 'someone is waiting for you.'],
  [7.3, 10.1, 'This is all you get to hit in 16:9.'],
  [10.5, 12.5, 'So stretch it.'],
  [13.0, 15.1, 'Now hit it.'],
]

const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v))
const lerp = (a, b, k) => a + (b - a) * k
const span = (t, a, b) => clamp((t - a) / (b - a))
const ease = (k) => k * k * (3 - 2 * k)
const out = (k) => 1 - (1 - k) ** 4
const both = (k) => (k < 0.5 ? 8 * k ** 4 : 1 - (-2 * k + 2) ** 4 / 2)
// Overshoots, then settles on 1.
const spring = (t) => (t <= 0 ? 0 : 1 - Math.exp(-7 * t) * Math.cos(19 * t))
const shake = (t, s) => [Math.sin(t * 71) + Math.sin(t * 113), Math.sin(t * 87 + 2) + Math.sin(t * 59)].map((v) => v * 0.5 * s)

const BASE = {
  eye: [0, 1.6, 60], at: [0, 6, -70], fov: 42, wide: 0, roll: 0, dash: 0, stretch: FULL, cell: 0,
  portal: 1, lamps: 0, x: 0, lift: 0, visor: 0, turn: 0, rush: 0, split: 0, glow: 1, flash: 0, fade: 1,
}

/** How it ends, and what stays behind the title. */
export function hero(time, look = [0, 0]) {
  return {
    ...BASE,
    eye: [look[0] * 1.6 + Math.sin(time * 0.17) * 0.25, 0.62 + Math.sin(time * 0.23) * 0.04 - look[1] * 0.18, -19.5],
    at: [look[0] * 0.5, 6.4, -70], fov: 41, wide: 0.3, x: 1, visor: 0.8, portal: 1,
  }
}

/** The head, close enough to count its pixels. `zoom` is the height of the picture in metres. */
export function sight(time, zoom, stretch) {
  const sway = [Math.sin(time * 0.9) * 0.012, Math.sin(time * 1.3 + 1) * 0.008]
  const far = 30
  return {
    ...BASE,
    eye: [0, 1.6, FIGURE_Z + far], at: [sway[0], HEAD.y - zoom * 0.09 + sway[1], FIGURE_Z],
    fov: (Math.atan(zoom / 2 / far) * 360) / Math.PI, stretch, cell: 1, visor: 1, portal: 1, glow: 0.22, turn: Math.sin(time * 0.5) * 0.08,
  }
}

export function film(t) {
  const c = CUTS
  if (t < c.sight) {
    const k = t / c.sight
    const flicker = t < c.ignite + 0.7 ? (Math.sin(t * 90) * Math.sin(t * 37) > -0.25 ? 1 : 0.15) : 1
    const lit = span(t, c.ignite, c.ignite + 0.5)
    return {
      ...BASE,
      stretch: FIT, eye: [0, lerp(1.1, 1.7, k), lerp(63, 40, ease(k))], at: [0, lerp(8, 5.5, k), -70],
      fov: lerp(46, 34, ease(k)), wide: 0.12,
      lamps: t < c.dark ? span(t, c.lamps, c.lamps + 2.4) : 0,
      portal: lit * flicker * (1 + 1.6 * Math.exp(-(t - c.ignite) * 3)),
      visor: 0, fade: span(t, 0.3, 1.2),
    }
  }
  if (t < c.run) {
    const pulled = span(t, c.strain, c.slam)
    const after = t - c.slam
    const stretch = after < 0
      ? FIT + pulled ** 2 * 0.035 * (1 + 0.5 * Math.sin(t * 63)) * (pulled > 0 ? 1 : 0)
      : lerp(FIT + 0.035, FULL, out(span(after, 0, 0.16))) + 0.16 * Math.exp(-after * 5) * Math.abs(Math.sin(after * 15))
    const shot = sight(t, lerp(1.55, 1.12, ease(span(t, c.sight, c.slam))), stretch)
    const hit = after < 0 ? pulled ** 3 * 0.004 : 0.03 * Math.exp(-after * 5)
    const [sx, sy] = shake(t, hit)
    shot.at[0] += sx
    shot.at[1] += sy
    shot.roll = sx * 0.6
    shot.visor = 1 + Math.exp(-Math.max(t - c.sight - 0.5, 0) * 3) * 2
    shot.flash = after < 0 ? 0 : 0.85 * Math.exp(-after * 9)
    shot.pulse = pulled
    return shot
  }
  if (t < c.wall) {
    const k = span(t, c.run, c.wall)
    const go = k ** 2.4
    const [sx, sy] = shake(t, 0.04 + go * 0.25)
    const z = lerp(58, -62, go)
    return {
      ...BASE,
      eye: [lerp(0, -2.4, ease(span(k, 0.4, 0.75))) * (1 - span(k, 0.85, 1)) + sx, lerp(1.3, 10, k ** 5) + sy, z],
      at: [0, lerp(5, 11, k), -72], fov: lerp(38, 104, go), roll: Math.sin(k * 5) * 0.09 * k,
      rush: 0.03 + go * 0.3, visor: 1, portal: 1 + go * 0.5, flash: ease(span(k, 0.88, 1)),
      lamps: 1, dash: 1,
    }
  }
  // The wall of light fills the screen, the X tears across it, and the camera falls back.
  const home = hero(t)
  const back = both(span(t, c.reveal, END - 0.1))
  const slam = spring((t - c.x) * 0.9)
  const punch = Math.exp(-Math.max(t - c.x, 0) * 4) * (t > c.x ? 1 : 0)
  const [sx, sy] = shake(t, 0.9 * punch)
  return {
    ...home,
    eye: [lerp(sx, home.eye[0], back), lerp(11 + sy, home.eye[1], back), lerp(-37, home.eye[2], back)],
    at: [0, lerp(11, home.at[1], back), -70],
    fov: lerp(42, home.fov, back), roll: sx * 0.03,
    x: t < c.x ? 0 : lerp(0.05, 1, slam), rush: 0.12 * Math.sin(back * Math.PI), split: punch * 0.25,
    flash: 1 - out(span(t, c.wall, c.wall + 0.5)),
  }
}

/** Between two shots, for scrolling from one to the other. */
export function blend(a, b, k) {
  if (k <= 0) return a
  if (k >= 1) return b
  const s = { ...a }
  for (const key of Object.keys(BASE)) {
    if (typeof a[key] === 'number') s[key] = lerp(a[key], b[key], k)
    else if (key === 'eye' || key === 'at') s[key] = a[key].map((v, i) => lerp(v, b[key][i], k))
  }
  // Zooming evenly means going through the angles by factor, not by difference.
  s.fov = a.fov * (b.fov / a.fov) ** k
  s.cell = 0
  return s
}
