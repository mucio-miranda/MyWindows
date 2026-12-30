import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { getConfig, onConfig, updateConfig, type Config } from '../core/api'
import { Glass } from '../core/glass'
import { loadBackdrops, loadBehind } from '../core/wallpaper'
import { resolve } from '../themes'
import { GEAR, items, split, type Data, setLogo } from './items'
import { mascot, wake } from './mascot'
import './island.css'

/** `lift` vai de 0, encostada na borda da tela, a 1, solta. `fx` e `fy` são o centro do mascote. */
interface Box { x: number; y: number; w: number; h: number; r: number; fx: number; fy: number; lift: number }
interface State extends Data { covered?: boolean; full?: boolean; hover?: boolean; sheet?: string | null; room?: number; right?: boolean; out?: boolean; near?: boolean }

/** Folga para a sombra. Recolhida, a cápsula encosta no topo e só a parte de baixo aparece. */
const PAD = 14, TOP = 8, HEIGHT = 40, NOTCH = { w: 46, h: 28 }, TUCK = 20
/** Encaixada no topo de um app. */
const FIT = 30

const win = getCurrentWindow(), root = document.documentElement
const canvas = document.getElementById('glass') as HTMLCanvasElement, card = document.getElementById('card')!
const glass = new Glass(canvas, tone => { root.dataset.tone = tone }), still = matchMedia('(prefers-reduced-motion: reduce)')
root.classList.add('is-island')
card.innerHTML = `<div class="items"><span class="side" data-side="0"></span><span class="slot"></span><span class="side" data-side="1"></span></div>${mascot}`
const strip = card.querySelector<HTMLElement>('.items')!, slot = card.querySelector<HTMLElement>('.slot')!, face = card.querySelector<HTMLElement>('.mascot')!
const sides = [...card.querySelectorAll<HTMLElement>('.side')]

let config: Config, state: State = {}, peek = false, timer = 0, frost = -1
let box: Box, goal: Box | undefined, whole: Box | undefined, frame = 0, origin = { x: 0, y: 0 }

const look = () => resolve(config.theme, config.island.material || config.material, config.glass)
const square = () => config.island.design === 'square'
/** Cabe no trecho livre da barra de título do app que está por cima. */
const fitted = () => !(bare && peek) && !square() && config.island.mode === 'fit' && !!state.covered && !!state.room
const small = () => config.island.mode === 'small' || config.island.mode !== 'open' && !!state.covered && !fitted()
/** No encaixe só coube o mascote: parar o mouse nele abre a ilha inteira. */
let bare = false
const closed = () => small() && !peek && !state.sheet

/** Lugar da cápsula aberta, medido pelo conteúdo. */
function wide(): Box {
  const w = strip.offsetWidth, h = strip.offsetHeight, fx = slot.offsetLeft + slot.offsetWidth / 2
  if (square()) return { x: state.right === false ? TOP : innerWidth - w - TOP, y: (innerHeight - h) / 2, w, h, r: 30, fx, fy: slot.offsetTop + slot.offsetHeight / 2, lift: 1 }
  // Aberta perto do canto da tela, ela recua para caber.
  const end = (screen as Screen & { availLeft: number }).availLeft + screen.width - origin.x / devicePixelRatio - TOP
  return { x: Math.max(0, Math.min((innerWidth - w) / 2, end - w)), y: TOP, w, h: HEIGHT, r: HEIGHT / 2, fx, fy: HEIGHT / 2, lift: 1 }
}
function notch(): Box {
  if (!square()) return { x: (innerWidth - NOTCH.w) / 2, y: -TUCK, w: NOTCH.w, h: NOTCH.h + TUCK, r: 16, fx: NOTCH.w / 2, fy: TUCK + NOTCH.h / 2, lift: 0 }
  const left = state.right === false, w = NOTCH.h + 4 + TUCK
  return { x: left ? -TUCK : innerWidth - w + TUCK, y: (innerHeight - NOTCH.w) / 2, w, h: NOTCH.w, r: 16, fx: left ? TUCK + (w - TUCK) / 2 : (w - TUCK) / 2, fy: NOTCH.w / 2, lift: 0 }
}
/** Encaixada, mostra só o que couber no trecho livre. O relógio é o último a sair. */
function fit(): Box {
  const [left, right] = sides.map(s => [...s.children] as HTMLElement[])
  const out = [...right.reverse(), ...left].sort((a, b) => +(a.dataset.item === 'clock') - +(b.dataset.item === 'clock'))
  strip.classList.toggle('tight', strip.offsetWidth > state.room!)
  for (const el of out) { if (strip.offsetWidth <= state.room!) break; el.hidden = true }
  bare = out.every(el => el.hidden)
  const w = strip.offsetWidth
  return { x: (innerWidth - w) / 2, y: -TUCK, w, h: FIT + TUCK, r: 14, fx: slot.offsetLeft + slot.offsetWidth / 2, fy: TUCK + FIT / 2, lift: 0 }
}

