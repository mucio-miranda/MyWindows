import { getCurrentWindow } from '@tauri-apps/api/window'
import { css, image, styles, useStyle } from '../cursors'
import { addWidget, closeWindow, getAutostart, getCursors, openEdit, setAutostart, updateConfig, type Config, type WidgetConfig } from '../core/api'
import { choices, close, names, onAction, toggle } from '../core/form'
import { actAgent, renderAgent } from './agent'
import { emit, listen } from '@tauri-apps/api/event'
import { fillStage, startStage } from './glass'
import { startCity } from '../core/city'
import { actIsland, renderIsland } from './island'
import { startOrder } from './order'
import { actLive, renderLive, startLive } from './live'
import { actMods, renderMods, searchMods } from './mods'
import { themes } from '../themes'
import { designOf, kinds } from '../widgets'

/** O mesmo desenho de icon.svg, sem a margem. */
const LOGO = '<svg class="logo" viewBox="64 64 896 896" aria-hidden="true"><defs><linearGradient id="logo" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#4d8dff"/><stop offset="1" stop-color="#0a1d6e"/></linearGradient></defs><rect x="64" y="64" width="896" height="896" rx="212" fill="url(#logo)"/><g fill="#fff"><rect x="228" y="228" width="266" height="266" rx="80" fill-opacity=".95"/><rect x="530" y="228" width="266" height="266" rx="80" fill-opacity=".42"/><rect x="228" y="530" width="568" height="266" rx="80" fill-opacity=".42"/></g></svg>'

interface Section { name: string; icon: string; render(c: Config): string }

let section = 'widgets', gallery = false, autostart = false
let cursor = '', applying = '', failure = ''
let removed: { id: string; widget: WidgetConfig } | null = null

const plus = '<svg viewBox="0 0 12 12"><path d="M6 1v10M1 6h10"/></svg>'

const frame = (key: string, name: string, w: number, h: number, inside = '') => `<span class="frame" style="width:${w * .68}px;height:${h * .68}px"><span class="preview" ${key} inert style="width:${w}px;height:${h}px">${inside}</span></span>${name}`

/** Os widgets em uso, copiados da área de trabalho enquanto esta tela está aberta. */
function list(c: Config) {
  const rows = Object.entries(c.widgets).map(([id, w]) => {
    const kind = kinds[w.kind]
    if (!kind) return ''
    const design = designOf(kind, w.design), detail = kind.summary?.(design, w.options), [width, height] = kind.designs[design].size(w.options)
    return `<div class="tile mine">${frame(`data-live="${id}"`, `<span class="about"><b>${kind.name}</b><small class="muted">${kind.designs[design].name}${detail ? `, ${detail}` : ''}</small></span>`, width, height)}
      <span class="acts"><button class="pill" data-action="edit" data-value="${id}">Ajustar</button><button class="pill" data-action="remove" data-value="${id}">Remover</button></span></div>`
  }).join('')
  return `<div class="row"><h1>Widgets</h1><button class="pill main" data-action="gallery" data-value="">${plus} Novo widget</button></div>
    ${removed ? `<div class="item note"><span>${kinds[removed.widget.kind].name} removido</span><button class="pill" data-action="undo" data-value="">Desfazer</button></div>` : ''}
    ${rows ? `<div class="mines">${rows}</div>` : '<p class="muted">Nenhum widget na área de trabalho. Clique em Novo widget para escolher o primeiro.</p>'}`
}

const copies: Record<string, string> = {}
function showCopies(card: HTMLElement) {
  card.querySelectorAll<HTMLElement>('[data-live]').forEach(el => {
    const html = copies[el.dataset.live!]
    if (html && el.innerHTML !== html) el.innerHTML = html
  })
}

/** As prévias são os próprios widgets, com dados de verdade. */
function shop() {
  return `<div class="row"><h1>Novo widget</h1><button class="pill" data-action="back" data-value="">Voltar</button></div>
    ${Object.entries(kinds).map(([k, kind]) => `<section><h2>${kind.name}</h2><div class="tiles">${Object.entries(kind.designs).map(([d, design]) => {
      const [w, h] = design.size({})
      return `<button class="tile" data-action="add" data-value="${k}:${d}" aria-label="Adicionar ${kind.name}, ${design.name}">${frame(`data-preview="${k}:${d}"`, `<span>${design.name}</span>`, w, h)}</button>`
    }).join('')}</div></section>`).join('')}`
}

const SAMPLE = ['Arrow', 'Hand', 'IBeam', 'Wait', 'SizeNWSE']

