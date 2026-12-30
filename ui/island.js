import { bars } from './bars.js'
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

// Показываем одно слово. Распознанное приходит порциями, поэтому слова идут через очередь:
// в спокойном темпе по одному, а если речь быстрая, чаще, чтобы не отставать.
const meter = document.createElement('canvas').getContext('2d')
let heard = [], shown = 0, next = 0
const clean = w => w.replace(/[.,!?…:;]+$/, '') || w

function word(w) {
  for (const o of box.querySelectorAll('.old')) o.remove()
  const prev = box.lastElementChild
  if (prev) prev.className = 'old'
  if (!w) return prev?.remove()
  const s = document.createElement('span')
  s.textContent = w
  box.append(s)
  meter.font = getComputedStyle(box).font
  // ширина ступенями, чтобы островок не дрожал на каждом слове
  size(Math.min(440, Math.max(180, Math.ceil((meter.measureText(w).width + 126) / 28) * 28)), 40)
}

function pump() {
  next = 0
  if (scene !== 'listen' || shown >= heard.length) return
  if (heard.length - shown > 6) shown = heard.length - 3
  word(clean(heard[shown++]))
  next = setTimeout(pump, Math.max(150, 640 / (heard.length - shown + 1)))
}

function words(text) {
  heard = text ? text.split(/\s+/) : []
  if (shown >= heard.length && heard.length) {
    // последнее слово уточнилось: меняем на месте
    shown = heard.length
    const s = box.querySelector('span:not(.old)')
    if (s && s.textContent !== clean(heard[shown - 1])) word(clean(heard[shown - 1]))
  }
  if (!next) pump()
}

function tick() {
  const s = Math.floor((performance.now() - t0) / 1000)
  $('time').textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

listen('scene', ({ payload: { name, text } }) => {
  if (name === 'listen' && scene !== 'listen') {
    box.replaceChildren(); heard = []; shown = 0; clearTimeout(next); next = 0
    size(132, 40)
    t0 = performance.now(); tick()
    clearInterval(timer); timer = setInterval(tick, 250)
  } else if (name !== 'listen') clearInterval(timer)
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
listen('text', e => { if (scene === 'listen') words(e.payload) })
listen('level', e => mark.level(e.payload))
listen('pack', e => { if (scene === 'download') $('note').textContent = $('note').textContent.replace(/\d+%$/, e.payload.pct + '%') })
$('yes').onclick = () => offer && invoke('pack_download', { id: offer.pack }).catch(() => {})
$('no').onclick = () => offer && invoke('pack_decline', { code: offer.code })
