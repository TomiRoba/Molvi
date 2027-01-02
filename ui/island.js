import { bars } from './bars.js'
import { queue } from './words.js'
const { listen } = window.__TAURI__.event
const { invoke } = window.__TAURI__.core
const $ = id => document.getElementById(id)
const el = $('island'), box = $('word'), mark = bars($('bars'))
let scene = 'hidden', t0 = 0, timer = 0, offer = null

function size(w, h) { el.style.setProperty('--w', w + 'px'); el.style.setProperty('--h', h + 'px') }

function note(text) {
  $('note').textContent = text
  el.classList.toggle('noted', !!text)
  if (!text) return
  const long = text.length > 42
  size(long || scene === 'offer' ? 376 : 270, scene === 'offer' ? 128 : long ? 66 : 44)
}

// Показываем одно слово. Темп задаёт очередь в words.js.
const meter = document.createElement('canvas').getContext('2d')
let at = -1
const clean = w => w.replace(/[.,!?…:;]+$/, '') || w
const line = queue((w, i) => word(clean(w), i))

function word(w, i = -1) {
  const same = i >= 0 && i === at
  at = i
  for (const o of box.querySelectorAll('.old')) o.remove()
  const prev = box.lastElementChild
  // слово уточнилось: меняем буквы на месте, без анимации
  if (same && prev) {
    if (prev.textContent === w) return
    prev.textContent = w
  } else {
    if (prev) prev.className = 'old'
    if (!w) return prev?.remove()
    const s = document.createElement('span')
    s.textContent = w
    box.append(s)
  }
  meter.font = getComputedStyle(box).font
  // ширина ступенями, чтобы островок не дрожал на каждом слове
  size(Math.min(440, Math.max(180, Math.ceil((meter.measureText(w).width + 126) / 28) * 28)), 40)
}

function tick() {
  const s = Math.floor((performance.now() - t0) / 1000)
  $('time').textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

listen('place', e => {
  if (el.dataset.at === e.payload) return
  // на новое место встаём сразу, без перелёта через окно
  el.style.transition = 'none'
  el.dataset.at = e.payload
  el.offsetWidth
  el.style.transition = ''
})
listen('scene', ({ payload: { name, text } }) => {
  if (name === 'listen' && scene !== 'listen') {
    box.replaceChildren(); line.reset(); at = -1
    size(132, 40)
    t0 = performance.now(); tick()
    clearInterval(timer); timer = setInterval(tick, 250)
  } else if (name !== 'listen') { clearInterval(timer); line.reset() }
  scene = name
  el.dataset.scene = name
  mark.mode(name === 'listen' ? 'listen' : name === 'think' ? 'think' : 'rest')
  if (name === 'hidden') return
  if (name === 'think') { word(''); size(132, 40) }
  offer = name === 'offer' ? JSON.parse(text) : null
  if (offer) note(`Похоже, это ${offer.name}. Скачать для него модель, ${offer.mb}\u00a0МБ?`)
  else if (name === 'download') note(`Скачиваю ${text}: 0%`)
  else if (name === 'empty' || name === 'error') note(text)
  else if (name === 'done' && /скопирован/.test(text)) note(text)
  else note('')
  if (name === 'done' && !el.classList.contains('noted')) { word(''); size(72, 40) }
})
listen('text', e => { if (scene === 'listen') line.push(e.payload) })
listen('level', e => mark.level(e.payload))
listen('pack', e => { if (scene === 'download') $('note').textContent = $('note').textContent.replace(/\d+%$/, e.payload.pct + '%') })
$('yes').onclick = () => offer && invoke('pack_download', { id: offer.pack }).catch(() => {})
$('no').onclick = () => offer && invoke('pack_decline', { code: offer.code })
