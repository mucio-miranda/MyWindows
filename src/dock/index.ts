import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { listen } from '@tauri-apps/api/event'
import { getConfig, onConfig, openBrain, openPanel, updateConfig, type Config } from '../core/api'
import { Glass } from '../core/glass'
import { loadBackdrops, loadBehind, type Backdrop } from '../core/wallpaper'
import { resolve } from '../themes'
import { arrange, dropAt, type Slot } from './layout'
import './dock.css'

interface Item { id: string; name: string; pinned: boolean; windows: number[]; active: boolean; calls: boolean }
interface Cell { id: string; el: HTMLElement; icon: HTMLElement; item?: Item; kind: 'start' | 'app' | 'line' | 'trash' | 'tray'; grow: number; gone: boolean; x: number; opening: number }
interface Shot { id: number; title: string; w: number; h: number }
type Kind = 'menu' | 'preview' | 'tray'
interface Rect { x: number; y: number; w: number; h: number }

/** Folga da sombra, espaço em volta dos ícones e distância até o fim da tela. */
const PAD = 14, INNER = 9, FOOT = 5, FLOOR = 8, GAP = 8

const win = getCurrentWindow(), root = document.documentElement
const canvas = document.getElementById('glass') as HTMLCanvasElement, card = document.getElementById('card')!
const popCanvas = document.createElement('canvas'), pop = document.createElement('div'), tip = document.createElement('div')
root.classList.add('is-dock')
pop.className = 'pop'
tip.className = 'tip'
canvas.after(popCanvas)
document.body.append(pop, tip)
const glass = new Glass(canvas, tone => { root.dataset.tone = tone }), popGlass = new Glass(popCanvas, tone => { pop.dataset.tone = tone })
const calm = matchMedia('(prefers-reduced-motion: reduce)')

let config: Config, items: Item[] = [], cells: Cell[] = [], origin = { x: 0, y: 0 }
let mouse = 0, over = false, amount = 0, hid = 1, frame = 0, last = 0, easing = 0
let place = { covered: false, full: false, near: false }, stay = 0
let drag: { cell: Cell; x: number; y: number; dx: number; moving: boolean; out: boolean } | null = null, dropped = false
let popup: { kind: Kind; id: string; rect: Rect } | null = null, popTimer = 0, tipTimer = 0

const dock = () => config.dock
const size = () => dock().size
const height = () => size() + INNER * 2 + FOOT
const look = () => resolve(config.theme, dock().material || config.material, config.glass)
const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
const act = (id: string, action: string, target?: number) => invoke('dock_act', { id, action, target }).catch(e => { console.warn(e); say(id, String(e)) })

/* Itens */

const GRID = '<svg viewBox="0 0 16 16"><rect x="1.5" y="1.5" width="5.4" height="5.4" rx="1.7"/><rect x="9.1" y="1.5" width="5.4" height="5.4" rx="1.7"/><rect x="1.5" y="9.1" width="5.4" height="5.4" rx="1.7"/><rect x="9.1" y="9.1" width="5.4" height="5.4" rx="1.7"/></svg>'

/** Papel amassado. Cai por trás da borda da frente, então some dentro da lixeira. */
const PAPER = '<span class="fall"><svg viewBox="0 0 20 20"><path fill="#f4f4f1" d="M3 7l4-5 6 1 5 4-1 7-5 4-7-1-3-5z"/><path fill="#d3d5d8" d="M7 2l2 5-6 0zM9 7l9 0-5 5zM5 17l3-6 4 7z"/><path fill="#b9bdc4" d="M13 12l4 2-5 4zM3 7l5 4-5 1z"/></svg></span>'

