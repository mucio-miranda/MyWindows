import { changeMods, getCatalog, getMods, type Mod, type ModChange, type ModInfo } from '../core/api'
import { choices, toggle } from '../core/form'

interface Option { key: string; label: string; choices: Record<string, string>; when?: [string, string] }
interface Known { name: string; about: string; options: Option[] }

/** Mods com ajustes em português aqui. Os demais só ligam, desligam, atualizam e saem. */
const known: Record<string, Known> = {
  'windows-animations': {
    name: 'Animações das janelas', about: 'Efeito ao minimizar e restaurar.',
    options: [
      { key: 'minimize_restore.effect_style', label: 'Efeito', choices: { genie: 'Genie', swell: 'Swell', mirage: 'Mirage', ink_splash: 'Ink Splash', scorch: 'Scorch', splinter: 'Splinter', stipple: 'Stipple', windows10: 'Windows 10' } },
      { key: 'minimize_restore.duration_ms', label: 'Duração', choices: { 260: 'Rápida', 360: 'Normal', 540: 'Lenta' } },
      { key: 'close.close_animation', label: 'Animar ao fechar', choices: { 0: 'Não', 1: 'Sim' } },
      { key: 'close.effect_style', when: ['close.close_animation', '1'], label: 'Efeito ao fechar', choices: { shatter: 'Square Shatter', thanos: 'Thanos Snap', perlin: 'Perlin Dissolve', glitch: 'Cyber Glitch', tv_off: 'Retro TV Off', pixel_melt: 'Pixel Melt' } },
    ],
  },
}

let mods: Mod[] | null = null, catalog: ModInfo[] | null = null, open = '', store = false, busy = false, problem = '', query = ''
/** Mudanças ainda não aplicadas, para o Windows pedir a confirmação uma vez só. */
const pending: Record<string, { enabled?: boolean; settings: Record<string, string> }> = {}

const escape = (s: unknown) => String(s ?? '').replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
const enabled = (m: Mod) => pending[m.id]?.enabled ?? m.enabled
const value = (m: Mod, key: string) => pending[m.id]?.settings[key] ?? String(m.settings?.[key] ?? '')
const nameOf = (m: Mod) => known[m.id]?.name ?? m.name ?? m.id
const count = () => Object.values(pending).reduce((n, p) => n + (p.enabled === undefined ? 0 : 1) + Object.keys(p.settings).length, 0)

/** Guarda a mudança, ou a descarta se ela voltou ao valor atual. */
function stage(m: Mod, change: { enabled?: boolean; key?: string; value?: string }) {
  const p = pending[m.id] ??= { settings: {} }
  if (change.enabled !== undefined) { if (change.enabled === m.enabled) delete p.enabled; else p.enabled = change.enabled }
  if (change.key) { if (String(m.settings[change.key]) === change.value) delete p.settings[change.key]; else p.settings[change.key] = change.value! }
  if (p.enabled === undefined && !Object.keys(p.settings).length) delete pending[m.id]
}

function item(m: Mod) {
  const k = known[m.id], on = open === m.id
  const options = k?.options.filter(o => !o.when || value(m, o.when[0]) === o.when[1]) ?? []
  return `<div class="mod"><div class="item"><span><b>${escape(nameOf(m))}</b><small class="muted">${escape(k?.about ?? m.description)}</small></span>
    ${m.update ? `<button class="pill" data-action="mod-update" data-value="${m.id}">Atualizar</button>` : ''}
    <button class="pill" data-action="mod-open" data-value="${m.id}" aria-expanded="${on}">${on ? 'Fechar' : 'Ajustar'}</button>${toggle('mod-toggle', nameOf(m), enabled(m), m.id)}</div>
    ${on ? `<div class="mod-body">${options.map(o => `<section><h2>${o.label}</h2>${choices(`mod-set:${m.id}:${o.key}`, o.choices, v => v === value(m, o.key))}</section>`).join('')}
      ${k ? '' : '<p class="muted">Os ajustes deste mod ficam no Windhawk.</p>'}
      <button class="text" data-action="mod-remove" data-value="${m.id}">Desinstalar</button></div>` : ''}</div>`
}

function found() {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean), have = new Set(mods?.map(m => m.id))
  return (catalog ?? []).filter(m => !have.has(m.id) && words.every(w => `${m.id} ${m.name} ${m.description}`.toLowerCase().includes(w))).sort((a, b) => (b.users ?? 0) - (a.users ?? 0)).slice(0, 30)
}

