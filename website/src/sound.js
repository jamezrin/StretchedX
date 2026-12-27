// The sound of the film, made on the spot. It is on by default, but most browsers
// keep a page silent until its first click, tap or key. Until then nothing plays,
// and `audible` says so.

export function createSound(cues, speed, changed) {
  let ctx, out, room, noise, drone, wind, wanted = true, last = 0, level = 0
  const later = new Set()
  const wait = (ms, what) => later.add(setTimeout(what, ms))
  const audible = () => wanted && ctx?.state === 'running'

  function start() {
    ctx = new AudioContext()
    ctx.onstatechange = changed
    const squash = new DynamicsCompressorNode(ctx, { threshold: -14, ratio: 6, attack: 0.002, release: 0.25 })
    out = new GainNode(ctx, { gain: 0 })
    out.connect(squash).connect(ctx.destination)

    const seconds = 4, rate = ctx.sampleRate
    noise = ctx.createBuffer(1, rate * 2, rate)
    const n = noise.getChannelData(0)
    for (let i = 0; i < n.length; i++) n[i] = Math.random() * 2 - 1
    const hall = ctx.createBuffer(2, rate * seconds, rate)
    for (let c = 0; c < 2; c++) {
      const d = hall.getChannelData(c)
      let soft = 0
      for (let i = 0; i < d.length; i++) {
        const t = i / d.length
        soft += (Math.random() * 2 - 1 - soft) * (0.6 - 0.5 * t)
        d[i] = soft * (1 - t) ** 3.2
      }
    }
    room = new ConvolverNode(ctx, { buffer: hall })
    room.connect(new GainNode(ctx, { gain: 0.7 })).connect(out)

    // A low chord that opens up with the light, and air that rushes with the camera.
    const filter = new BiquadFilterNode(ctx, { type: 'lowpass', frequency: 90, Q: 3 })
    const hum = new GainNode(ctx, { gain: 0.12 })
    for (const f of [36.7, 36.9, 55, 73.6, 110.3]) {
      const o = new OscillatorNode(ctx, { type: 'sawtooth', frequency: f, detune: Math.random() * 8 })
      o.connect(filter)
      o.start()
    }
    filter.connect(hum).connect(out)
    hum.connect(room)
    drone = filter
    const air = new AudioBufferSourceNode(ctx, { buffer: noise, loop: true })
    const band = new BiquadFilterNode(ctx, { type: 'bandpass', frequency: 300, Q: 0.7 })
    wind = { band, gain: new GainNode(ctx, { gain: 0.01 }) }
    air.connect(band).connect(wind.gain).connect(out)
    air.start()
  }

  const envelope = (peak, attack, decay, wet = 0.5) => {
    const g = new GainNode(ctx, { gain: 0 }), t = ctx.currentTime
    g.gain.setValueAtTime(0.0001, t)
    g.gain.exponentialRampToValueAtTime(peak, t + attack)
    g.gain.exponentialRampToValueAtTime(0.0001, t + attack + decay)
    g.connect(out)
    g.connect(new GainNode(ctx, { gain: wet })).connect(room)
    return g
  }
  const tone = (type, from, to, seconds, g) => {
    const o = new OscillatorNode(ctx, { type, frequency: from }), t = ctx.currentTime
    o.frequency.setValueAtTime(from, t)
    o.frequency.exponentialRampToValueAtTime(to, t + seconds)
    o.connect(g)
    o.start()
    o.stop(t + seconds + 0.5)
  }
  const hiss = (type, from, to, seconds, g) => {
    const s = new AudioBufferSourceNode(ctx, { buffer: noise, loop: true })
    const f = new BiquadFilterNode(ctx, { type, frequency: from, Q: 1 }), t = ctx.currentTime
    f.frequency.setValueAtTime(from, t)
    f.frequency.exponentialRampToValueAtTime(to, t + seconds)
    s.connect(f).connect(g)
    s.start()
    s.stop(t + seconds + 0.5)
  }

  const play = {
    lamp() {
      tone('sine', 95, 42, 0.25, envelope(0.4, 0.003, 0.35, 0.9))
      hiss('bandpass', 2600, 900, 0.08, envelope(0.16, 0.002, 0.09, 0.8))
    },
    dark() {
      tone('sine', 70, 28, 0.6, envelope(0.6, 0.004, 0.7, 0.8))
    },
    boom() {
      tone('sine', 88, 27, 1.6, envelope(1, 0.004, 2.2))
      tone('sawtooth', 110, 36.7, 0.7, envelope(0.22, 0.004, 1.1))
      hiss('lowpass', 5200, 120, 1.2, envelope(0.6, 0.003, 1.5, 0.9))
    },
    heart() {
      tone('sine', 62, 38, 0.18, envelope(0.8, 0.008, 0.22, 0.2))
      setTimeout(() => tone('sine', 55, 34, 0.16, envelope(0.5, 0.008, 0.2, 0.2)), 190)
    },
    strain() {
      const s = 2.3 / speed
      tone('sawtooth', 55, 220, s, envelope(0.12, s - 0.1, 0.08))
      tone('sawtooth', 58, 233, s, envelope(0.12, s - 0.1, 0.08))
      hiss('bandpass', 200, 6000, s, envelope(0.28, s - 0.05, 0.06))
    },
    rise() {
      const s = 3.4 / speed
      hiss('bandpass', 160, 4200, s, envelope(0.7, s - 0.1, 0.25))
      tone('sawtooth', 36.7, 146.8, s, envelope(0.2, s - 0.1, 0.2))
    },
    shot() {
      hiss('lowpass', 7000, 260, 0.22, envelope(0.55, 0.001, 0.26, 0.9))
      tone('triangle', 190, 42, 0.12, envelope(0.6, 0.001, 0.16, 0.6))
    },
    hit() {
      tone('square', 1500, 900, 0.03, envelope(0.1, 0.001, 0.06, 0.15))
      hiss('bandpass', 3200, 1400, 0.05, envelope(0.25, 0.001, 0.07, 0.3))
    },
    head() {
      tone('sine', 2500, 2380, 0.3, envelope(0.22, 0.001, 0.4, 0.5))
      tone('sine', 3890, 3800, 0.2, envelope(0.1, 0.001, 0.25, 0.5))
    },
    dead() {
      tone('sine', 120, 26, 1.1, envelope(0.9, 0.003, 1.5))
      // Cubes on a hard floor.
      for (let i = 0; i < 14; i++) wait(350 + Math.random() * 900, () => tone('triangle', 500 + Math.random() * 900, 260, 0.03, envelope(0.07, 0.001, 0.05, 0.7)))
      wait(1900, () => { for (const f of [146.8, 220, 293.7, 440]) tone('triangle', f, f, 1.6, envelope(0.11, 0.25, 2, 0.8)) })
      wait(4600, () => hiss('bandpass', 300, 5200, 0.9, envelope(0.25, 0.85, 0.1)))
    },
    chord() {
      for (const f of [73.4, 110, 146.8, 220, 293.7]) tone('sawtooth', f, f * 1.0005, 5, envelope(0.045, 0.02, 5.5, 0.9))
    },
  }

  const fade = (to, seconds) => {
    if (!ctx || to === level) return
    level = to
    out.gain.setTargetAtTime(to, ctx.currentTime, seconds)
  }

  return {
    get audible() { return audible() },
    get wanted() { return wanted },
    /** On, as far as the browser lets it. Call it again from a click to get past that. */
    on() {
      wanted = true
      if (!ctx) start()
      ctx.resume().catch(() => {})
      changed()
    },
    off() {
      wanted = false
      fade(0, 0.05)
      changed()
    },
    /** Called every frame. Plays what the film passed since the last call, and hums quietly after it. */
    at(t, light, rush, playing) {
      if (audible()) {
        for (const [when, name] of cues) if (when > last && when <= t && t - last < 0.5) play[name]()
        fade(playing ? 0.8 : 0.3, playing ? 0.1 : 2.5)
        drone.frequency.setTargetAtTime(70 + light * 260, ctx.currentTime, 0.2)
        wind.gain.gain.setTargetAtTime(0.008 + rush * 0.4, ctx.currentTime, 0.1)
        wind.band.frequency.setTargetAtTime(260 + rush * 2400, ctx.currentTime, 0.1)
      }
      last = t
    },
    /** Something that is not in the script. */
    now(name) { if (audible()) play[name]() },
    /** Drops what is still to come of a last hit. */
    forget() {
      later.forEach(clearTimeout)
      later.clear()
    },
    /** While the film is out of sight. */
    hush() { fade(0, 0.3) },
  }
}