let trashed = 0, scene = 0
async function paintTrash(icon: HTMLElement) {
  icon.innerHTML = `<canvas></canvas><canvas class="full"></canvas>${PAPER}`
  try {
    await Promise.all([...icon.querySelectorAll('canvas')].map(async (c, i) => {
      const data = await invoke<ArrayBuffer>('trash_icon', { full: i === 1 }), [w, h] = new Uint32Array(data, 0, 2)
      c.width = w
      c.height = h
      c.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(data, 8), w, h), 0, 0)
    }))
  } catch (e) {
    console.warn('lixeira sem desenho', e)
    icon.innerHTML = '<svg class="plain" viewBox="0 0 16 16"><path d="M3 4.5h10M6.2 4.5v-2h3.6v2M4.2 4.5l.7 9h6.2l.7-9"/></svg>'
  }
}
/** O papel cai quando algo entra; ao esvaziar, ela sacode. */
function setTrash(n: number, play = true) {
  const cell = cells.find(c => c.kind === 'trash'), before = trashed
  trashed = n
  if (!cell) return
  cell.el.classList.toggle('has', n > 0)
  if (!play || n === before) return
  clearTimeout(scene)
  cell.el.classList.remove('takes', 'shakes')
  void cell.el.offsetWidth
  cell.el.classList.add(n > before ? 'takes' : 'shakes')
  scene = window.setTimeout(() => { cell.el.classList.remove('takes', 'shakes'); wake() }, 900)
  wake()
}

/** Ícones no maior tamanho que vão atingir: ampliar nunca borra. */
const pictures = new Map<string, Promise<ImageData | null>>()
function picture(id: string) {
  const px = Math.round(size() * dock().zoom * devicePixelRatio), key = `${id}|${px}`
  if (!pictures.has(key)) pictures.set(key, invoke<ArrayBuffer>('dock_icon', { id, size: px }).then(data => {
    const [w, h] = new Uint32Array(data, 0, 2)
    return new ImageData(new Uint8ClampedArray(data, 8), w, h)
  }).catch(e => { console.warn('ícone', id, e); return null }))
  return pictures.get(key)!
}

function paintIcon(cell: Cell) {
  if (cell.kind !== 'app') return
  picture(cell.id).then(image => {
    if (!image) { cell.icon.textContent = (cell.item?.name ?? '?')[0]; cell.icon.classList.add('letter'); return }
    let c = cell.icon.querySelector('canvas')
    if (!c) cell.icon.append(c = document.createElement('canvas'))
    c.width = image.width
    c.height = image.height
    c.getContext('2d')!.putImageData(image, 0, 0)
  })
}

function make(id: string, kind: Cell['kind'], label: string): Cell {
  const el = document.createElement(kind === 'line' ? 'span' : 'button')
  el.className = `cell is-${kind}`
  el.dataset.id = id
  if (kind !== 'line') el.setAttribute('aria-label', label)
  el.innerHTML = kind === 'line' ? '' : '<span class="lift"><span class="icon"></span></span><i class="dot"></i>'
  const icon = el.querySelector<HTMLElement>('.icon') ?? el
  if (kind === 'start') icon.innerHTML = GRID
  if (kind === 'tray') icon.innerHTML = '<svg viewBox="0 0 16 16"><path d="M4.5 9.8L8 6.3l3.5 3.5"/></svg>'
  if (kind === 'trash') { paintTrash(icon); el.classList.toggle('has', trashed > 0) }
  card.append(el)
  return { id, el, icon, kind, grow: items.length && cells.length ? 0 : 1, gone: false, x: NaN, opening: 0 }
}

