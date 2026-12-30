import { invoke } from '@tauri-apps/api/core'
import { emitTo, listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { agentReady, closeWindow, fit, getConfig, onConfig, openEdit, type Config } from './core/api'
import { Glass } from './core/glass'
import { loadBackdrops, loadBehind } from './core/wallpaper'
import { fillPanel, renderPanel, startPanel } from './panel'
import { renderEdit, startEdit } from './panel/edit'
import { resolve } from './themes'
import { fillSheet, renderSheet, startSheet } from './island/sheet'
import { designOf, kinds } from './widgets'
import { renderBrain, startBrain } from './brain'
import { ask, talk } from './widgets/ask'

/** Folga transparente em volta do cartão, onde cai a sombra. */
const MARGIN = 14
const TOOLS = `<div class="tools"><button data-tool="settings" title="Ajustes" aria-label="Ajustes"><svg viewBox="0 0 16 16"><path d="M2 5h6M12 5h2M2 11h2M8 11h6"/><circle cx="10" cy="5" r="2"/><circle cx="6" cy="11" r="2"/></svg></button></div>`

const win = getCurrentWindow(), label = win.label
/** Seis telas no mesmo código: o painel, o cérebro, a conversa do mascote, a folha da ilha, os ajustes de um widget e o próprio widget. */
const isPanel = label === 'panel', isAgent = label === 'agent', isSheet = label === 'sheet', isBrain = label === 'brain', isEdit = label.startsWith('edit-'), isWidget = !isPanel && !isBrain && !isEdit && !isAgent && !isSheet
const id = isEdit ? label.slice(5) : label
const card = document.getElementById('card')!, root = document.documentElement
const glass = new Glass(document.getElementById('glass') as HTMLCanvasElement, tone => { root.dataset.tone = tone })
let config: Config, position = { x: 0, y: 0 }, frost = -1, queued = false, full = false

// Toda janela segue a aparência marcada no painel; só um widget pode ter material próprio.
const look = () => resolve(config.theme, isWidget && config.widgets[id].material || isSheet && config.island.material || config.material, config.glass)

/** Um widget da altura de uma barra vira pílula. */
const corner = (radius: number) => isWidget && innerHeight - MARGIN * 2 <= 64 ? (innerHeight - MARGIN * 2) / 2 : radius

function paint() {
  if (queued) return
  queued = true
  requestAnimationFrame(() => { queued = false; const { theme, material } = look(); const radius = corner(theme.radius); glass.draw(radius === theme.radius ? material : { ...material, depth: 14 }, position, radius, full ? -40 : MARGIN) })
}

/** Em tela cheia o vidro passa das beiradas do monitor: sem margem, sem canto e sem fio de luz. */
async function expand() {
  full = await invoke<boolean>('full_window')
  root.toggleAttribute('data-full', full)
  root.style.setProperty('--margin', `${full ? 0 : MARGIN}px`)
  root.style.setProperty('--radius', `${full ? 0 : corner(look().theme.radius)}px`)
  paint()
  card.querySelector('[data-action="full"]')?.setAttribute('aria-pressed', String(full))
}

/** Numa janela grande, recapturar o fundo a cada quadro pesa: com movimento contínuo atrás, bastam poucas vezes por segundo. */
const slow = () => innerWidth * innerHeight > 6e5 ? 300 : 80

/** Painel e ajustes flutuam sobre outros apps, então o vidro deles acompanha o que está atrás. */
let live = !isWidget, fresh = true, rest = 0, streak = 0
async function follow() {
  while (live) {
    const started = performance.now()
    if ((isAgent || isSheet) && !await win.isVisible()) { await new Promise(r => setTimeout(r, 200)); fresh = true; continue }
    if (!document.hidden) {
      try {
        const force = fresh
        fresh = false
        const next = await loadBehind(frost, force)
        // Parado, olha cada vez menos; no primeiro movimento volta ao ritmo cheio.
        streak = next ? streak + 1 : 0
        // Com um vídeo atrás, o vidro borrado não precisa do ritmo inteiro.
        rest = next ? streak > (slow() > 80 ? 8 : 60) ? slow() : 33 : Math.min(slow() > 80 ? 400 : 250, rest + 25)
        if (next) { glass.setBackdrops([next]); paint() }
      } catch (e) {
        console.warn('sem fundo ao vivo, usando o papel de parede', e)
        live = false
        await reloadWallpaper()
      }
    }
    await new Promise(r => setTimeout(r, Math.max(8, rest - (performance.now() - started))))
  }
}

async function reloadWallpaper() {
  frost = look().frost
  if (live) { fresh = true; return }
  glass.setBackdrops(await loadBackdrops(frost))
  paint()
}

const kind = () => kinds[config.widgets[id].kind]
const design = () => designOf(kind(), config.widgets[id].design)

/** A folha tem a altura do conteúdo, até onde a tela deixa. */
let tall = 0
async function grow() {
  const h = Math.min((card.firstElementChild as HTMLElement).scrollHeight + 36 + MARGIN * 2, screen.availHeight - 80)
  const w = card.querySelector('[data-sheet="apps"]') ? 588 : 398
  if (h !== tall || w !== innerWidth) await fit(w, tall = h)
}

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
  if (isAgent) ask.after!(card)
  if (isSheet) fillSheet(card)
  if (isPanel) fillPanel(card, config)
}