function cursors() {
  const tile = (id: string, name: string, inside: string) => `<button class="cursor" data-action="cursor" data-value="${id}" aria-pressed="${cursor === id}" ${id ? `style="${css(id, 'Arrow')}"` : ''}><span class="samples">${inside}</span><span>${name}${applying === (id || 'original') ? ', aplicando' : cursor === id ? ', em uso' : ''}</span></button>`
  return `<div class="row"><h1>Cursores</h1></div><p class="muted">Passe o mouse sobre um estilo para experimentar e clique para usar no Windows inteiro.</p>
    <div class="cursors">${Object.entries(styles).map(([id, s]) => tile(id, s.name, SAMPLE.map(role => `<img src="${image(id, role, 48)}" alt="" style="${css(id, role)}" class="${role === 'Wait' ? 'spin' : ''}">`).join(''))).join('')}
    ${tile('', 'Original', '<span class="muted">Os cursores que você usava antes</span>')}</div>
    ${failure ? `<p role="alert">Não foi possível trocar os cursores: ${failure}</p>` : ''}`
}

const HIDE = { never: 'Sempre visível', over: 'Esconder com janela por cima', away: 'Só com o mouse na borda' }
const SIZE = { 36: 'Pequena', 44: 'Média', 54: 'Grande' }, ZOOM = { 1: 'Sem ampliação', 1.35: 'Leve', 1.6: 'Média', 2: 'Forte' }

function bar({ dock: d, theme }: Config) {
  const ours = `<section><h2>Visualização</h2>${choices('dock-hide', HIDE, k => k === d.hide)}</section>
    <section><h2>Tamanho</h2>${choices('dock-size', SIZE, k => +k === d.size)}</section>
    <section><h2>Ampliação ao passar o mouse</h2>${choices('dock-zoom', ZOOM, k => +k === d.zoom)}</section>
    <section><h2>Material</h2>${choices('dock-material', { '': 'Igual aos widgets', ...names((themes[theme] ?? themes.glass).materials) }, k => k === (d.material ?? ''))}</section>
    <p class="muted">Arraste os ícones para mudar a ordem, fixar ou tirar. Com mais de um monitor, cada um tem a sua barra. A seta no fim abre a bandeja.</p>`
  return `<div class="row"><h1>Barra de tarefas</h1></div>
    <div class="item"><span><b>Usar a barra do MyWindows</b><small class="muted">Desligada, volta a barra do Windows.</small></span>${toggle('dock-on', 'Usar a barra do MyWindows', d.enabled)}</div>${d.enabled ? ours : ''}`
}

/** Papel de parede e o que mais vier entram como novas seções aqui. */
const sections: Record<string, Section> = {
  widgets: { name: 'Widgets', icon: '<rect x="2" y="2" width="5" height="5" rx="1.5"/><rect x="9" y="2" width="5" height="5" rx="1.5"/><rect x="2" y="9" width="12" height="5" rx="1.5"/>', render: c => gallery ? shop() : list(c) },
  look: {
    name: 'Aparência', icon: '<circle cx="8" cy="8" r="6"/><path d="M8 2v12M8 5h5M8 8h6M8 11h5"/>',
    render: c => {
      const theme = themes[c.theme] ?? themes.glass, own = Object.values(c.widgets).filter(w => w.material).length
      return `<div class="row"><h1>Aparência</h1></div>
        <section class="liquid"><h2>Liquid Glass</h2><div class="stage" data-stage></div>
          <input type="range" min="0" max="100" data-glass list="glass-stops" aria-label="Transparência do Liquid Glass"><datalist id="glass-stops"><option value="50"></option></datalist>
          <div class="ends muted"><span>Mais transparente</span><span>Padrão</span><span>Mais tingido</span></div></section>
        <section><h2>Tom</h2>${choices('material', names(theme.materials), k => k === c.material)}
        <p class="muted">No automático, o vidro escolhe entre claro e escuro pelo que está atrás dele.${own ? ` ${own === 1 ? 'Um widget tem' : `${own} widgets têm`} tom próprio.` : ''}</p></section>
        ${Object.keys(themes).length > 1 ? `<section><h2>Tema</h2>${choices('theme', names(themes), k => themes[k] === theme)}</section>` : ''}`
    },
  },
  live: { name: 'Fundo', icon: '<rect x="1.5" y="2.5" width="13" height="11" rx="2.5"/><path d="M5 5.5v2M8.5 5v3M11.5 6.5v2M6.5 9.5v1.5"/>', render: c => renderLive(c, () => again()) },
  cursors: { name: 'Cursores', icon: '<path d="M3 2.5l10 4-4.4 2L6.7 13z" stroke-linejoin="round"/>', render: cursors },
  island: { name: 'Ilha', icon: '<rect x="1.5" y="5" width="13" height="6" rx="3"/><path d="M8 8h.01"/>', render: c => `<div class="row"><h1>Ilha</h1></div>${renderIsland(c)}` },
  bar: {
    name: 'Barra', icon: '<rect x="1.5" y="2.5" width="13" height="11" rx="2.5"/><path d="M5 10.8h6"/>',
    render: bar,
  },
  agent: { name: 'Sherex', icon: '<path d="M8 2v12M2 8h12M3.8 3.8l8.4 8.4M12.2 3.8l-8.4 8.4"/>', render: renderAgent },
  mods: { name: 'Mods', icon: '<path d="M6 2.5h4v2.2h3.5v4h-1.2a1.6 1.6 0 0 0 0 3.2h1.2v1.6h-11v-9H6z" stroke-linejoin="round"/>', render: renderMods },
  general: { name: 'Geral', icon: '<path d="M2 5h6M12 5h2M2 11h2M8 11h6"/><circle cx="10" cy="5" r="2"/><circle cx="6" cy="11" r="2"/>', render: c => `<div class="row"><h1>Geral</h1></div><div class="item"><span><b>Abrir com o Windows</b></span>${toggle('autostart', 'Abrir com o Windows', autostart)}</div>
    <div class="item"><span><b>Modo jogo</b><small class="muted">Com um app em tela cheia, para os fundos animados e o que ele cobre.</small></span>${toggle('rest', 'Modo jogo', c.rest)}</div>` },
}