/** Ajusta as células à lista: quem saiu encolhe, quem chegou cresce. */
function sync() {
  const pinned = items.filter(i => i.pinned), open = items.filter(i => !i.pinned)
  const want: [string, Cell['kind'], Item?][] = [['#start', 'start'], ...pinned.map(i => [i.id, 'app', i] as [string, 'app', Item])]
  if (pinned.length && open.length) want.push(['#line', 'line'])
  want.push(...open.map(i => [i.id, 'app', i] as [string, 'app', Item]), ['#edge', 'line'], ['#trash', 'trash'], ['#tray', 'tray'])
  const old = cells, next = want.map(([id, kind, item]) => {
    const cell = old.find(c => c.id === id) ?? make(id, kind, item?.name ?? (kind === 'start' ? 'Apps' : kind === 'trash' ? 'Lixeira' : 'Ícones da bandeja'))
    if (!cell.item && item) paintIcon(Object.assign(cell, { item }))
    if (cell.opening && item?.windows.length) cell.opening = 0
    cell.gone = false
    cell.item = item
    cell.el.classList.toggle('open', !!item?.windows.length)
    cell.el.classList.toggle('active', !!item?.active)
    cell.el.classList.toggle('calls', !!item?.calls)
    cell.el.classList.toggle('opening', !!cell.opening)
    return cell
  })
  // Quem fechou continua no lugar até terminar de encolher.
  old.forEach((c, i) => { if (!next.includes(c)) { c.gone = true; next.splice(Math.min(i, next.length), 0, c) } })
  cells = next
  if (popup && !popup.id.startsWith('#') && !items.some(i => i.id === popup!.id)) closePop()
  else if (popup?.kind === 'preview') preview(popup.id)
  if (items.some(i => i.calls)) peekOut()
  ease()
}

/** Pedido de atenção com a barra escondida: ela aparece por alguns segundos. */
function peekOut() { stay = performance.now() + 3200; setTimeout(wake, 3300); wake() }

/* Quadro a quadro, só enquanto algo se move */

const slots = (list = cells): Slot[] => list.map(c => ({ w: (c.kind === 'line' ? 13 : c.kind === 'tray' ? 30 : size() + GAP) * c.grow, zooms: c.kind !== 'line' && c.kind !== 'tray' }))
const hidden = () => place.full || !(over || drag || popup || place.near || performance.now() < stay) && (dock().hide === 'away' || dock().hide === 'over' && place.covered)

function wake() { if (!frame && config) { last = performance.now(); frame = requestAnimationFrame(step) } }
/** Por um instante, os ícones deslizam até o lugar em vez de pular. */
function ease() { easing = performance.now() + 420; wake() }

function step(now: number) {
  frame = 0
  const dt = Math.max(0, Math.min(50, now - last)), quick = calm.matches ? 1 : 1 - Math.exp(-dt / 55), slow = calm.matches ? 1 : 1 - Math.exp(-dt / 75)
  last = now
  let moving = now < easing
  const toward = (v: number, goal: number, k: number) => { const n = Math.abs(goal - v) < .004 ? goal : v + (goal - v) * k; if (n !== goal) moving = true; return n }
  amount = toward(amount, over && !drag?.moving && (!popup || popup.kind === 'preview') ? 1 : 0, quick)
  hid = toward(hid, hidden() ? 1 : 0, slow)
  cells = cells.filter(c => {
    c.grow = toward(c.grow, c.gone || drag?.out && drag.cell === c ? 0 : 1, slow)
    if (c.gone && c.grow === 0) c.el.remove()
    return !(c.gone && c.grow === 0)
  })
  draw(now)
  if (moving || drag?.moving) wake()
}

let pill: Rect = { x: 0, y: 0, w: 0, h: 0 }
function draw(now: number) {
  const h = height(), S = size(), { places, left, width, rest } = arrange(slots(), innerWidth / 2, mouse, amount, dock().zoom, S)
  const sink = hid * (h + FLOOR + PAD), y = innerHeight - FLOOR - h + sink
  pill = { x: left - INNER + GAP / 2, y, w: width + INNER * 2 - GAP, h }
  cells.forEach((c, i) => {
    const p = places[i], held = drag?.moving && drag.cell === c
    c.x = held || Number.isNaN(c.x) || now >= easing || calm.matches ? p.x : c.x + (p.x - c.x) * .28
    const x = held ? drag!.x - drag!.dx : c.x, up = held ? Math.min(0, drag!.y - (y + h / 2)) : 0
    Object.assign(c.el.style, { width: `${p.w}px`, height: `${h}px`, transform: `translate(${x}px, ${y + up}px)`, opacity: String(held && drag!.out ? .55 : Math.min(1, c.grow * 1.4)) })
    if (c.kind !== 'line') c.icon.style.transform = `translateX(-50%) scale(${p.scale / dock().zoom * c.grow})`
  })
  Object.assign(canvas.style, { left: `${pill.x - PAD}px`, top: `${pill.y - PAD}px`, width: `${pill.w + PAD * 2}px`, height: `${pill.h + PAD * 2}px` })
  const k = devicePixelRatio, m = { ...look().material, depth: 15 }
  if (!Number.isFinite(pill.x + pill.y + pill.w)) console.warn('forma', JSON.stringify([pill, amount, hid, mouse, S]))
  glass.draw(m, { x: origin.x + (pill.x - PAD) * k, y: origin.y + (pill.y - PAD) * k }, h / 2, PAD, [pill.w + PAD * 2, h + PAD * 2])
  if (popup) {
    const r = popup.rect
    popGlass.draw({ ...look().material, depth: 18 }, { x: origin.x + (r.x - PAD) * k, y: origin.y + (r.y - PAD) * k }, 22, PAD, [r.w + PAD * 2, r.h + PAD * 2])
  }
  if (tip.dataset.id) aim(tip.dataset.id)
  claim({ x: rest.left - INNER, y: innerHeight - FLOOR - h, w: rest.width + INNER * 2, h })
}

