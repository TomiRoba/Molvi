import { bars } from './bars.js'
const { invoke } = window.__TAURI__.core
const { listen } = window.__TAURI__.event
const $ = id => document.getElementById(id)
const mark = bars($('mark'))
let st = {}, known = null, waiting = false

const NAMES = { Control: 'Ctrl', Alt: 'Alt', Shift: 'Shift', Super: 'Win', Space: 'Пробел', ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓' }
const pretty = keys => keys.split('+').map(k => NAMES[k] ?? k.replace(/^(Key|Digit)/, ''))
const when = s => {
  const d = new Date(s * 1000), today = new Date().toDateString() === d.toDateString()
  return d.toLocaleString('ru', today ? { hour: '2-digit', minute: '2-digit' } : { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' })
}

async function refresh() {
  st = await invoke('state')
  document.title = st.name
  const keys = st.active || st.hotkey
  $('keys').replaceChildren(...pretty(keys).map(k => Object.assign(document.createElement('kbd'), { textContent: k })))
  $('hint').textContent = `Держите клавиши и говорите. Короткое нажатие включит запись до следующего нажатия, Esc отменит.`
  const moved = st.active && pretty(st.active).join() !== pretty(st.hotkey).join()
  $('notice').hidden = !moved && !!st.active
  $('notice').textContent = moved
    ? `Открыт Handy, и ${pretty(st.hotkey).join(' + ')} занято им. Пока он работает, здесь ${pretty(st.active).join(' + ')}.`
    : `Сочетание ${pretty(st.hotkey).join(' + ')} занято другой программой. Выберите другое в настройках.`
  if (!waiting) $('hotkey').textContent = pretty(st.hotkey).join(' + ')
  $('mic').replaceChildren(new Option('Как в Windows', ''), ...st.mics.map(([id, n]) => new Option(n, id)))
  $('mic').value = st.mics.some(m => m[0] === st.mic) ? st.mic : ''
  for (const r of $('place').querySelectorAll('input')) r.checked = r.value === st.place
  $('autostart').checked = st.autostart
  $('autoUpdate').checked = st.autoUpdate
  $('version').textContent = `${st.name} ${st.version}`
  $('upd').hidden = !st.update
  $('upd').firstElementChild.textContent = `Вышла версия ${st.update}`
  history()
  packs()
}

function history() {
  $('none').hidden = st.history.length > 0
  $('clear').hidden = !st.history.length
  $('history').replaceChildren(...st.history.map(h => {
    const li = document.createElement('li'), b = document.createElement('button'), d = document.createElement('div')
    const p = document.createElement('p'), s = document.createElement('small'), c = document.createElement('b')
    p.textContent = h.text
    b.title = h.text
    c.textContent = 'Скопировать'
    s.append(`${when(h.at)}, ${h.lang}  `, c)
    d.append(p, s); b.append(d); li.append(b)
    if (known && !known.has(h.id)) li.className = 'new'
    b.onclick = async () => {
      if (!await invoke('copy', { text: h.text })) return
      c.textContent = 'Скопировано'
      b.classList.add('copied')
      setTimeout(() => { b.classList.remove('copied'); c.textContent = 'Скопировать' }, 1400)
    }
    return li
  }))
  known = new Set(st.history.map(h => h.id))
}

function packs() {
  const sorted = [...st.packs].sort((a, b) => b.installed - a.installed || a.names[0].localeCompare(b.names[0], 'ru'))
  $('packs').replaceChildren(...sorted.map(p => {
    const li = document.createElement('li'), n = document.createElement('span'), b = document.createElement('button')
    n.textContent = p.names.join(', ')
    b.className = 'btn'
    b.dataset.pack = p.id
    b.textContent = p.loading ? 'Скачиваю' : p.installed ? 'Удалить' : `Скачать, ${p.mb} МБ`
    b.disabled = p.loading
    b.onclick = () => invoke(p.installed ? 'pack_delete' : 'pack_download', { id: p.id }).catch(e => { b.textContent = 'Не вышло, ещё раз'; b.title = e; b.disabled = false })
    li.append(n, b)
    return li
  }))
}

$('tabs').onclick = e => {
  const tab = e.target.dataset.tab
  if (!tab) return
  $('tabs').classList.toggle('second', tab === 'setup')
  for (const b of $('tabs').querySelectorAll('button')) b.setAttribute('aria-selected', b.dataset.tab === tab)
  $('talk').hidden = tab !== 'talk'
  $('setup').hidden = tab !== 'setup'
  stopWaiting()
}
$('close').onclick = () => invoke('close_window')
$('clear').onclick = () => invoke('forget', { id: null })
$('mic').onchange = e => invoke('set_mic', { id: e.target.value || null })
$('place').onchange = e => invoke('set_place', { place: e.target.value })
$('autostart').onchange = e => invoke('set_autostart', { on: e.target.checked }).catch(() => refresh())
$('autoUpdate').onchange = e => invoke('set_auto_update', { on: e.target.checked })
$('install').onclick = async e => {
  e.target.disabled = true
  e.target.textContent = 'Ставлю'
  await invoke('install_update').catch(x => { e.target.textContent = 'Не вышло, ещё раз'; e.target.title = x })
  e.target.disabled = false
}
$('check').onclick = async e => {
  e.target.disabled = true
  e.target.textContent = 'Проверяю'
  e.target.textContent = await invoke('check_update').then(y => y ? 'Есть новая версия' : 'Всё обновлено', x => x)
  setTimeout(() => { e.target.textContent = 'Проверить обновления'; e.target.disabled = false }, 2500)
}

// выбор сочетания
function stopWaiting() {
  if (!waiting) return
  waiting = false
  $('hotkey').classList.remove('wait')
  $('hotkey').textContent = pretty(st.hotkey).join(' + ')
  invoke('capture_hotkey', { on: false })
}
$('hotkey').onclick = async () => {
  if (waiting) return stopWaiting()
  waiting = true
  $('hkerr').textContent = ''
  $('hotkey').classList.add('wait')
  $('hotkey').textContent = 'Нажмите клавиши'
  await invoke('capture_hotkey', { on: true })
}
addEventListener('blur', stopWaiting)
addEventListener('keydown', async e => {
  if (!waiting) return
  e.preventDefault()
  if (e.code === 'Escape') return stopWaiting()
  if (/^(Control|Alt|Shift|Meta|OS)/.test(e.code)) return
  const mods = [e.ctrlKey && 'Control', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super'].filter(Boolean)
  if (!mods.length && !/^F\d+$/.test(e.code)) return $('hkerr').textContent = 'Добавьте Ctrl, Alt, Shift или Win.'
  waiting = false
  $('hotkey').classList.remove('wait')
  $('hkerr').textContent = ''
  await invoke('set_hotkey', { keys: [...mods, e.code].join('+') }).catch(x => $('hkerr').textContent = x)
  refresh()
}, true)

listen('changed', refresh)
listen('key', e => { $('keys').classList.toggle('on', e.payload); mark.mode(e.payload ? 'think' : 'rest') })
listen('pack', e => { const b = document.querySelector(`[data-pack="${e.payload.id}"]`); if (b) b.textContent = e.payload.pct + '%' })
addEventListener('focus', refresh)
addEventListener('contextmenu', e => e.preventDefault())
refresh()
