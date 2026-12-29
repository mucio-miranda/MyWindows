import { closeWindow, openPanel, updateConfig, type City, type Config } from '../core/api'
import { cityField, startCity } from '../core/city'
import { choices, close, names, onAction } from '../core/form'
import { themes } from '../themes'
import { designOf, kinds } from '../widgets'

/** Ajustes de um widget só: nada aqui mexe nos outros. */
export function renderEdit(id: string, config: Config) {
  const w = config.widgets[id]
  if (!w) return ''
  const kind = kinds[w.kind], design = designOf(kind, w.design), materials = (themes[config.theme] ?? themes.glass).materials
  return `<div class="edit">
    <div class="row"><h1>${kind.name}</h1>${close}</div>
    ${Object.keys(kind.designs).length > 1 ? `<section><h2>Design</h2>${choices('design', names(kind.designs), k => k === design)}</section>` : ''}
    ${(kind.fields?.(design) ?? []).map(f => {
      if (f.city) return `<section><h2>${f.label}</h2>${cityField((w.options.city ?? config.island.city) as City | null)}</section>`
      const value = kind.value!(w.options, f.key)
      return `<section><h2>${f.label}</h2>${choices(`option:${f.key}`, f.choices, k => f.many ? value.includes(k) : value === k)}${f.note ? `<p class="muted">${f.note}</p>` : ''}</section>`
    }).join('')}
    <section><h2>Material</h2>${choices('material', { '': 'Igual ao painel', ...names(materials) }, k => (w.material ?? '') === k)}</section>
    <div class="row foot"><button class="text" data-action="remove" data-value="">Remover widget</button><button class="text" data-action="panel" data-value="">Abrir painel</button></div>
  </div>`
}

export function startEdit(id: string, card: HTMLElement, current: () => Config, redraw: () => void) {
  const patch = (change: object) => updateConfig({ widgets: { [id]: change } })
  // A primeira cidade vale também para a ilha; depois, cada widget tem a sua.
  startCity(card, redraw, city => updateConfig({ widgets: { [id]: { options: { city } } }, ...current().island.city ? {} : { island: { city } } }))
  onAction(card, (action, value) => {
    const w = current().widgets[id]
    if (action === 'close') closeWindow()
    else if (action === 'panel') openPanel()
    else if (action === 'remove') updateConfig({ widgets: { [id]: null } })
    else if (action === 'design') patch({ design: value })
    else if (action === 'material') patch({ material: value || null })
    else if (action.startsWith('option:')) {
      const key = action.slice(7), kind = kinds[w.kind], field = kind.fields!(designOf(kind, w.design)).find(f => f.key === key)!
      if (!field.many) return patch({ options: { [key]: value } })
      const now = kind.value!(w.options, key) as string[]
      const next = now.includes(value) ? now.filter(v => v !== value) : [...now, value]
      if (next.length) patch({ options: { [key]: next } })
    }
  })
}