/** Conta ao Windows onde a barra está. Cresce antes de ampliar e só encolhe depois. */
let claimed = ''
function claim(calmPill: Rect) {
  const areas: Rect[] = []
  if (hid < 1) {
    const grown = over || amount > 0 || easing > performance.now(), room = grown ? size() * (dock().zoom - 1) * 1.9 + 8 : 0
    // Vai até o fim da tela: jogar o mouse para baixo ainda acerta o ícone.
    const top = calmPill.y - (grown || cells.some(c => c.opening || c.item?.calls || c.el.matches('.takes, .shakes')) ? size() * (dock().zoom - 1) + 44 : 0) - PAD
    areas.push({ x: calmPill.x - room - PAD, y: top, w: calmPill.w + room * 2 + PAD * 2, h: innerHeight - top })
    if (popup) areas.push({ x: popup.rect.x - PAD, y: popup.rect.y - PAD, w: popup.rect.w + PAD * 2, h: calmPill.y - popup.rect.y + PAD * 2 })
    if (drag?.moving) areas.push({ x: 0, y: 0, w: innerWidth, h: innerHeight })
  }
  const key = JSON.stringify([calmPill, areas])
  if (key !== claimed) { claimed = key; invoke('dock_shape', { pill: calmPill, areas }) }
}

/* Etiqueta com o nome */

function aim(id: string) {
  const cell = cells.find(c => c.id === id)
  if (!cell) return void delete tip.dataset.id
  const r = cell.el.getBoundingClientRect(), top = pill.y + pill.h - INNER - FOOT - size() * (cell.kind === 'tray' ? 1 : 1 + (dock().zoom - 1) * amount)
  tip.style.transform = `translate(${r.left + r.width / 2}px, ${top - 12}px) translate(-50%, -100%)`
}
function say(id: string, words?: string) {
  const cell = cells.find(c => c.id === id)
  if (!cell || cell.kind === 'line' || popup || drag?.moving) return hush()
  tip.textContent = words ?? (cell.kind === 'start' ? 'Apps' : cell.kind === 'tray' ? 'Ícones da bandeja' : cell.kind === 'trash' ? `Lixeira${trashed ? `, ${trashed.toLocaleString('pt-BR')} ${trashed === 1 ? 'item' : 'itens'}` : ' vazia'}` : cell.item!.name)
  tip.dataset.id = id
  aim(id)
}
function hush() { delete tip.dataset.id }

/* Prévias e menu */

