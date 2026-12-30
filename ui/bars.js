// Знак приложения: пять полосок голоса, в покое складываются в букву М.
const REST = [[.12, .88], [.24, .6], [.4, .76], [.24, .6], [.12, .88]]
const still = matchMedia('(prefers-reduced-motion: reduce)')

export function bars(svg) {
  svg.setAttribute('viewBox', '0 0 30 32')
  svg.innerHTML = REST.map((_, i) => `<line x1="${2 + i * 6.5}" x2="${2 + i * 6.5}"/>`).join('')
  const lines = [...svg.children]
  const now = REST.map(r => [...r])
  let mode = 'rest', level = 0, frame = 0, last = 0

  function target(i, t) {
    if (mode === 'listen') {
      const wave = still.matches ? .6 : .5 + .5 * Math.sin(t * 9 + i * 1.7)
      const h = .07 + (.05 + .36 * level) * (.35 + .65 * wave)
      return [.5 - h, .5 + h]
    }
    if (mode === 'think') {
      const h = .08 + .16 * Math.max(0, Math.sin(t * 8 - i * .8))
      return [.5 - h, .5 + h]
    }
    return REST[i]
  }
  function draw(ms) {
    const k = 1 - Math.exp(-(Math.min(ms - last, 50) || 16) / 45)
    last = ms
    let moving = mode !== 'rest'
    lines.forEach((l, i) => {
      const to = target(i, ms / 1000)
      for (const s of [0, 1]) {
        now[i][s] += (to[s] - now[i][s]) * k
        if (Math.abs(to[s] - now[i][s]) > .002) moving = true
      }
      l.setAttribute('y1', now[i][0] * 32 + 2)
      l.setAttribute('y2', now[i][1] * 32 - 2)
    })
    frame = moving ? requestAnimationFrame(draw) : 0
  }
  draw(0)
  return {
    mode(m) { mode = m; if (!frame) frame = requestAnimationFrame(draw) },
    level(v) { level = v },
  }
}