function results() {
  if (!catalog) return `<p class="muted">${problem ? '' : 'Carregando o catálogo'}</p>`
  return found().map(m => `<div class="item"><span><b>${escape(m.name ?? m.id)}</b><small class="muted">${escape(m.description)}</small><small class="muted">${(m.users ?? 0).toLocaleString('pt-BR')} usuários, nota ${((m.rating ?? 0) / 2).toLocaleString('pt-BR')} de 5</small></span>
    <button class="pill" data-action="mod-install" data-value="${m.id}" ${busy ? 'disabled' : ''}>Instalar</button></div>`).join('') || '<p class="muted">Nenhum mod encontrado.</p>'
}

export function renderMods() {
  const n = count(), alert = problem ? `<p role="alert">${escape(problem)}</p>` : ''
  if (store) return `<div class="row"><h1>Adicionar mod</h1><button class="pill" data-action="mod-store" data-value="">Voltar</button></div>
    <input class="search" data-keep="mods" type="search" placeholder="Buscar no catálogo do Windhawk" aria-label="Buscar mods" spellcheck="false">
    ${alert}${busy ? '<p class="muted">Aplicando. Confirme o pedido do Windows.</p>' : ''}<div class="results">${results()}</div>`
  const on = mods?.some(m => m.enabled)
  return `<div class="row"><h1>Mods</h1><button class="pill main" data-action="mod-store" data-value="1">Adicionar mod</button></div>
    ${busy ? '<div class="item ready"><span>Aplicando. Confirme o pedido do Windows.</span></div>' : n ? `<div class="item ready"><span>${n === 1 ? '1 mudança pronta' : `${n} mudanças prontas`}. O Windows vai pedir confirmação.</span><button class="pill" data-action="mod-discard" data-value="">Descartar</button><button class="pill main" data-action="mod-apply" data-value="">Aplicar</button></div>` : ''}
    ${alert}${mods ? mods.map(item).join('') || '<p class="muted">Nenhum mod instalado. Clique em Adicionar mod para escolher.</p>' : problem ? '' : '<p class="muted">Carregando</p>'}
    ${on && !busy ? '<button class="text off" data-action="mod-off" data-value="">Desligar todos os mods</button>' : ''}`
}

const explain = (e: unknown) => ({ missing: 'Para gerenciar mods aqui, é preciso ter o Windhawk 2.0 ou mais novo instalado.', cancelled: 'Você cancelou o pedido do Windows. Nada foi mudado.' })[String(e)] ?? String(e)

async function load(show: () => void) {
  try { mods = await getMods(); mods.sort((a, b) => Number(b.id in known) - Number(a.id in known) || nameOf(a).localeCompare(nameOf(b))) } catch (e) { problem = explain(e) }
  show()
}

async function run(changes: ModChange[], show: () => void) {
  if (busy || !changes.length) return false
  busy = true
  problem = ''
  show()
  let done = false
  try { await changeMods(changes); done = true } catch (e) { problem = explain(e) }
  busy = false
  await load(show)
  return done
}

/** Devolve falso quando a ação não é desta seção. */
export async function actMods(action: string, id: string, show: () => void) {
  const mod = mods?.find(m => m.id === id)
  if (action === 'section' && id === 'mods') { problem = ''; store = false; load(show); return true }
  if (!action.startsWith('mod-')) return false
  if (busy) return true
  if (action === 'mod-toggle' && mod) { stage(mod, { enabled: !enabled(mod) }) }
  if (action === 'mod-open') open = open === id ? '' : id
  if (action.startsWith('mod-set:')) {
    const [, which, key] = action.split(':'), target = mods!.find(m => m.id === which)!
    stage(target, { key, value: id })
  }
  if (action === 'mod-discard') for (const k in pending) delete pending[k]
  if (action === 'mod-apply') {
    const changes = Object.entries(pending).flatMap(([k, p]): ModChange[] => [
      ...Object.keys(p.settings).length ? [{ set: [k, p.settings] } as ModChange] : [],
      ...p.enabled === undefined ? [] : [p.enabled ? { enable: k } : { disable: k }],
    ])
    if (await run(changes, show)) for (const k in pending) delete pending[k]
  }
  if (action === 'mod-off') { if (await run(mods!.filter(m => m.enabled).map(m => ({ disable: m.id })), show)) for (const k in pending) delete pending[k].enabled }
  if (action === 'mod-update') await run([{ update: id }], show)
  if (action === 'mod-install' && await run([{ install: id }], show)) { store = false; open = id }
  if (action === 'mod-remove' && await run([{ remove: id }], show)) { delete pending[id]; open = '' }
  if (action === 'mod-store') {
    store = !!id
    query = problem = ''
    if (store && !catalog) getCatalog().then(list => { catalog = list }, e => { problem = explain(e) }).then(show)
  }
  show()
  return true
}

export function searchMods(card: HTMLElement) {
  card.addEventListener('input', e => {
    const box = e.target as HTMLInputElement
    if (box.dataset.keep !== 'mods') return
    query = box.value
    card.querySelector('.results')!.innerHTML = results()
  })
}