function openPop(kind: Kind, id: string, html: string, w: number, h: number) {
  const cell = cells.find(c => c.id === id)!, r = cell.el.getBoundingClientRect(), fresh = popup?.id !== id || popup.kind !== kind
  const lift = kind !== 'preview' ? size() + 14 : size() * dock().zoom + 14
  const x = Math.max(PAD, Math.min(innerWidth - w - PAD, r.left + r.width / 2 - w / 2)), y = pill.y + pill.h - INNER - FOOT - lift - h
  popup = { kind, id, rect: { x, y: Math.max(PAD, y), w, h } }
  hush()
  if (pop.innerHTML !== html) pop.innerHTML = html
  Object.assign(pop.style, { left: `${x}px`, top: `${popup.rect.y}px`, width: `${w}px`, height: `${h}px` })
  Object.assign(popCanvas.style, { left: `${x - PAD}px`, top: `${popup.rect.y - PAD}px`, width: `${w + PAD * 2}px`, height: `${h + PAD * 2}px` })
  root.classList.add('popped')
  root.classList.toggle('fresh', fresh)
  refresh()
  wake()
}
function closePop() {
  clearTimeout(popTimer)
  if (!popup) return
  if (popup.kind === 'preview') invoke('dock_preview', { slots: [] })
  popup = null
  root.classList.remove('popped')
  wake()
}

async function preview(id: string) {
  const list = (await invoke<Shot[]>('dock_windows', { id })).slice(0, 6)
  if (!list.length || drag?.moving || popup && popup.kind !== 'preview') return closePop()
  const H = 118, room = innerWidth - PAD * 2 - 20, sizes = list.map(s => Math.min(210, Math.max(110, H * s.w / s.h))), sum = sizes.reduce((a, b) => a + b + 18, 0)
  const k = Math.min(1, room / sum), widths = sizes.map(w => w * k), h = H + 52
  openPop('preview', id, list.map((s, i) => `<div class="shot" style="width:${widths[i] + 12}px"><button data-show="${s.id}" title="${escape(s.title)}"><span>${escape(s.title)}</span><i style="height:${H}px"></i></button><button class="x" data-close="${s.id}" aria-label="Fechar ${escape(s.title)}"><svg viewBox="0 0 12 12"><path d="M2 2l8 8M10 2l-8 8"/></svg></button></div>`).join(''), widths.reduce((a, b) => a + b + 18, 0) + 14, h)
  invoke('dock_preview', { slots: list.map((s, i) => { const r = pop.querySelectorAll('.shot i')[i].getBoundingClientRect(); return { id: s.id, area: { x: r.left, y: r.top, w: r.width, h: r.height } } }) })
}

const HIDE = { never: 'Sempre visível', over: 'Esconder com janela por cima', away: 'Mostrar só com o mouse na borda' }
async function menu(id: string) {
  const cell = cells.find(c => c.id === id), rows: string[] = [], row = (action: string, label: string, value = '', on = false) => rows.push(`<button data-menu="${action}" data-value="${value}">${on ? '<svg viewBox="0 0 12 12"><path d="M2 6.5l2.6 2.6L10 3.4"/></svg>' : ''}<span>${escape(label)}</span></button>`)
  if (cell?.kind === 'app') {
    const item = cell.item!, list = item.windows.length ? await invoke<Shot[]>('dock_windows', { id }) : []
    list.slice(0, 7).forEach(s => row('show', s.title, String(s.id)))
    if (list.length) rows.push('<hr>')
    row('new', item.windows.length ? 'Nova janela' : 'Abrir')
    if (id !== 'mywindows') row('admin', 'Abrir como administrador')
    else row('brain', 'Abrir o cérebro')
    row('pin', item.pinned ? 'Tirar da barra' : 'Fixar na barra')
    if (list.length) row('close', list.length > 1 ? 'Fechar todas as janelas' : 'Fechar janela')
  } else if (cell?.kind === 'trash') {
    row('trash', 'Abrir', 'open')
    if (trashed) row('trash', 'Esvaziar lixeira', 'empty')
  } else {
    for (const [k, label] of Object.entries(HIDE)) row('hide', label, k, k === dock().hide)
    rows.push('<hr>')
    row('settings', 'Ajustes da barra')
  }
  if (popup?.kind === 'preview') closePop()
  const lines = rows.filter(r => r !== '<hr>').length
  openPop('menu', cell && cell.kind !== 'line' ? id : '#start', `<div class="menu">${rows.join('')}</div>`, 246, lines * 32 + (rows.length - lines) * 11 + 14)
}

