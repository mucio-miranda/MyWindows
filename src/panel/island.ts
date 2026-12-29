import { updateConfig, type Config } from '../core/api'
import { cityField } from '../core/city'
import { choices, names, toggle } from '../core/form'
import { items, split } from '../island/items'
import { themes } from '../themes'
import { GRIP } from './order'

const DESIGNS = { pill: 'Cápsula no topo', square: 'Quadrada na lateral' }
const MODES = { fit: 'Encaixar no topo do app', auto: 'Recolher com um app por cima', open: 'Sempre aberta', small: 'Só o mascote' }

export function renderIsland({ island: i, theme }: Config) {
  const materials = { '': 'Igual aos widgets', ...names((themes[theme] ?? themes.glass).materials) }
  const [left, right] = split(i.items), off = Object.keys(items).filter(k => !i.items.includes(k))
  const row = (k: string, on: boolean) => `<div${on ? ` data-sort="${k}" tabindex="0" aria-label="${items[k].name}. Setas para cima e para baixo mudam a ordem."` : ''}><span>${items[k].name}</span>${toggle('island-item', items[k].name, on, k)}${on ? GRIP : ''}</div>`
  const mascot = `<div class="middle" data-sort="mascot" tabindex="0" aria-label="Mascote. Setas para cima e para baixo mudam a ordem."><span>Mascote</span>${GRIP}</div>`
  const { fit, ...side } = MODES, square = i.design === 'square'
  return `<div class="item"><span><b>Ilha</b><small class="muted">Recolhida, ela abre quando você para o mouse em cima.</small></span>${toggle('island-on', 'Ilha', i.enabled)}</div>
    <div class="item"><span><b>Tecla Windows abre os apps da ilha</b><small class="muted">Desligada, volta o menu Iniciar do Windows.</small></span>${toggle('island-win', 'Tecla Windows abre os apps da ilha', i.win_key)}</div>
    <section><h2>Formato</h2>${choices('island-design', DESIGNS, k => k === i.design)}</section>
    <section><h2>Com um app por cima</h2>${choices('island-mode', square ? side : { fit, ...side }, k => k === (square && i.mode === 'fit' ? 'auto' : i.mode))}</section>
    <section><h2>Material</h2>${choices('island-material', materials, k => k === (i.material ?? ''))}</section>
    <section><h2>Itens</h2><div class="order">${left.map(k => row(k, true)).join('')}${mascot}${right.map(k => row(k, true)).join('')}${off.map(k => row(k, false)).join('')}</div><p class="muted">Arraste as linhas para mudar a ordem: ${square ? 'a quadrada segue a mesma ordem, de cima para baixo.' : 'acima do mascote fica à esquerda dele, abaixo fica à direita.'} Para levar a ilha a outro lugar, arraste a própria ilha.</p></section>
    ${i.items.includes('weather') ? `<section><h2>Cidade do clima</h2>${cityField(i.city)}</section>` : ''}`
}

/** Devolve falso quando a ação não é desta seção. */
export function actIsland(action: string, value: string, c: Config) {
  if (action === 'island-on') updateConfig({ island: { enabled: !c.island.enabled } })
  else if (action === 'island-win') updateConfig({ island: { win_key: !c.island.win_key } })
  else if (action === 'island-design') updateConfig({ island: { design: value } })
  else if (action === 'island-mode') updateConfig({ island: { mode: value } })
  else if (action === 'island-material') updateConfig({ island: { material: value || null } })
  else if (action === 'island-item') updateConfig({ island: { items: c.island.items.includes(value) ? c.island.items.filter(k => k !== value) : [...c.island.items, value] } })
  else return false
  return true
}
