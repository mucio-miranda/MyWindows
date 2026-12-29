import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './style.css'
import { closeWindow, fit, getConfig, onConfig, openEdit, updateConfig, type Config } from './core/api'
import { Glass } from './core/glass'
import { loadBackdrops, loadBehind } from './core/wallpaper'
import { renderPanel, startPanel } from './panel'
import { renderEdit, startEdit } from './panel/edit'
import { resolve } from './themes'
import { designOf, kinds } from './widgets'

/** Folga transparente em volta do cartão, onde cai a sombra. */
const MARGIN = 14
const TOOLS = `<div class="tools"><button data-tool="design" title="Trocar design" aria-label="Trocar design"><svg viewBox="0 0 16 16"><path d="M13 6a5.2 5.2 0 0 0-9.6-1.2M3 10a5.2 5.2 0 0 0 9.6 1.2M3 2v3h3M13 14v-3h-3"/></svg></button><button data-tool="settings" title="Ajustes" aria-label="Ajustes"><svg viewBox="0 0 16 16"><path d="M2 5h6M12 5h2M2 11h2M8 11h6"/><circle cx="10" cy="5" r="2"/><circle cx="6" cy="11" r="2"/></svg></button></div>`

const win = getCurrentWindow(), label = win.label
/** Três telas no mesmo código: o painel, os ajustes de um widget e o próprio widget. */
const isPanel = label === 'panel', isEdit = label.startsWith('edit-'), isWidget = !isPanel && !isEdit
const id = isEdit ? label.slice(5) : label
const card = document.getElementById('card')!, root = document.documentElement
const glass = new Glass(document.getElementById('glass') as HTMLCanvasElement)
let config: Config, position = { x: 0, y: 0 }, frost = -1, queued = false

// Os ajustes são texto denso: no transparente, usam o vidro próprio para painéis.
const look = () => {
  const found = resolve(config.theme, isWidget && config.widgets[id].material || config.material), first = Object.keys(found.theme.materials)[0]
  return !isWidget && found.id === first ? { ...found, id: 'dark', material: found.theme.panel } : found
}

function paint() {
  if (queued) return
  queued = true
  requestAnimationFrame(() => { queued = false; const { theme, material } = look(); glass.draw(material, position, theme.radius, MARGIN) })
}

/** Painel e ajustes flutuam sobre outros apps, então o vidro deles acompanha o que está atrás. */
let live = !isWidget, fresh = true
async function follow() {
  while (live) {
    const started = performance.now()
    if (!document.hidden) {
      try {
        const force = fresh
        fresh = false
        const next = await loadBehind(frost, force)
        if (next) { glass.setBackdrops([next]); paint() }
      } catch (e) {
        console.warn('sem fundo ao vivo, usando o papel de parede', e)
        live = false
        await reloadWallpaper()
      }
    }
    await new Promise(r => setTimeout(r, Math.max(8, 33 - (performance.now() - started))))
  }
}

async function reloadWallpaper() {
  frost = look().material.frost
  if (live) { fresh = true; return }
  glass.setBackdrops(await loadBackdrops(frost))
  paint()
}

const kind = () => kinds[config.widgets[id].kind]
const design = () => designOf(kind(), config.widgets[id].design)

let shown = '', dims = ''
/** O tamanho depende do design, das opções e, em alguns widgets, do que está aberto. */
async function measure() {
  const [w, h] = kind().designs[design()].size(config.widgets[id].options)
  if (dims === (dims = `${w}x${h}`)) return
  await fit(w + MARGIN * 2, h + MARGIN * 2)
}

function draw() {
  render()
  measure()
}

function render() {
  paintCard()
  if (isWidget) kind().after?.(card)
}

function paintCard() {
  const html = isPanel ? renderPanel(config) : isEdit ? renderEdit(id, config) : kind().render(design()) + TOOLS
  if (html === shown) return
  shown = html
  const top = card.querySelector('.scroll')?.scrollTop ?? 0
  const active = document.activeElement as HTMLElement | null
  const focus = active?.dataset.action ? `[data-action="${active.dataset.action}"][data-value="${active.dataset.value ?? ''}"]` : active?.dataset.tool ? `[data-tool="${active.dataset.tool}"]` : ''
  card.innerHTML = html
  const scroll = card.querySelector('.scroll')
  if (scroll) scroll.scrollTop = top
  if (focus) card.querySelector<HTMLElement>(focus)?.focus({ focusVisible: false } as FocusOptions)
}

async function apply(next: Config) {
  if (!isPanel && !(id in next.widgets)) return
  config = next
  const { theme, id: material, material: m } = look()
  Object.assign(root.dataset, { theme: config.theme, material })
  root.style.setProperty('--radius', `${theme.radius}px`)
  root.style.setProperty('--margin', `${MARGIN}px`)
  if (isWidget) {
    kind().configure?.(config.widgets[id].options)
    await measure()
  }
  render()
  // A altura dos ajustes depende de quantas opções o widget tem.
  if (isEdit) await fit(innerWidth, (card.firstElementChild as HTMLElement).offsetHeight + 36 + MARGIN * 2)
  if (m.frost !== frost) await reloadWallpaper()
  paint()
}

card.addEventListener('mousedown', e => {
  if (e.button === 0 && !(e.target as Element).closest('button, textarea, .scroll')) win.startDragging()
})
addEventListener('contextmenu', e => { e.preventDefault(); if (isWidget) openEdit(id) })
addEventListener('resize', paint)
addEventListener('keydown', e => { if (e.key === 'Escape') closeWindow() })

position = await win.outerPosition()
win.onMoved(e => { position = e.payload; paint() })
listen('wallpaper', reloadWallpaper)
onConfig(apply)
await apply(await getConfig())
if (isWidget) {
  kind().start(draw)
  card.addEventListener('click', e => {
    const tool = (e.target as Element).closest<HTMLElement>('[data-tool]')?.dataset.tool
    if (tool === 'settings') openEdit(id)
    if (tool === 'design') {
      const all = Object.keys(kind().designs)
      updateConfig({ widgets: { [id]: { design: all[(all.indexOf(design()) + 1) % all.length] } } })
    }
  })
} else {
  if (isPanel) startPanel(card, () => config, render)
  else startEdit(id, card, () => config)
  follow()
}