const sheet = (view: string, x: number) => invoke('sheet_open', { view, x }).catch(e => console.warn(e))

/** Ícones da bandeja: a mesma lista que os programas entregam à barra do Windows. */
const faces = new Map<string, string>()
async function tray() {
  const list = await invoke<{ key: string; tip: string; stamp: number }[]>('tray_items'), alive = new Set(list.map(i => `${i.key}|${i.stamp}`))
  for (const k of faces.keys()) if (!alive.has(k)) faces.delete(k)
  await Promise.all(list.filter(i => !faces.has(`${i.key}|${i.stamp}`)).map(async i => {
    try {
      const data = await invoke<ArrayBuffer>('tray_icon', { key: i.key }), [w, h] = new Uint32Array(data, 0, 2), c = document.createElement('canvas')
      c.width = w
      c.height = h
      c.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(data, 8), w, h), 0, 0)
      faces.set(`${i.key}|${i.stamp}`, c.toDataURL())
    } catch { /* o programa fechou no meio do caminho */ }
  }))
  const icons = list.filter(i => faces.has(`${i.key}|${i.stamp}`)), across = Math.max(5, Math.min(7, icons.length)), rows = Math.ceil(icons.length / across)
  const grid = icons.length ? `<div class="icons" style="grid-template-columns: repeat(${across}, 42px)">${icons.map(i => `<button data-tray="${escape(i.key)}" title="${escape(i.tip)}" aria-label="${escape(i.tip || 'Ícone da bandeja')}"><img src="${faces.get(`${i.key}|${i.stamp}`)}" alt=""></button>`).join('')}</div>` : '<p>Nenhum programa na bandeja.</p>'
  openPop('tray', '#tray', `<div class="tray">${grid}<div class="ends"><button data-sheet="notes">Notificações</button><button data-sheet="controls">Controles</button></div></div>`, across * 42 + 22, (rows ? rows * 42 : 32) + 64)
}
function tap(key: string, right: boolean, double = false) {
  invoke('tray_click', { key, right, double }).catch(e => console.warn(e))
  if (!double) setTimeout(closePop, 350)
}
pop.addEventListener('dblclick', e => { const b = (e.target as Element).closest<HTMLElement>('[data-tray]'); if (b) tap(b.dataset.tray!, false, true) })

const trash = (action: string) => invoke('trash_act', { action }).catch(e => console.warn(e))
const setPins = (pins: string[]) => updateConfig({ dock: { pins } })
pop.addEventListener('click', e => {
  const b = (e.target as Element).closest<HTMLElement>('button')
  if (!b || !popup) return
  if (b.dataset.tray) return tap(b.dataset.tray, false)
  if (b.dataset.sheet) { const { x, w } = popup.rect; closePop(); return void sheet(b.dataset.sheet, x + w / 2) }
  const { id } = popup, { show, close, menu: name, value } = b.dataset
  if (show) { act(id, 'show', +show); return closePop() }
  if (close) return void act(id, 'close', +close)
  closePop()
  if (name === 'show') act(id, 'show', +value!)
  else if (name === 'new') launch(id, 'new')
  else if (name === 'admin') act(id, 'admin')
  else if (name === 'close') act(id, 'close')
  else if (name === 'trash') trash(value!)
  else if (name === 'settings') openPanel()
  else if (name === 'brain') openBrain()
  else if (name === 'hide') updateConfig({ dock: { hide: value } })
  else if (name === 'pin') { const pins = dock().pins ?? []; setPins(pins.includes(id) ? pins.filter(p => p !== id) : [...pins, id]) }
})

/* Mouse */

function launch(id: string, action = 'click') {
  const cell = cells.find(c => c.id === id)
  if (cell?.kind === 'app' && (action === 'new' || !cell.item!.windows.length)) {
    // Salta até a janela aparecer, ou desiste depois de um tempo.
    const mark = cell.opening = performance.now()
    cell.el.classList.add('opening')
    setTimeout(() => { if (cell.opening === mark) { cell.opening = 0; cell.el.classList.remove('opening'); wake() } }, action === 'new' ? 1500 : 9000)
    wake()
  }
  act(id, action)
}

