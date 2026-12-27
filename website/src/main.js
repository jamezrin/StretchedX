import './style.css'
import { createWorld } from './world.js'
import { createPicture, HEAD_PIXELS } from './picture.js'
import { film, hero, sight, blend, CAPTIONS, CUTS, END, FIT, FULL, SPEED } from './film.js'
import { createSound } from './sound.js'

const $ = (id) => document.getElementById(id)
const root = document.documentElement
const still = matchMedia('(prefers-reduced-motion: reduce)')
const asked = new URLSearchParams(location.search).get('t') // ?t=12.6 holds one moment of the film

const cues = [
  ...Array.from({ length: 13 }, (_, i) => [CUTS.lamps + i * 0.15, 'lamp']),
  [CUTS.dark, 'dark'], [CUTS.ignite, 'boom'],
  [7.2, 'heart'], [8.2, 'heart'], [9.2, 'heart'], [CUTS.strain, 'strain'], [CUTS.slam, 'boom'],
  [CUTS.run, 'rise'], [CUTS.x, 'boom'], [CUTS.x + 0.05, 'chord'],
]
const sound = createSound(cues, SPEED, () => showSound())

let picture = null
let playing = false, t = 0, begun = 0
let clock = 0 // goes on from the film's own time when that ends, so nothing jumps
let look = [0, 0], aim = [0, 0]
let pull = FIT, before = FIT
let running = false, frame = 0, previous = 0, slow = 0, counted = 0

const words = $('words'), bracket = $('bracket'), count = $('count')

function finish() {
  playing = false
  t = END
  root.dataset.film = 'done'
  words.textContent = ''
}

function start() {
  picture.target.reset()
  sound.forget()
  scrollTo({ top: 0, behavior: 'instant' })
  playing = true
  t = 0
  begun = performance.now()
  root.dataset.film = 'playing'
  wake()
}

function caption() {
  const line = playing || asked ? CAPTIONS.find(([a, b]) => t >= a && t < b) : null
  const text = line ? line[2] : ''
  if (words.textContent !== text) {
    words.textContent = text
    words.classList.remove('in')
    void words.offsetWidth
    if (text) words.classList.add('in')
  }
  words.classList.toggle('wide', t >= CUTS.slam)
}

function measure(head, show, stretch) {
  bracket.hidden = !show
  if (!show) return
  const w = (head.right - head.left) * innerWidth
  bracket.style.width = `${w}px`
  bracket.style.transform = `translate(${head.left * innerWidth}px, ${head.top * innerHeight}px)`
  bracket.style.setProperty('--was', `${100 / Math.max(1, stretch)}%`)
  bracket.classList.toggle('wider', stretch > 1.05)
  const text = stretch > 1.05 ? `${Math.min(16, Math.round(HEAD_PIXELS * stretch))} pixels stretched` : `${HEAD_PIXELS} pixels in 16:9`
  if (count.textContent !== text) count.textContent = text
}

const health = $('health')
function hurt(head, show) {
  health.hidden = !show
  if (!show) return
  health.style.setProperty('--left', picture.target.health / 100)
  health.style.transform = `translate(${((head.left + head.right) / 2) * innerWidth}px, ${head.top * innerHeight}px) translate(-50%, -50%)`
}

/** What is behind the page at this scroll position. */
function behind(now) {
  const range = $('range').getBoundingClientRect()
  const k = Math.min(1, Math.max(0, 1 - range.top / innerHeight))
  const opening = hero(now, look)
  if (k === 0) return [opening, 0]
  const target = sight(now, 1.2, pull)
  const e = k * k * (3 - 2 * k)
  const shot = blend(opening, target, e)
  shot.lift = e * 60
  return [shot, k]
}

function tick(now) {
  frame = running ? requestAnimationFrame(tick) : 0
  const dt = Math.min((now - previous) / 1000, 0.1)
  previous = now
  if (playing) {
    clock = t = Math.max(0, (now - begun) / 1000) * SPEED
    if (t >= END) finish()
  } else if (!still.matches) clock += dt
  const seconds = clock
  if (!still.matches) look = look.map((v, i) => v + (aim[i] - v) * Math.min(1, dt * 3))

  let shot, near = 0
  if (playing || asked) shot = film(asked ? (t = +asked) : t)
  else [shot, near] = behind(seconds)

  const recoil = picture.advance(now / 1000, still.matches)
  if (recoil > 0.01) {
    shot.at = [shot.at[0], shot.at[1] + recoil * (shot.cell ? 0.012 : 0.35), shot.at[2]]
    if (!shot.cell) shot.fov *= 1 - recoil * 0.018
    shot.split += recoil * 0.05
  }
  // How fast the picture is being pulled apart, as a smear.
  const speed = dt > 0 ? (shot.stretch - before) / Math.max(dt, 0.008) : 0
  before = shot.stretch
  const smear = asked ? 0 : Math.max(-0.35, Math.min(0.35, speed * 0.05))
  const head = picture.render(shot, playing || asked ? t : seconds, near > 0 && near < 1 ? 0 : smear)

  caption()
  const dead = picture.target.dead
  measure(head, !dead && (near === 1 || (t > CUTS.sight + 0.5 && t < CUTS.run)), shot.stretch)
  hurt(head, !dead && picture.target.health < 100 && picture.target.calm < 6 && (!playing || t < CUTS.run))
  sound.at(playing ? t : END, shot.portal * (near || playing ? 0.6 : 1), shot.rush, playing)

  // A slow computer gets fewer pixels, not fewer frames.
  if (!asked && document.visibilityState === 'visible') {
    counted++
    slow += dt
    if (counted === 45) {
      if (slow / counted > 0.024) picture.lower()
      counted = slow = 0
    }
  }
}

