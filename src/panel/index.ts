import { css, image, styles, useStyle } from '../cursors'
import { addWidget, closeWindow, getAutostart, getCursors, openEdit, setAutostart, updateConfig, type Config, type WidgetConfig } from '../core/api'
import { choices, close, names, onAction, toggle } from '../core/form'
import { themes } from '../themes'
import { designOf, kinds } from '../widgets'

interface Section { name: string; icon: string; render(c: Config): string }

let section = 'widgets', gallery = false, autostart = false
let cursor = '', applying = '', failure = ''
let removed: { id: string; widget: WidgetConfig } | null = null

const plus = '<svg viewBox="0 0 12 12"><path d="M6 1v10M1 6h10"/></svg>'

function list(c: Config) {
  const rows = Object.entries(c.widgets).map(([id, w]) => {
    const kind = kinds[w.kind]
    if (!kind) return ''
    const design = designOf(kind, w.design), detail = kind.summary?.(design, w.options)
    return `<div class="item"><span><b>${kind.name}</b><small class="muted">${kind.designs[design].name}${detail ? `, ${detail}` : ''}</small></span>
      <button class="pill" data-action="edit" data-value="${id}">Ajustar</button><button class="pill" data-action="remove" data-value="${id}">Remover</button></div>`
  }).join('')
  return `<div class="row"><h1>Widgets</h1><button class="pill main" data-action="gallery" data-value="">${plus} Novo widget</button></div>
    ${removed ? `<div class="item note"><span>${kinds[removed.widget.kind].name} removido</span><button class="pill" data-action="undo" data-value="">Desfazer</button></div>` : ''}
    ${rows || '<p class="muted">Nenhum widget na área de trabalho. Clique em Novo widget para escolher o primeiro.</p>'}`
}

/** As prévias são os próprios widgets, com dados de verdade. */
function shop() {
  return `<div class="row"><h1>Novo widget</h1><button class="pill" data-action="back" data-value="">Voltar</button></div>
    ${Object.entries(kinds).map(([k, kind]) => `<section><h2>${kind.name}</h2><div class="tiles">${Object.entries(kind.designs).map(([d, design]) => {
      const [w, h] = design.size({})
      return `<button class="tile" data-action="add" data-value="${k}:${d}" aria-label="Adicionar ${kind.name}, ${design.name}"><span class="frame" style="width:${w * .68}px;height:${h * .68}px"><span class="preview" data-preview="${k}:${d}" inert style="width:${w}px;height:${h}px"></span></span><span>${design.name}</span></button>`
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

/** Papel de parede e o que mais vier entram como novas seções aqui. */
const sections: Record<string, Section> = {
  widgets: { name: 'Widgets', icon: '<rect x="2" y="2" width="5" height="5" rx="1.5"/><rect x="9" y="2" width="5" height="5" rx="1.5"/><rect x="2" y="9" width="12" height="5" rx="1.5"/>', render: c => gallery ? shop() : list(c) },
  look: {
    name: 'Aparência', icon: '<circle cx="8" cy="8" r="6"/><path d="M8 2v12M8 5h5M8 8h6M8 11h5"/>',
    render: c => {
      const theme = themes[c.theme] ?? themes.glass, own = Object.values(c.widgets).filter(w => w.material).length
      return `<div class="row"><h1>Aparência</h1></div>
        <section><h2>Tema</h2>${choices('theme', names(themes), k => themes[k] === theme)}</section>
        <section><h2>Material</h2>${choices('material', names(theme.materials), k => k === c.material)}
        <p class="muted">Vale para todos os widgets${own ? `, menos ${own === 1 ? 'um que tem' : `${own} que têm`} material próprio` : ''}.</p></section>`
    },
  },
  cursors: { name: 'Cursores', icon: '<path d="M3 2.5l10 4-4.4 2L6.7 13z" stroke-linejoin="round"/>', render: cursors },
  general: { name: 'Geral', icon: '<path d="M2 5h6M12 5h2M2 11h2M8 11h6"/><circle cx="10" cy="5" r="2"/><circle cx="6" cy="11" r="2"/>', render: () => `<div class="row"><h1>Geral</h1></div><div class="item"><span><b>Abrir com o Windows</b></span>${toggle('autostart', 'Abrir com o Windows', autostart)}</div>` },
}

export function renderPanel(c: Config) {
  return `<div class="panel"><nav><strong>MyWindows</strong>${Object.entries(sections).map(([k, s]) => `<button data-action="section" data-value="${k}" aria-current="${k === section}"><svg viewBox="0 0 16 16">${s.icon}</svg>${s.name}</button>`).join('')}</nav>
    <div class="content"><div class="corner">${close}</div><div class="scroll">${sections[section].render(c)}</div></div></div>`
}

let started = false
function preview(card: HTMLElement) {
  card.querySelectorAll<HTMLElement>('[data-preview]').forEach(el => {
    const [k, d] = el.dataset.preview!.split(':')
    el.innerHTML = kinds[k].render(d)
  })
}

export function startPanel(card: HTMLElement, current: () => Config, redraw: () => void) {
  const show = () => { redraw(); if (gallery) preview(card) }
  getAutostart().then(on => { autostart = on; show() })
  getCursors().then(style => { cursor = style; show() })
  onAction(card, async (action, value) => {
    if (action === 'close') return closeWindow()
    if (action === 'edit') return openEdit(value)
    if (action === 'theme' || action === 'material') return updateConfig({ [action]: value })
    if (action === 'section') { section = value; gallery = false; removed = null }
    if (action === 'back') gallery = false
    if (action === 'gallery') {
      gallery = true
      removed = null
      if (!started) {
        started = true
        for (const kind of Object.values(kinds)) { kind.configure?.({}); kind.start(() => gallery && preview(card)) }
      }
    }
    if (action === 'add') { const [k, d] = value.split(':'); gallery = false; await addWidget(k, d) }
    if (action === 'remove') { removed = { id: value, widget: current().widgets[value] }; await updateConfig({ widgets: { [value]: null } }) }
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