let hover = ''
function point(id: string) {
  if (hover === id) return
  hover = id
  clearTimeout(tipTimer)
  if (!id) return hush()
  if (popup && popup.kind !== 'preview') return
  const open = cells.find(c => c.id === id)?.item?.windows.length
  say(id)
  if (popup && popup.id !== id && !open) closePop()
  if (open) tipTimer = window.setTimeout(() => { if (hover === id && !drag) preview(id) }, popup ? 90 : 420)
}

function leave() {
  over = false
  point('')
  if (popup) { clearTimeout(popTimer); popTimer = window.setTimeout(closePop, popup.kind === 'preview' ? 260 : 700) }
  setTimeout(wake, 0)
}

addEventListener('pointermove', e => {
  if (drag) return pull(e)
  const inside = !!(e.target as Element).closest('.cell') || e.clientY >= pill.y - 6 && e.clientX > pill.x && e.clientX < pill.x + pill.w
  const inPop = !!popup && e.clientX >= popup.rect.x - 8 && e.clientX <= popup.rect.x + popup.rect.w + 8 && e.clientY >= popup.rect.y - 8 && e.clientY < pill.y
  if (inside || inPop) clearTimeout(popTimer)
  if (inPop && !inside) { over = false; hover = popup!.id; clearTimeout(tipTimer); wake(); return }
  if (!inside) { if (over || hover) leave(); return }
  over = true
  mouse = e.clientX
  point((e.target as Element).closest<HTMLElement>('.cell')?.dataset.id ?? '')
  wake()
})
document.documentElement.addEventListener('pointerleave', () => { if (!drag) leave() })

card.addEventListener('pointerdown', e => {
  const el = (e.target as Element).closest<HTMLElement>('.is-app'), cell = cells.find(c => c.el === el)
  if (e.button || !cell) return
  drag = { cell, x: e.clientX, y: e.clientY, dx: e.clientX - cell.el.getBoundingClientRect().left, moving: false, out: false }
})

function pull(e: PointerEvent) {
  const d = drag!
  if (!e.buttons) return release(false)
  if (!d.moving) {
    if (Math.hypot(e.clientX - d.x, e.clientY - d.y) < 7) return
    d.moving = true
    d.dx = size() / 2 + GAP / 2
    closePop()
    point('')
    d.cell.el.classList.add('held')
  }
  d.x = e.clientX
  d.y = e.clientY
  // Puxar para cima tira da barra, como no Mac.
  d.out = !!d.cell.item?.pinned && pill.y - e.clientY > size() * 1.6
  tip.textContent = 'Soltar para tirar'
  if (d.out) { tip.dataset.id = d.cell.id } else hush()
  const rest = cells.filter(c => c !== d.cell), widths = slots(rest).map(s => s.w), sum = widths.reduce((a, b) => a + b, 0) + size() + GAP
  const first = 1, end = rest.findIndex(c => c.id === '#edge')
  const at = Math.max(first, Math.min(end, dropAt(widths, innerWidth / 2 - sum / 2, e.clientX - size() / 2)))
  if (cells.indexOf(d.cell) !== at) { rest.splice(at, 0, d.cell); cells = rest; ease() }
  wake()
}

function release(keep: boolean) {
  const d = drag
  drag = null
  if (!d?.moving) return
  dropped = true
  setTimeout(() => { dropped = false })
  d.cell.el.classList.remove('held')
  hush()
  const apps = cells.filter(c => c.kind === 'app' && !c.gone), at = apps.indexOf(d.cell), pinned = (c?: Cell) => !!c?.item?.pinned
  if (keep) {
    // Solto entre os fixados, fica fixado; depois da linha, volta a ser só um app aberto.
    const line = cells.findIndex(c => c.id === '#line'), before = line < 0 ? pinned(d.cell) || pinned(apps[at + 1]) : cells.indexOf(d.cell) < line
    const pins = apps.filter(c => c === d.cell ? before && !d.out : pinned(c)).map(c => c.id)
    items = apps.map(c => ({ ...c.item!, pinned: pins.includes(c.id) }))
    if (d.out && !d.cell.item!.windows.length) items = items.filter(i => i.id !== d.cell.id)
    setPins(pins)
  }
  over = false
  sync()
}
addEventListener('pointerup', () => release(true))
addEventListener('pointercancel', () => release(false))