function wake() {
  const seen = playing || $('download').getBoundingClientRect().top > 0
    && $('why').getBoundingClientRect().top > 0
  const should = seen && !document.hidden && picture
  if (should && !running) {
    running = true
    previous = performance.now()
    frame = requestAnimationFrame(tick)
  } else if (!should && running) {
    running = false
    cancelAnimationFrame(frame)
  }
  if (!should) sound.hush()
}

// ---- Shooting ----

const marker = $('marker')
function shoot(e) {
  const close = $('range').getBoundingClientRect().top < innerHeight * 0.3
  // While the film plays there is only something to hit once it is close, and it survives until the end.
  if (!picture || (playing && (t < CUTS.sight || t > CUTS.run))) return
  const what = picture.shoot(e.clientX, e.clientY, e.pointerType === 'touch' ? 18 : 3, { mercy: playing, close })
  sound.now('shot')
  if (what === 'miss') return
  sound.now(what)
  marker.style.translate = `${e.clientX}px ${e.clientY}px`
  marker.setAttribute('class', '')
  void marker.getBoundingClientRect()
  marker.setAttribute('class', `in ${what}`)
}
let pressed = null
const free = (e) => e.button === 0 && e.target.closest('#top, #range') && !e.target.closest('a, button, input')
addEventListener('pointerdown', (e) => {
  pressed = [e.clientX, e.clientY]
  // A mouse shoots at once. A finger may be about to scroll, and in the next part a mouse may be about to pull.
  if (e.pointerType === 'mouse' && free(e) && e.target.closest('#top')) shoot(e)
})
addEventListener('click', (e) => {
  if (!e.detail || !free(e) || (e.pointerType === 'mouse' && e.target.closest('#top'))) return
  if (pressed && Math.hypot(e.clientX - pressed[0], e.clientY - pressed[1]) < 6) shoot(e)
})

// ---- The page ----

const slider = $('pull')
function setPull(v) {
  pull = FIT + (FULL - FIT) * v
  root.style.setProperty('--pull', v)
  const px = Math.round(HEAD_PIXELS * pull)
  slider.setAttribute('aria-valuetext', `The head is ${px} pixels wide, and ${HEAD_PIXELS} in 16:9`)
}
slider.addEventListener('input', () => setPull(slider.value / 100))
setPull(0)
$('range').addEventListener('pointerdown', (e) => {
  if (e.target.closest('input, a, button')) return
  const from = e.clientX, was = +slider.value
  const side = Math.sign(from - innerWidth / 2) || 1
  const move = (m) => {
    slider.value = was + ((m.clientX - from) * side * 100) / (innerWidth / 8)
    setPull(slider.value / 100)
  }
  const end = () => {
    removeEventListener('pointermove', move)
    removeEventListener('pointerup', end)
    removeEventListener('pointercancel', end)
  }
  addEventListener('pointermove', move)
  addEventListener('pointerup', end)
  addEventListener('pointercancel', end)
})

addEventListener('pointermove', (e) => {
  aim = [(e.clientX / innerWidth) * 2 - 1, (e.clientY / innerHeight) * 2 - 1]
}, { passive: true })
addEventListener('scroll', () => {
  root.classList.toggle('past', $('why').getBoundingClientRect().top < 72)
  wake()
}, { passive: true })
addEventListener('resize', () => { picture?.resize(); wake() })
document.addEventListener('visibilitychange', () => {
  // The film waits while nobody looks.
  if (document.hidden) { if (playing) t = ((performance.now() - begun) / 1000) * SPEED }
  else if (playing) begun = performance.now() - (t / SPEED) * 1000
  wake()
})

const skip = () => { if (playing) finish() }
$('skip').addEventListener('click', skip)
addEventListener('keydown', (e) => { if (e.key === 'Escape') skip() })
addEventListener('wheel', (e) => { if (playing && e.deltaY > 0) skip() }, { passive: true })
addEventListener('touchmove', skip, { passive: true })
document.addEventListener('click', (e) => { if (e.target.closest('a[href^="#"]')) skip() })
$('again').addEventListener('click', start)