function paintCard() {
  const html = isPanel ? renderPanel(config) : isBrain ? renderBrain() : isAgent ? ask.render('agente') : isSheet ? renderSheet(config) : isEdit ? renderEdit(id, config) : kind().render(design()) + (kind().tools === false ? '' : TOOLS)
  if (html === shown) return
  shown = html
  const top = card.querySelector('.scroll')?.scrollTop ?? 0
  const active = document.activeElement as HTMLElement | null
  const focus = active?.dataset.action ? `[data-action="${active.dataset.action}"][data-value="${active.dataset.value ?? ''}"]` : active?.dataset.tool ? `[data-tool="${active.dataset.tool}"]` : ''
  // Campo de busca continua o mesmo elemento, sem perder o texto nem o cursor.
  const kept = card.querySelector<HTMLElement>('[data-keep]'), typing = kept === active
  card.innerHTML = html
  const slot = kept && card.querySelector(`[data-keep="${kept.dataset.keep}"]`)
  if (slot) { slot.replaceWith(kept); if (typing) kept.focus() }
  const scroll = card.querySelector('.scroll')
  if (scroll) scroll.scrollTop = top
  if (focus) card.querySelector<HTMLElement>(focus)?.focus({ focusVisible: false } as FocusOptions)
}

async function apply(next: Config) {
  if (!isPanel && !isBrain && !isAgent && !isSheet && !(id in next.widgets)) return
  config = next
  const { theme, id: material, frost: soft } = look()
  Object.assign(root.dataset, { theme: config.theme, material, clear: config.glass < .4 })
  root.style.setProperty('--radius', `${full ? 0 : corner(theme.radius)}px`)
  root.style.setProperty('--margin', `${full ? 0 : MARGIN}px`)
  if (isAgent) ask.configure!({ model: 'opus', place: next.agent.place })
  if (isWidget) {
    kind().configure?.(config.widgets[id].options, config)
    await measure()
  }
  render()
  if (isSheet) await grow()
  // A altura dos ajustes depende de quantas opções o widget tem.
  if (isEdit) await fit(innerWidth, (card.firstElementChild as HTMLElement).offsetHeight + 36 + MARGIN * 2)
  if (soft !== frost) await reloadWallpaper()
  paint()
}

card.addEventListener('mousedown', e => {
  if (e.button !== 0 || (e.target as Element).closest('button, input, textarea, .scroll')) return
  if ((isPanel || isBrain) && e.detail === 2) expand()
  else if (!full) win.startDragging()
})
addEventListener('contextmenu', e => { e.preventDefault(); if (isWidget) openEdit(id) })
addEventListener('resize', () => { root.style.setProperty('--radius', `${full ? 0 : corner(look().theme.radius)}px`); paint() })
addEventListener('keydown', e => {
  if (e.key === 'F11' && (isPanel || isBrain)) { e.preventDefault(); expand() }
  if (e.key === 'Escape') full ? expand() : closeWindow()
})
if (isPanel || isBrain) card.addEventListener('click', e => { if ((e.target as Element).closest('[data-action="full"]')) expand() })

position = await win.outerPosition()
win.onMoved(e => { position = e.payload; rest = streak = 0; paint() })
listen('wallpaper', reloadWallpaper)
onConfig(apply)
await apply(await getConfig())
if (isWidget) {
  kind().start(draw)
  // O painel pede uma cópia do que está na tela para mostrar na lista.
  listen('preview-ask', () => emitTo('panel', 'preview', { id, html: kind().render(design()) }))
  card.addEventListener('click', e => {
    const tool = (e.target as Element).closest<HTMLElement>('[data-tool]')?.dataset.tool
    if (tool === 'settings') openEdit(id)
  })
} else {
  if (isPanel) startPanel(card, () => config, render)
  else if (isBrain) startBrain(card)
  else if (isAgent) {
    ask.start(render)
    agentReady().then(spoken => { if (spoken) talk() })
    addEventListener('focus', () => card.querySelector('textarea')?.focus())
  }
  else if (isSheet) startSheet(card, () => config, render, () => grow().then(() => invoke('sheet_ready')))
  else startEdit(id, card, () => config, () => { apply(config) })
  follow()
}