card.addEventListener('click', e => {
  const id = (e.target as Element).closest<HTMLElement>('.cell')?.dataset.id
  if (!id || dropped) return
  const again = popup?.kind === 'tray' && id === '#tray'
  closePop()
  if (again) return
  const middle = pill.x + pill.w / 2
  if (id === '#start') sheet('apps', middle)
  else if (id === '#tray') tray()
  else if (id === '#trash') trash('open')
  else if (!id.startsWith('#')) launch(id)
})
card.addEventListener('auxclick', e => {
  const id = (e.target as Element).closest<HTMLElement>('.is-app')?.dataset.id
  if (e.button === 1 && id) launch(id, 'new')
})
addEventListener('contextmenu', e => {
  e.preventDefault()
  const icon = (e.target as Element).closest<HTMLElement>('[data-tray]')
  if (icon) tap(icon.dataset.tray!, true)
  if (!pop.contains(e.target as Node)) menu((e.target as Element).closest<HTMLElement>('.cell')?.dataset.id ?? '#start')
})

/* Fundo do vidro: papel de parede quando livre, a tela só quando há algo atrás */

let fresh = true, onWall = false, blind = false, frost = -1, rest = 0, streak = 0, wakeUp = () => {}
const refresh = () => { fresh = true; wakeUp() }
function setBack(list: Backdrop[]) { glass.setBackdrops(list); popGlass.setBackdrops(list); wake() }
async function follow() {
  while (true) {
    const live = (place.covered || !!popup) && !blind && hid < 1
    if (!live) {
      if (!onWall && !place.covered || fresh && !place.covered) { onWall = true; fresh = false; setBack(await loadBackdrops(frost)) }
      await Promise.race([new Promise<void>(r => { wakeUp = r }), new Promise(r => setTimeout(r, place.covered ? 120 : 60_000))])
      continue
    }
    try {
      const force = fresh || onWall
      fresh = onWall = false
      const next = await loadBehind(frost, force)
      streak = next ? streak + 1 : 0
      rest = next ? streak > 20 ? 110 : 50 : Math.min(400, rest + 50)
      if (next) setBack([next])
    } catch (e) {
      console.warn('sem fundo ao vivo, usando o papel de parede', e)
      blind = true
      place.covered = false
      continue
    }
    await new Promise(r => setTimeout(r, rest))
  }
}

async function apply(next: Config) {
  const before = config?.dock
  config = next
  if (!dock().enabled) return
  const { id, frost: soft } = look()
  for (const el of [root, pop]) Object.assign(el.dataset, { theme: next.theme, material: id, clear: next.glass < .4 })
  root.style.setProperty('--size', `${size()}px`)
  root.style.setProperty('--zoom', String(dock().zoom))
  if (soft !== frost) { frost = soft; refresh() }
  if (before && (before.size !== dock().size || before.zoom !== dock().zoom)) cells.forEach(paintIcon)
  ease()
}



origin = await win.outerPosition()
win.onMoved(e => { origin = e.payload; refresh(); wake() })
addEventListener('resize', ease)
listen('wallpaper', refresh)
listen<Item[]>('dock', e => { if (!drag?.moving) { items = e.payload; sync() } })
win.listen<typeof place>('dock-place', e => { place = e.payload; refresh(); if (!place.near) setTimeout(wake, 500); wake() })
listen('tray', () => { if (popup?.kind === 'tray') tray() })
config = await getConfig()
await apply(config)
items = await invoke<Item[]>('dock_items')
sync()
invoke<number>('trash_count').then(n => setTrash(n, false))
listen<number>('trash', e => setTrash(e.payload))
onConfig(apply)
follow()