export function renderPanel(c: Config) {
  return `<div class="panel"><nav><strong>${LOGO}MyWindows</strong>${Object.entries(sections).map(([k, s]) => `<button data-action="section" data-value="${k}" aria-current="${k === section}"><svg viewBox="0 0 16 16">${s.icon}</svg>${s.name}</button>`).join('')}</nav>
    <div class="content"><div class="corner"><button class="round" data-action="minimize" data-value="" aria-label="Minimizar" title="Minimizar"><svg viewBox="0 0 12 12"><path d="M1.5 6h9"/></svg></button>${close}</div><div class="scroll">${sections[section].render(c)}</div></div></div>`
}

let started = false, again = () => {}
function preview(card: HTMLElement) {
  card.querySelectorAll<HTMLElement>('[data-preview]').forEach(el => {
    const [k, d] = el.dataset.preview!.split(':')
    el.innerHTML = kinds[k].render(d, true)
  })
}

/** Partes que mudam sem refazer a tela: as cópias dos widgets e a amostra do vidro. */
export function fillPanel(card: HTMLElement, c: Config) {
  showCopies(card)
  fillStage(card, c)
}

export function startPanel(card: HTMLElement, current: () => Config, redraw: () => void) {
  const show = () => { redraw(); if (gallery) preview(card) }
  getAutostart().then(on => { autostart = on; show() })
  getCursors().then(style => { cursor = style; show() })
  searchMods(card)
  startStage(card, current)
  listen<{ id: string; html: string }>('preview', e => { copies[e.payload.id] = e.payload.html; showCopies(card) })
  const ask = () => { if (section === 'widgets' && !gallery && !document.hidden) emit('preview-ask') }
  ask()
  setInterval(ask, 1500)
  startCity(card, show, city => updateConfig({ island: { city } }))
  startLive(card)
  startOrder(card, order => updateConfig({ island: { items: order } }))
  again = show
  onAction(card, async (action, value) => {
    if (await actMods(action, value, show) && action !== 'section') return
    if (actAgent(action, value, show) || actIsland(action, value, current()) || actLive(action, value, current(), show)) return
    if (action === 'close') return closeWindow()
    if (action === 'minimize') return getCurrentWindow().minimize()
    if (action === 'edit') return openEdit(value)
    if (action === 'theme' || action === 'material') return updateConfig({ [action]: value })
    if (action === 'rest') return updateConfig({ rest: !current().rest })
    if (action === 'dock-on') return updateConfig({ dock: { enabled: !current().dock.enabled } })
    if (action === 'dock-hide') return updateConfig({ dock: { hide: value } })
    if (action === 'dock-size' || action === 'dock-zoom') return updateConfig({ dock: { [action.slice(5)]: +value } })
    if (action === 'dock-material') return updateConfig({ dock: { material: value || null } })
    if (action === 'section') { section = value; gallery = false; removed = null }
    if (action === 'back') gallery = false
    if (action === 'gallery') {
      gallery = true
      removed = null
      if (!started) {
        started = true
        for (const kind of Object.values(kinds)) { kind.configure?.({}, current()); kind.start(() => gallery && preview(card)) }
      }
    }
    if (action === 'add') { const [k, d] = value.split(':'); gallery = false; await addWidget(k, d) }
    if (action === 'remove') { removed = { id: value, widget: current().widgets[value] }; await updateConfig({ widgets: { [value]: null } }) }
    if (action === 'back') ask()
    if (action === 'undo' && removed) { const { id, widget } = removed; removed = null; await updateConfig({ widgets: { [id]: { ...widget } } }) }
    if (action === 'cursor') {
      if (applying) return
      applying = value || 'original'
      failure = ''
      show()
      try { await useStyle(value) } catch (e) { failure = String(e) }
      applying = ''
      cursor = await getCursors()
    }
    if (action === 'autostart') { await setAutostart(!autostart); autostart = await getAutostart() }
    show()
  })
}
