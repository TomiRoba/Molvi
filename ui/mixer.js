const { invoke } = window.__TAURI__.core
const $ = id => document.getElementById(id)
const SPEAKER = '<svg viewBox="0 0 20 20"><path d="M3 8v4h3l4 3.5v-11L6 8zM13 7.5a3.5 3.5 0 0 1 0 5M15.3 5a7 7 0 0 1 0 10"/></svg>'
const NOTE = '<svg viewBox="0 0 20 20"><path d="M5 13.5V9a5 5 0 0 1 10 0v4.5l1.2 1.5H3.8zM8.5 17.2h3"/></svg>'
const icons = {}
const waits = []
const lines = new Map()
let held = null

function line(device, app, name) {
  const key = device + '|' + (app ?? '*')
  let l = lines.get(key)
  if (l) return l
  const el = document.createElement('div')
  el.className = 'line'
  el.innerHTML = `<button class="mute">${app === '' ? NOTE : SPEAKER}</button><input type="range" min="0" max="100"><output></output>`
  const [mute, input, out] = ['.mute', 'input', 'output'].map(s => el.querySelector(s))
  if (app !== null) el.title = name
  mute.setAttribute('aria-label', `Выключить звук: ${name}`)
  input.setAttribute('aria-label', `Громкость: ${name}`)
  if (app) waits.push((icons[app] ??= invoke('mixer_icon', { path: app })).then(src => {
    if (src) mute.replaceChildren(Object.assign(new Image(), { src, alt: '' }))
  }))
  const set = v => {
    input.value = v
    show(+input.value, l.muted && +input.value === 0)
    invoke('mixer_set', { device, app, volume: input.value / 100, muted: l.muted ? false : null })
    l.muted = false
    l.till = performance.now() + 400
  }
  const show = (v, muted) => {
    out.textContent = Math.round(v)
    input.style.setProperty('--v', v + '%')
    el.classList.toggle('off', muted)
    mute.setAttribute('aria-pressed', muted)
  }
  input.oninput = () => set(input.value)
  input.onpointerdown = () => held = key
  el.onwheel = e => { e.preventDefault(); set(+input.value + (e.deltaY < 0 ? 2 : -2)) }
  mute.onclick = () => {
    l.muted = !l.muted
    l.till = performance.now() + 400
    show(+input.value, l.muted)
    invoke('mixer_set', { device, app, volume: null, muted: l.muted })
  }
  l = {
    el, muted: false, till: 0,
    update(d) {
      input.style.setProperty('--p', d.muted ? '0%' : d.peak * d.volume * 100 + '%')
      if (held === key || performance.now() < l.till) return // своё движение важнее ответа Windows
      l.muted = d.muted
      input.value = Math.round(d.volume * 100)
      show(+input.value, d.muted)
    },
  }
  lines.set(key, l)
  return l
}
addEventListener('pointerup', () => held = null)

const boxes = new Map()
function box(d) {
  let b = boxes.get(d.id)
  if (!b) {
    b = document.createElement('section')
    b.className = 'dev'
    b.innerHTML = '<button class="name"><i></i><span></span></button>'
    b.querySelector('span').textContent = d.name
    b.querySelector('button').onclick = () => invoke('mixer_default', { device: d.id }).then(tick)
    boxes.set(d.id, b)
  }
  const btn = b.querySelector('button')
  btn.title = d.default ? 'Звук идёт сюда' : 'Переключить звук сюда'
  btn.setAttribute('aria-pressed', d.default)
  btn.disabled = d.default
  return b
}

// переставляем узлы, только если состав изменился: иначе ползунок теряет захват мыши
function place(parent, nodes) {
  nodes.forEach((n, i) => { if (parent.children[i] !== n) parent.insertBefore(n, parent.children[i] ?? null) })
  while (parent.children.length > nodes.length) parent.lastElementChild.remove()
}

const order = []
let height = 0
async function tick() {
  const list = await invoke('mixer_state')
  // порядок, с которым окно открылось, не меняем: иначе «Сделать основным» переставит всё под рукой
  for (const d of list) if (!order.includes(d.id)) order.push(d.id)
  list.sort((a, b) => order.indexOf(a.id) - order.indexOf(b.id))
  place($('devices'), list.map(d => {
    const b = box(d)
    // устройство, на котором ничего не играет, занимает одну строку
    const used = d.default || d.apps.some(a => a.key)
    const rows = used ? [[line(d.id, null, d.name), d], ...d.apps.map(a => [line(d.id, a.key, a.name), a])] : []
    place(b, [b.querySelector('.name'), ...rows.map(([l, x]) => (l.update(x), l.el))])
    return b
  }))
  const h = $('all').offsetHeight
  if (h === height) return
  height = h
  await invoke('mixer_fit', { height })
  document.body.classList.toggle('tall', h > innerHeight + 1)
}
async function loop() {
  await tick().catch(() => {})
  setTimeout(loop, 90)
}
const pause = ms => new Promise(r => setTimeout(r, ms))
const frame = () => Promise.race([new Promise(requestAnimationFrame), pause(100)])
async function start() {
  await tick().catch(() => {})
  await Promise.race([Promise.allSettled(waits), pause(500)])
  await Promise.all([...document.images].map(i => i.decode().catch(() => {})))
  await frame(); await frame(); await pause(30) // кадр дошёл до экрана
  await invoke('mixer_ready')
  loop()
}
start()
$('open').onclick = () => invoke('open_main')
$('quit').onclick = () => invoke('quit')
addEventListener('keydown', e => { if (e.key === 'Escape') invoke('close_window') })
addEventListener('contextmenu', e => e.preventDefault())