// The icon shows what can be heard, not what was asked for.
const speaker = $('sound')
function showSound() {
  const on = sound.audible
  speaker.classList.toggle('on', on)
  speaker.title = on ? 'Mute' : 'Turn the sound on'
  speaker.setAttribute('aria-label', speaker.title)
}
const remember = (choice) => { try { localStorage.setItem('sound', choice) } catch {} }
speaker.addEventListener('click', () => {
  if (sound.audible) { sound.off(); remember('off') }
  else { sound.on(); remember('on') }
})
let muted = false
try { muted = localStorage.getItem('sound') === 'off' } catch {}
if (muted) sound.off()
for (const kind of ['pointerdown', 'pointerup', 'keydown'])
  addEventListener(kind, (e) => {
    if (picture && !asked && sound.wanted && !sound.audible && !e.target.closest?.('#sound')) sound.on()
  }, { capture: true, passive: true })

// ---- The small desktop, to see when the settings change ----

const demo = $('demo')
const STATES = {
  desk: ['Waiting for your game. Your desktop is as you like it.', 'Start the game'],
  game: ['You are in the game. Its settings are on.', 'Go to another window'],
  away: ['You are in another window. Your desktop is back.', 'Back to the game'],
  closed: ['The game is closed. Everything is as you left it.', 'Start it again'],
}
const NEXT = { desk: 'game', game: 'away', away: 'game', closed: 'game' }
function become(state) {
  const on = state === 'game'
  if (on !== (demo.dataset.state === 'game')) {
    // A real screen goes dark for a moment too.
    const blink = demo.querySelector('.blink')
    blink.classList.remove('in')
    void blink.offsetWidth
    blink.classList.add('in')
  }
  demo.dataset.state = state
  $('state').textContent = STATES[state][0]
  $('act').textContent = STATES[state][1]
  $('close').disabled = state === 'desk' || state === 'closed'
  for (const value of demo.querySelectorAll('dd')) value.textContent = on ? value.dataset.game : value.dataset.desk
}
// It goes through a round by itself until somebody takes over.
let round = 0, showing = 0
const ROUND = ['game', 'away', 'game', 'closed']
const over = () => { clearInterval(showing); demo.dataset.taken = ''; $('state').setAttribute('aria-live', 'polite') }
$('act').addEventListener('click', () => { over(); become(NEXT[demo.dataset.state]) })
$('close').addEventListener('click', () => { over(); become('closed'); $('act').focus() })
become('desk')
if (!still.matches) new IntersectionObserver(([entry]) => {
  clearInterval(showing)
  if (entry.isIntersecting && !('taken' in demo.dataset)) showing = setInterval(() => become(ROUND[round++ % ROUND.length]), 2800)
}, { threshold: 0.5 }).observe(demo)

// ---- Downloads ----

const agent = navigator.userAgent
const linux = /Linux|X11/.test(agent) && !/Android/.test(agent)
root.dataset.system = linux ? 'linux' : 'windows'
for (const a of document.querySelectorAll('[data-download="yours"]')) {
  a.dataset.download = linux ? 'linux' : 'windows'
  a.textContent = `Download for ${linux ? 'Linux' : 'Windows'}`
}
// The links go to the newest release as they are. If GitHub answers, they go straight to the file.
// A release without latest.json was taken back (see RELEASING.md), so the one before it is offered.
fetch('https://api.github.com/repos/jamezrin/StretchedX/releases?per_page=20')
  .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
  .then((releases) => {
    const { tag_name, assets } = releases.find((r) => !r.draft && !r.prerelease && r.assets.some((a) => a.name === 'latest.json'))
    const file = {
      windows: assets.find((a) => a.name.endsWith('-windows-x64-setup.exe')),
      linux: assets.find((a) => a.name.endsWith('-linux-x64.tar.gz')),
    }
    for (const a of document.querySelectorAll('[data-download]')) {
      const found = file[a.dataset.download]
      if (found) a.href = found.browser_download_url
    }
    for (const a of document.querySelectorAll('[data-version]')) a.textContent = `Version ${tag_name.replace(/^v/, '')}`
  })
  .catch(() => {})

// ---- Begin ----

try {
  picture = createPicture($('screen'), createWorld())
  root.classList.add('live')
} catch (error) {
  // No WebGL: the page has a still of the last shot.
  console.warn('The film cannot be shown here.', error)
}
document.fonts.ready.then(() => {
  if (asked) {
    root.dataset.film = +asked >= END ? 'done' : 'playing'
    wake()
  } else {
    // Looked at again once the figure is there: by then somebody may have gone on to the downloads.
    const begin = () => {
      if (picture && !still.matches && scrollY <= innerHeight / 2 && !location.hash) return start()
      finish()
      wake()
    }
    if (picture) picture.ready.then(begin)
    else begin()
  }
  if (picture && !asked && sound.wanted) sound.on()
})