/** Conta ao Windows qual parte da janela é da ilha; o resto deixa o clique passar. */
function claim(b: Box) {
  const top = Math.max(0, b.y), h = b.y + b.h - top, x = Math.max(0, b.x), width = Math.min(innerWidth, b.x + b.w) - x, w = whole!
  invoke('island_shape', { shape: { now: { x, y: top, w: width, h }, wide: { x: w.x, y: w.y, w: w.w, h: w.h }, pad: b.lift ? PAD : 0, face: [b.x + b.fx, b.y + b.fy] } })
}

function place() {
  const { x, y, w, h, r, fx, fy, lift } = box
  const left = Math.round(x - PAD), top = Math.round(y - PAD), k = devicePixelRatio
  Object.assign(canvas.style, { left: `${left}px`, top: `${top}px`, width: `${w + PAD * 2}px`, height: `${h + PAD * 2}px` })
  Object.assign(card.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px`, borderRadius: `${r}px` })
  face.style.transform = `translate(${Math.round(fx) - 20}px, ${Math.round(fy) - 20}px)`
  const m = look().material
  // O material é o dos widgets; só a lente é mais rasa, para caber em 40 pontos.
  // Recolhida, a janela é cortada rente à bolha, e uma sombra apareceria como um quadrado nos cantos.
  glass.draw({ ...m, depth: 12, shadow: lift }, { x: origin.x + left * k, y: origin.y + top * k }, r, PAD, [w + PAD * 2, h + PAD * 2])
}

/** Leva a cápsula até a forma nova. A área de clique cresce antes e só encolhe no fim. */
function settle() {
  // A medida inteira é a que diz ao Windows se há um app por cima, mesmo com ela encaixada.
  root.classList.remove('fit')
  strip.classList.remove('tight')
  sides.forEach(s => [...s.children].forEach(c => { (c as HTMLElement).hidden = false }))
  const was = whole
  whole = wide()
  root.classList.toggle('fit', fitted())
  const next = closed() ? notch() : fitted() ? fit() : whole
  root.classList.toggle('closed', closed())
  const same = (a: Box | undefined, b: Box) => !!a && (['x', 'y', 'w', 'h', 'fx', 'fy'] as const).every(k => Math.abs(a[k] - b[k]) < .5)
  if (same(goal, next) && same(was, whole)) return
  goal = next
  cancelAnimationFrame(frame)
  const from = box ?? next, t0 = performance.now(), length = !box || still.matches ? 0 : 340
  if (next.w * next.h >= from.w * from.h || !box) claim(next)
  const step = (now: number) => {
    const t = length ? Math.min(1, Math.max(0, now - t0) / length) : 1, e = 1 - (1 - t) ** 4
    const mix = (k: keyof Box) => from[k] + (next[k] - from[k]) * e
    box = { x: mix('x'), y: mix('y'), w: mix('w'), h: mix('h'), r: mix('r'), fx: mix('fx'), fy: mix('fy'), lift: mix('lift') }
    place()
    if (t < 1) frame = requestAnimationFrame(step)
    else claim(next)
  }
  box ? frame = requestAnimationFrame(step) : step(t0)
}

const shown = ['', '']
let hold: { x: number; y: number; pet: boolean } | null = null, carried = false
function render() {
  // Com o botão pressionado nada é refeito, senão o clique se perde.
  if (hold) return
  const pin = small() ? ['open', 'Manter aberta', 'M4 6l4 4 4-4'] : [config.island.mode === 'open' && state.covered ? square() ? 'auto' : 'fit' : 'small', 'Recolher', 'M4 10l4-4 4 4']
  const html = split(config.island.items).map(keys => keys.map(k => { const inside = items[k].render(state); return inside && `<span class="cell" data-item="${k}">${inside}</span>` }).join(''))
  html[1] += `<button data-act="sheet" data-value="settings" title="Ajustes da ilha" aria-label="Ajustes da ilha">${GEAR}</button><button data-act="mode" data-value="${pin[0]}" title="${pin[1]}" aria-label="${pin[1]}"><svg viewBox="0 0 16 16"><path d="${pin[2]}"/></svg></button>`
  // Um item sozinho na última linha da quadrada ocupa a linha inteira.
  strip.classList.toggle('odd', html.join('').split('data-item="').slice(1).filter(k => !/^(clock|media)"/.test(k)).length % 2 === 1)
  html.forEach((h, i) => { if (h !== shown[i]) sides[i].innerHTML = shown[i] = h })
  card.querySelectorAll<HTMLElement>('[data-act="sheet"]').forEach(b => b.setAttribute('aria-expanded', String(b.dataset.value === state.sheet)))
  const tiles = strip.querySelectorAll<HTMLElement>('.cell:not([data-item="clock"], [data-item="media"])')
  tiles.forEach((t, i) => t.classList.toggle('last', i === tiles.length - 1))
  settle()
}

function hover(on: boolean) {
  clearTimeout(timer)
  // Passar reto a caminho de uma aba não abre; parar em cima, sim.
  if (on !== peek) timer = window.setTimeout(() => { peek = on; render() }, on ? 380 : 650)
}

let busy = 0
card.addEventListener('click', e => {
  const button = (e.target as Element).closest<HTMLElement>('[data-act]')
  if (!button) return
  if (button.dataset.act === 'sheet') {
    const r = button.getBoundingClientRect()
    return invoke('sheet_open', { view: button.dataset.value, x: r.left + r.width / 2 })
  }
  if (button.dataset.act !== 'mode') return invoke('island_act', { name: button.dataset.act, amount: 0 })
  peek = false
  clearTimeout(timer)
  updateConfig({ island: { mode: button.dataset.value } })
})
card.addEventListener('auxclick', e => { if (e.button === 1 && (e.target as Element).closest('[data-value="sound"]')) invoke('island_act', { name: 'mute', amount: 0 }) })
card.addEventListener('wheel', e => {
  if (closed()) return
  // Sobre a música, a roda muda só o volume dela.
  if ((e.target as Element).closest('[data-value="media"]') && state.media) return void invoke('island_act', { name: 'player', amount: e.deltaY < 0 ? 3 : -3 })
  if (!config.island.items.includes('volume')) return
  root.classList.add('turning')
  clearTimeout(busy)
  busy = window.setTimeout(() => { root.classList.remove('turning'); settle() }, 1400)
  invoke('island_act', { name: 'volume', amount: e.deltaY < 0 ? 2 : -2 })
  settle()
}, { passive: true })
addEventListener('contextmenu', e => { e.preventDefault(); invoke('sheet_open', { view: 'settings', x: innerWidth / 2 }) })
wake(face)
const TIP = face.title

/** Arrastar qualquer ponto da ilha, mesmo em cima de um item, leva ela para outro lugar. O mascote sai dela. */
card.addEventListener('pointerdown', e => { carried = false; if (!e.button) hold = { x: e.clientX, y: e.clientY, pet: !state.out && face.contains(e.target as Node) } })
const drop = () => { if (hold) { hold = null; setTimeout(render) } }
addEventListener('pointermove', e => {
  if (!hold) return
  if (!e.buttons) return drop()
  if (Math.hypot(e.clientX - hold.x, e.clientY - hold.y) < 7) return
  const { pet } = hold
  hold = null
  carried = true
  if (pet) invoke('pet_grab', { unread: face.classList.contains('unread'), grip: [0, 0] })
  else invoke('drag_spot')
})
addEventListener('pointerup', drop)
addEventListener('pointercancel', drop)
// Soltar a ilha não pode contar como clique no item que estava debaixo do mouse.
addEventListener('click', e => { if (carried && e.detail) { carried = false; e.stopImmediatePropagation(); e.preventDefault() } }, true)

async function apply(next: Config) {
  config = next
  const { theme, id, frost: soft } = look()
  root.classList.toggle('square', square())
  root.classList.toggle('left', square() && state.right === false)
  Object.assign(root.dataset, { theme: next.theme, material: id, clear: next.glass < .4 })
  root.style.setProperty('--radius', `${theme.radius}px`)
  if (soft !== frost) { frost = soft; refresh() }
  render()
  place()
}

async function loadLogo(id: string) {
  try {
    const data = await invoke<ArrayBuffer>('app_icon', { id }), [w, h] = new Uint32Array(data, 0, 2), c = document.createElement('canvas')
    c.width = w
    c.height = h
    c.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(data, 8), w, h), 0, 0)
    setLogo(c.toDataURL())
    render()
  } catch (e) { console.warn('ícone do Spotify', e) }
}

/** Se ele está em casa ou solto na tela. */
function lodge() {
  face.classList.toggle('away', !!state.out)
  face.classList.toggle('near', !!state.near)
  const name = state.out ? 'Chamar o Sherex de volta' : 'Falar com o Sherex'
  if (face.ariaLabel !== name) { face.ariaLabel = name; face.title = state.out ? name : TIP }
}

function take(change: State) {
  if (change.player) loadLogo(change.player)
  state = { ...state, ...change }
  root.classList.toggle('left', square() && state.right === false)
  lodge()
  if (change.hover !== undefined) hover(change.hover)
  if (change.covered !== undefined || change.full !== undefined) wakeUp()
  render()
}

/** Na área de trabalho o fundo é o papel de parede, igual aos widgets, e nada roda parado.
 *  Só com um app atrás a tela é lida: depressa enquanto muda, devagar quando está quieta. */
let fresh = true, onWall = false, blind = false, rest = 0, streak = 0, wakeUp = () => {}
async function follow() {
  while (true) {
    const live = !!state.covered && !state.full && !blind
    if (!live) {
      // Em tela cheia a ilha está escondida: só espera. Sem isso, carregava o papel de parede sem parar.
      if (!state.full && (!onWall || fresh)) {
        onWall = true
        fresh = false
        const wall = await loadBackdrops(frost)
        if (state.covered && !state.full && !blind) { fresh = true; continue }
        glass.setBackdrops(wall)
        place()
      }
      await new Promise<void>(r => wakeUp = r)
      continue
    }
    try {
      const force = fresh || onWall
      fresh = onWall = false
      const next = await loadBehind(frost, force)
      // Vídeo ou rolagem atrás: passada a novidade, metade do ritmo já parece contínuo no vidro borrado.
      streak = next ? streak + 1 : 0
      rest = next ? streak > 20 ? 110 : 50 : Math.min(400, rest + 50)
      if (next && state.covered) { glass.setBackdrops([next]); place() }
    } catch (e) {
      console.warn('sem fundo ao vivo, usando o papel de parede', e)
      blind = true
      continue
    }
    await new Promise(r => setTimeout(r, rest))
  }
}
const refresh = () => { fresh = true; wakeUp() }

origin = await win.outerPosition()
// O formato novo pede outro tamanho de janela.
addEventListener('resize', () => { goal = undefined; settle() })
win.onMoved(e => { origin = e.payload; refresh(); place() })
listen('wallpaper', refresh)
win.listen<State>('island', e => take(e.payload))
state = await invoke<State | null>('island_state') ?? {}
state.hover = false
lodge()
if (state.player) loadLogo(state.player)
config = await getConfig()
await document.fonts.ready
await apply(config)
onConfig(apply)
follow()
const tick = () => { if (config.island.items.includes('clock')) render(); setTimeout(tick, 1000 - Date.now() % 1000 + 5) }
tick()
