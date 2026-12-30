import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { closeWindow, openPanel, updateConfig, type Config } from '../core/api'
import { onAction } from '../core/form'
import { startCity } from '../core/city'
import { actIsland, renderIsland } from '../panel/island'
import { startOrder } from '../panel/order'
import { condition, picture } from '../widgets/weather'
import { COG, icon, SPEAKER, type Data } from './items'

interface State extends Data { sheet?: string | null; mic?: boolean | null; wifi?: boolean | null; bluetooth?: boolean | null; brightness?: number | null; cpu?: number | null; memory?: number | null; dark?: boolean | null; outputs?: { id: string; name: string; on: boolean }[] | null; inputs?: State['outputs']; networks?: { name: string; signal: number; on: boolean; known: boolean }[] | null; spot?: Spot | null }
interface Track { uri: string; title: string; by: string; image: string | null }
/** O que a conta conectada conta do player. Vazio sem conexão. */
interface Spot { library?: boolean; shuffle?: boolean | null; repeat?: 'off' | 'context' | 'track' | null; context?: string | null; from?: string | null; next?: Track[]; lists?: { name: string; uri: string; image: string | null }[]; problem?: string; loading?: boolean; fixed?: { shuffle: boolean; repeat: boolean } }
interface Entry { id: string; name: string }
interface Note { id: number; app: string; name: string; title: string; body: string; at: number }

let state: State = {}, month = 0, apps: Entry[] | null = null, notes: Note[] | null = null, query = '', problem = '', sure = '', cover = '', tab = 'next', granting = false
/** App com o menu do botão direito aberto e onde ele aparece. */
let menu: { id: string; x: number; y: number } | null = null
/** Últimos apps abertos por aqui. Fica só neste computador. */
let recent: string[] = JSON.parse(localStorage.getItem('recent') ?? '[]')
const icons = new Map<string, ImageBitmap | null>()
const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
const act = (name: string, amount = 0) => invoke('island_act', { name, amount })
const view = (name: string) => invoke('sheet_open', { view: name, x: 0 })
const round = (action: string, value: string, label: string, body: string) => `<button class="round" data-action="${action}" data-value="${value}" aria-label="${label}" title="${label}">${icon(body)}</button>`
const head = (title: string, extra = '') => `<div class="row"><h1>${title}</h1><span class="row">${extra}${round('close', '', 'Fechar', '<path d="M4 4l8 8M12 4l-8 8"/>')}</span></div>`

const SWITCHES: Record<'wifi' | 'bluetooth' | 'mic' | 'dark', [string, string]> = {
  wifi: ['Wi-Fi', '<path d="M1.8 6.2a9 9 0 0 1 12.4 0M4 8.6a5.8 5.8 0 0 1 8 0M6.2 11a2.6 2.6 0 0 1 3.6 0"/>'],
  bluetooth: ['Bluetooth', '<path d="M4.5 5l7 6L8 14V2l3.5 3-7 6"/>'],
  mic: ['Microfone', '<rect x="5.8" y="1.8" width="4.4" height="7.4" rx="2.2"/><path d="M3.4 7.6a4.6 4.6 0 0 0 9.2 0M8 12.2v2"/>'],
  dark: ['Modo escuro', '<path d="M12.8 9.6A5.3 5.3 0 0 1 6.4 3.2a5.3 5.3 0 1 0 6.4 6.4z"/>'],
}
const slider = (name: string, label: string, body: string) => `<label class="slide">${icon(body)}<input type="range" min="0" max="100" data-slide="${name}" aria-label="${label}"><span class="num" data-text="${name}"></span></label>`

const volume = () => slider('volume', 'Volume', '<path d="M2.5 6.2v3.6h2.3L8 12.6V3.4L4.8 6.2zM10.3 6.2a2.6 2.6 0 0 1 0 3.6M12.2 4.4a5.2 5.2 0 0 1 0 7.2"/>')
function devices(title: string, all: State['outputs']) {
  const list = all ?? [], short = (n: string) => n.replace(/ \(.*/, '')
  // Dois aparelhos com o mesmo nome só se distinguem pela placa, entre parênteses.
  const label = (n: string) => list.filter(o => short(o.name) === short(n)).length > 1 ? n : short(n)
  return list.length > 1 ? `<section><h2>${title}</h2><div class="choices">${list.map(o => `<button data-action="output" data-value="${escape(o.id)}" aria-pressed="${o.on}" title="${escape(o.name)}">${escape(label(o.name))}</button>`).join('')}</div></section>` : ''
}
const outputs = () => devices('Saída de som', state.outputs) + devices('Microfone', state.inputs)

const sound = () => `${head('Som', round('act', 'mute', state.volume?.muted ? 'Ligar o som' : 'Silenciar', state.volume?.muted ? `${SPEAKER}<path d="M11 6.2l3 3.6M14 6.2l-3 3.6"/>` : `${SPEAKER}<path d="M10.3 6.2a2.6 2.6 0 0 1 0 3.6"/>`))}
    <div class="box${state.volume?.muted ? ' stale' : ''}">${volume()}</div>${outputs()}
    <div class="choices"><button data-action="view" data-value="controls">Mais controles</button></div>`

function controls() {
  const m = state.media
  const tiles = (Object.keys(SWITCHES) as (keyof typeof SWITCHES)[]).filter(k => typeof state[k] === 'boolean')
  return `${head('Controles', round('view', 'settings', 'Ajustes da ilha', COG))}
    ${tiles.length ? `<div class="switches">${tiles.map(k => `<button data-action="act" data-value="${k}" aria-pressed="${state[k]}">${icon(SWITCHES[k][1])}<span><b>${SWITCHES[k][0]}</b><small>${state[k] ? 'Ligado' : 'Desligado'}</small></span></button>`).join('')}</div>` : ''}
    <div class="box">${volume()}
    ${typeof state.brightness === 'number' ? slider('brightness', 'Brilho', '<circle cx="8" cy="8" r="2.8"/><path d="M8 1.6V3M8 13v1.4M1.6 8H3M13 8h1.4M3.5 3.5l1 1M11.5 11.5l1 1M3.5 12.5l1-1M11.5 4.5l1-1"/>') : ''}</div>
    ${outputs()}
    ${m ? `<div class="box playing"><span><b>${escape(m.title)}</b><small class="muted">${escape(m.artist)}</small></span>${round('act', 'previous', 'Anterior', '<path d="M12 3.5v9L5.5 8zM4 3.5v9"/>')}${round('act', 'media', m.playing ? 'Pausar' : 'Tocar', m.playing ? '<path d="M5.5 3.5v9M10.5 3.5v9"/>' : '<path d="M5 3.2L12.5 8 5 12.8z"/>')}${round('act', 'next', 'Próxima', '<path d="M4 3.5v9L10.5 8zM12 3.5v9"/>')}</div>` : ''}
    <div class="choices">${state.wifi ? '<button data-action="view" data-value="wifi">Redes Wi-Fi</button>' : ''}<button data-action="act" data-value="windows">Ajustes do Windows</button><button data-action="act" data-value="lock">Bloquear</button></div>`
}

function calendar() {
  const now = new Date(), first = new Date(now.getFullYear(), now.getMonth() + month, 1)
  const title = new Intl.DateTimeFormat('pt-BR', { month: 'long', year: 'numeric' }).format(first)
  const total = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate()
  const cells = [...Array(first.getDay()).fill(''), ...Array.from({ length: total }, (_, i) => i + 1)]
  return `${head(title[0].toUpperCase() + title.slice(1), `${round('month', '-1', 'Mês anterior', '<path d="M10 3.5L5.5 8l4.5 4.5"/>')}${round('month', '1', 'Próximo mês', '<path d="M6 3.5L10.5 8 6 12.5"/>')}`)}
    <div class="month">${['D', 'S', 'T', 'Q', 'Q', 'S', 'S'].map(d => `<small class="muted">${d}</small>`).join('')}${cells.map(d => `<span class="num${!month && d === now.getDate() ? ' today' : ''}">${d}</span>`).join('')}</div>
    <div class="choices"><button data-action="view" data-value="notes">Notificações</button>${month ? '<button data-action="month" data-value="0">Hoje</button>' : ''}</div>`
}

function weather() {
  const w = state.weather
  if (!w) return `${head('Clima')}<p class="muted">Escolha a sua cidade para ver a previsão.</p><div class="choices"><button data-action="view" data-value="settings">Escolher cidade</button></div>`
  const words = condition(w.code, w.day)[1], days = w.days ?? []
  return `${head(escape(w.city.split(',')[0]))}
    <div class="now">${picture(w.code, w.day)}<span class="big">${w.degrees}°</span><span class="muted">${words}</span></div>
    <div class="days">${days.map((d, i) => {
      const [y, m, n] = d.date.split('-').map(Number), name = i ? new Intl.DateTimeFormat('pt-BR', { weekday: 'long' }).format(new Date(y, m - 1, n)).replace('-feira', '') : 'hoje'
      return `<span>${name[0].toUpperCase() + name.slice(1)}</span><span title="${condition(d.code, true)[1]}">${picture(d.code, true)}</span><span class="num muted">${Math.round(d.low)}°</span><span class="num">${Math.round(d.high)}°</span>`
    }).join('')}</div>`
}

const meter = (name: string, key: string) => `<div><div class="row"><b>${name}</b><span class="num" data-text="${key}"></span></div><div class="meter"><i data-meter="${key}"></i></div></div>`
const system = () => `${head('Sistema')}<div class="box use">${meter('Processador', 'cpu')}${meter('Memória', 'memory')}${meter('Placa de vídeo', 'gpu')}</div>`

const fold = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase()
const art = (id: string) => `<canvas class="art" width="48" height="48" data-icon="${escape(id)}"></canvas>`
const tile = (e: Entry) => `<button class="app" data-action="app" data-value="${escape(e.id)}" title="${escape(e.name)}">${art(e.id)}<span>${escape(e.name)}</span></button>`

/** Quem começa com o texto vem antes de quem só o contém. */
function matches() {
  const words = fold(query.trim())
  return (apps ?? []).filter(e => fold(e.name).includes(words)).sort((a, b) => Number(fold(b.name).startsWith(words)) - Number(fold(a.name).startsWith(words)))
}

function launcher() {
  const found = matches(), last = recent.map(id => apps?.find(e => e.id === id)).filter(e => !!e).slice(0, 6)
  const list = !apps ? '<p class="muted">Carregando</p>' : query.trim() ? found.length ? `<div class="apps">${found.map(tile).join('')}</div>` : '<p class="muted">Nenhum app com esse nome.</p>'
    : `${last.length ? `<h2>Recentes</h2><div class="apps">${last.map(tile).join('')}</div>` : ''}<h2>Todos</h2><div class="apps">${apps.map(tile).join('')}</div>`
  const off = (id: string, name: string) => `<button data-action="power" data-value="${id}" aria-pressed="${sure === id}">${sure === id ? `Confirmar: ${name.toLowerCase()}` : name}</button>`
  return `<input class="search" data-keep="apps" type="search" placeholder="Buscar apps" aria-label="Buscar apps" spellcheck="false">
    ${problem ? `<p role="alert">${escape(problem)}</p>` : ''}<div class="grid">${list}</div>
    ${menu ? `<div class="app-menu" style="left:${menu.x}px;top:${menu.y}px"><button data-action="app" data-value="${escape(menu.id)}">Abrir</button><button data-action="admin" data-value="${escape(menu.id)}">Abrir como administrador</button></div>` : ''}
    <div class="choices"><button data-action="act" data-value="lock">Bloquear</button>${off('sleep', 'Suspender')}${off('restart', 'Reiniciar')}${off('shutdown', 'Desligar')}</div>`
}

function ago(at: number) {
  const m = Math.max(0, Math.round((Date.now() - at) / 60000))
  return m < 1 ? 'agora' : m < 60 ? `${m} min` : m < 1440 ? `${Math.round(m / 60)} h` : new Date(at).toLocaleDateString('pt-BR', { day: 'numeric', month: 'short' }).replace('.', '')
}

const bell = () => `${head('Notificações', notes?.length ? '<button class="pill" data-action="clear" data-value="">Limpar</button>' : '')}
  ${problem ? `<p role="alert">${escape(problem)}</p>` : !notes ? '<p class="muted">Carregando</p>' : notes.length ? `<div class="notes">${notes.map(n => `<button class="note" data-action="app" data-value="${escape(n.app)}">${art(n.app)}<span><span class="row"><small class="muted">${escape(n.name)}</small><small class="muted">${ago(n.at)}</small></span><b>${escape(n.title)}</b>${n.body ? `<span class="body">${escape(n.body)}</span>` : ''}</span></button>`).join('')}</div>` : '<p class="muted">Nada novo por aqui.</p>'}`

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
/** Sem resposta do Spotify, o coração fica apagado em vez de dizer que a música não está salva. */
const heart = () => { const on = !!state.liked, label = on ? 'Tirar das músicas curtidas' : 'Salvar nas músicas curtidas'; return `<button class="round heart${typeof state.liked === 'boolean' ? '' : ' unsure'}" data-action="act" data-value="${on ? 'unlike' : 'like'}" aria-pressed="${on}" aria-label="${label}" title="${label}">${icon('<path d="M8 13.4S2.2 10 2.2 6.1A3 3 0 0 1 8 4.9a3 3 0 0 1 5.8 1.2C13.8 10 8 13.4 8 13.4z"/>')}</button>` }
const PLAY = '<path d="M5 3.2L12.5 8 5 12.8z"/>'
const SHUFFLE = '<path d="M2 4.5h2.2c3.6 0 3.9 7 7.6 7H14M2 11.5h2.2c1.3 0 2-.9 2.6-2M9.2 6.5c.6-1.1 1.3-2 2.6-2H14M12.2 2.7L14 4.5l-1.8 1.8M12.2 9.7l1.8 1.8-1.8 1.8"/>'
const REPEAT = '<path d="M11 1.8l2 2-2 2M13 3.8H5.2a2.7 2.7 0 0 0-2.7 2.7v1M5 14.2l-2-2 2-2M3 12.2h7.8a2.7 2.7 0 0 0 2.7-2.7v-1"/>'
const mode = (action: string, next: string, on: boolean, label: string, body: string, fixed = false) => `<button class="round mode"${fixed ? ' disabled' : ''} data-action="${action}" data-value="${next}" aria-pressed="${on}" aria-label="${label}" title="${fixed ? 'O Spotify não deixa mudar isso nesta reprodução' : label}">${icon(body)}</button>`

function keys(playing: boolean, s?: Spot | null) {
  const more = s && typeof s.shuffle === 'boolean', repeat = s?.repeat ?? 'off'
  const [next, label] = { off: ['context', 'Repetir tudo'], context: ['track', 'Repetir só esta música'], track: ['off', 'Parar de repetir'] }[repeat]
  return `<div class="keys">${more ? mode('shuffle', String(!s.shuffle), !!s.shuffle, s.shuffle ? 'Desligar o aleatório' : 'Ligar o aleatório', SHUFFLE, s.fixed?.shuffle) : ''}${round('act', 'previous', 'Anterior', '<path d="M12 3.5v9L5.5 8zM4 3.5v9"/>')}<button class="round go" data-action="act" data-value="media" aria-label="${playing ? 'Pausar' : 'Tocar'}" title="${playing ? 'Pausar' : 'Tocar'}">${icon(playing ? '<path d="M5.5 3.5v9M10.5 3.5v9"/>' : PLAY)}</button>${round('act', 'next', 'Próxima', '<path d="M4 3.5v9L10.5 8zM12 3.5v9"/>')}${more ? mode('repeat', next, repeat !== 'off', label, REPEAT + (repeat === 'track' ? '<path d="M7.3 7l.9-.6v3.4"/>' : ''), s.fixed?.repeat) : ''}</div>`
}

const line = (action: string, uri: string, image: string | null, title: string, by: string, on = false) => `<button data-action="${action}" data-value="${escape(uri)}" aria-pressed="${on}" title="Tocar ${escape(title)}">${image ? `<img src="${escape(image)}" alt="" loading="lazy">` : '<i></i>'}<span><b>${escape(title)}</b>${by ? `<small class="muted">${escape(by)}</small>` : ''}</span></button>`

/** A fila e as playlists, uma de cada vez. */
function shelf(s?: Spot | null) {
  if (!s) return '<p class="muted">Para ver a fila e as playlists, conecte o Spotify em Painel, Sherex.</p>'
  if (s.loading) return '<p class="muted">Carregando a fila</p>'
  if (s.problem) return `<p class="muted" role="status">${escape(s.problem)}</p>`
  const next = s.next ?? [], lists = s.lists ?? [], view = next.length ? tab : 'lists'
  if (!next.length && !lists.length) return ''
  const rows = view === 'next' ? next.map(t => line('song', t.uri, t.image, t.title, t.by)) : lists.map(l => line('list', l.uri, l.image, l.name, l.uri === s.context ? 'Tocando agora' : '', l.uri === s.context))
  return `<div><div class="choices">${next.length ? `<button data-action="tab" data-value="next" aria-pressed="${view === 'next'}">A seguir</button>` : ''}<button data-action="tab" data-value="lists" aria-pressed="${view === 'lists'}">Playlists</button></div>
    <div class="queue">${rows.join('')}</div></div>
    ${s.library ? '' : `<div class="row grant"><small class="muted">${granting ? 'Autorize no navegador que se abriu.' : 'Falta uma permissão para o coração mostrar as músicas já salvas.'}</small><button class="pill" data-action="grant" data-value="">${granting ? 'Tentar de novo' : 'Autorizar'}</button></div>`}`
}

function player() {
  const m = state.media, s = state.spot, alert = problem ? `<p role="alert">${escape(problem)}</p>` : ''
  if (!m && state.player) return `${head('Spotify')}${alert}<div class="player">${art(state.player)}<span><b>Pronto para tocar</b><span class="muted">Continua de onde você parou.</span></span></div>
    ${keys(false)}${shelf(s)}`
  if (!m) return `${head('Tocando agora')}<p class="muted">Nada tocando. Quando houver música ou vídeo, os controles aparecem aqui.</p>`
  return `${head(m.spotify ? 'Spotify' : 'Tocando agora')}${alert}<div class="player">${cover ? `<img src="${cover}" alt="">` : ''}<span>${m.spotify && s?.from ? `<small class="muted">${escape(s.from)}</small>` : ''}<b>${escape(m.title)}</b><span class="muted">${escape(m.artist)}</span></span>${m.spotify ? heart() : ''}</div>
    ${m.end ? `<label class="seek"><input type="range" min="0" max="${m.end}" data-slide="seek" aria-label="Posição"><span class="num muted" data-text="now"></span><span class="num muted">${clock(m.end)}</span></label>` : ''}
    ${keys(m.playing, m.spotify ? s : null)}
    ${typeof m.volume === 'number' ? slider('player', m.spotify ? 'Volume do Spotify' : 'Volume da música', '<path d="M2.5 6.2v3.6h2.3L8 12.6V3.4L4.8 6.2zM10.3 6.2a2.6 2.6 0 0 1 0 3.6M12.2 4.4a5.2 5.2 0 0 1 0 7.2"/>') : ''}
    ${m.spotify ? shelf(s) : ''}`
}

const wifi = () => `${head('Redes Wi-Fi', round('view', 'controls', 'Voltar aos controles', '<path d="M10 3.5L5.5 8l4.5 4.5"/>'))}
  ${problem ? `<p role="alert">${escape(problem)}</p>` : ''}${state.networks?.length ? `<div class="nets">${state.networks.map(n => `<button data-action="join" data-value="${escape(n.name)}" aria-pressed="${n.on}">${icon(SWITCHES.wifi[1])}<span>${escape(n.name)}</span><small>${n.on ? 'Conectada' : n.known ? '' : 'Pede senha'}</small></button>`).join('')}</div>` : '<p class="muted">O Windows não informou as redes por perto.</p>'}`

export function renderSheet(c: Config) {
  const body: Record<string, () => string> = {
    sound, controls, calendar, weather, system, apps: launcher, notes: bell, media: player, wifi,
    settings: () => `${head('Ilha', round('view', 'controls', 'Voltar aos controles', '<path d="M10 3.5L5.5 8l4.5 4.5"/>'))}${renderIsland(c)}<div class="choices"><button data-action="panel" data-value="">Abrir o MyWindows</button></div>`,
  }
  return `<div class="sheet scroll" data-sheet="${state.sheet ?? ''}">${body[state.sheet ?? '']?.() ?? ''}</div>`
}

/** Os ícones chegam um a um e ficam guardados enquanto a folha existir. */
let loading = false
async function paintIcons(card: HTMLElement) {
  const put = (c: HTMLCanvasElement, b: ImageBitmap | null | undefined) => { if (b) c.getContext('2d')!.drawImage(b, 0, 0, 48, 48); c.dataset.done = '1' }
  const waiting = () => [...card.querySelectorAll<HTMLCanvasElement>('[data-icon]:not([data-done])')]
  waiting().forEach(c => { if (icons.has(c.dataset.icon!)) put(c, icons.get(c.dataset.icon!)) })
  if (loading) return
  loading = true
  const next = async () => {
    for (let c = waiting().find(c => !icons.has(c.dataset.icon!)); c; c = waiting().find(c => !icons.has(c.dataset.icon!))) {
      const id = c.dataset.icon!
      icons.set(id, null)
      try {
        const data = await invoke<ArrayBuffer>('app_icon', { id }), [w, h] = new Uint32Array(data, 0, 2)
        icons.set(id, await createImageBitmap(new ImageData(new Uint8ClampedArray(data, 8), w, h)))
      } catch { /* sem ícone, fica só o nome */ }
      card.querySelectorAll<HTMLCanvasElement>('[data-icon]').forEach(c => { if (c.dataset.icon === id) put(c, icons.get(id)) })
    }
  }
  await Promise.all([next(), next(), next(), next()])
  loading = false
}

/** Números mudam no lugar, sem refazer a tela debaixo do dedo. */
export function fillSheet(card: HTMLElement) {
  paintIcons(card)
  const values: Record<string, number | null | undefined> = { seek: state.media?.now, player: state.media?.volume, volume: state.volume?.level, brightness: state.brightness, cpu: state.cpu, memory: state.memory, gpu: state.gpu }
  card.querySelectorAll<HTMLInputElement>('[data-slide]').forEach(el => {
    const v = values[el.dataset.slide!] ?? 0
    if (!el.matches(':active')) el.value = String(v)
    el.style.setProperty('--at', `${+el.value / +el.max * 100}%`)
  })
  const now = card.querySelector('[data-text="now"]')
  if (now) now.textContent = clock(state.media?.now ?? 0)
  card.querySelectorAll<HTMLElement>('[data-text]:not([data-text="now"])').forEach(el => { const v = values[el.dataset.text!]; el.textContent = typeof v === 'number' ? `${v}%` : '' })
  card.querySelectorAll<HTMLElement>('[data-meter]').forEach(el => { el.style.width = `${values[el.dataset.meter!] ?? 0}%` })
}

export async function startSheet(card: HTMLElement, config: () => Config, render: () => void, ready: () => void) {
  const show = () => { render(); ready() }
  let sending = 0
  card.addEventListener('input', e => {
    const el = e.target as HTMLInputElement, name = el.dataset.slide
    if (el.dataset.keep === 'apps') { query = el.value; sure = ''; menu = null; return show() }
    if (!name) return
    el.style.setProperty('--at', `${+el.value / +el.max * 100}%`)
    if (name === 'seek') { clearTimeout(sending); sending = window.setTimeout(() => act('seek', +el.value), 150); return }
    card.querySelector(`[data-text="${name}"]`)!.textContent = `${el.value}%`
    clearTimeout(sending)
    // O monitor leva um tempo para obedecer; o volume é na hora.
    sending = window.setTimeout(() => act(`${name}-set`, +el.value), name === 'brightness' ? 120 : 15)
  })
  const fail = (e: unknown) => { problem = String(e); show() }
  const launch = (id: string, admin = false) => {
    menu = null
    recent = [id, ...recent.filter(r => r !== id)].slice(0, 12)
    localStorage.setItem('recent', JSON.stringify(recent))
    invoke('app_open', { id, admin }).catch(fail)
  }
  const MENU = { w: 220, h: 78 }
  card.addEventListener('contextmenu', e => {
    const tile = (e.target as Element).closest<HTMLElement>('.app'), box = card.querySelector('.sheet')
    if (state.sheet !== 'apps' || !tile || !box) return
    const r = box.getBoundingClientRect()
    menu = { id: tile.dataset.value!, x: Math.max(0, Math.min(e.clientX - r.left, r.width - MENU.w)), y: Math.max(0, Math.min(e.clientY - r.top, r.height - MENU.h)) + box.scrollTop }
    still()
  })
  /** Redesenha sem voltar a lista ao começo. */
  const still = () => { const top = card.querySelector('.grid')?.scrollTop ?? 0; show(); card.querySelector('.grid')!.scrollTop = top }
  const dismiss = () => { if (menu) { menu = null; still() } }
  card.addEventListener('pointerdown', e => { if (e.button === 0 && !(e.target as Element).closest('.app-menu')) dismiss() })
  card.addEventListener('wheel', dismiss, { passive: true })
  /** Busca o que a folha aberta precisa e mostra assim que chega. */
  const load = async () => {
    const view = state.sheet
    month = 0
    query = problem = sure = ''
    menu = null
    const box = card.querySelector<HTMLInputElement>('[data-keep="apps"]')
    if (box) box.value = ''
    show()
    try {
      if (view === 'apps') { focusSearch(); apps = await invoke<Entry[]>('apps_list') }
      if (view === 'notes') {
        notes = await invoke<Note[]>('notes_list', { cleared: config().island.cleared })
        const seen = Math.max(0, ...notes.map(n => n.id))
        if (seen > config().island.seen) updateConfig({ island: { seen } })
      }
      if (view === 'media') { if (!state.media) act('player-open'); await loadCover() }
    } catch (e) { problem = String(e) }
    if (state.sheet === view) { show(); if (view === 'apps') focusSearch() }
  }
  const focusSearch = () => card.querySelector<HTMLInputElement>('[data-keep="apps"]')?.focus()
  const loadCover = async () => {
    URL.revokeObjectURL(cover)
    cover = ''
    try { cover = URL.createObjectURL(new Blob([await invoke<ArrayBuffer>('media_cover')])) } catch { /* sem capa */ }
    show()
  }
  card.addEventListener('keydown', e => {
    if (state.sheet !== 'apps') return
    if (e.key === 'Escape' && menu) { e.stopPropagation(); return dismiss() }
    const tiles = [...card.querySelectorAll<HTMLElement>('.app')], at = tiles.indexOf(document.activeElement as HTMLElement)
    const typing = (e.target as HTMLElement).dataset?.keep === 'apps'
    // O mesmo atalho do Windows para abrir como administrador.
    if (e.key === 'Enter' && e.ctrlKey && e.shiftKey) {
      const id = typing ? query.trim() && matches()[0]?.id : tiles[at]?.dataset.value
      if (id) { e.preventDefault(); launch(id, true) }
      return
    }
    if (e.key === 'Enter' && typing) { if (query.trim() && matches()[0]) launch(matches()[0].id); return }
    const step = ({ ArrowDown: typing ? 1 : 6, ArrowUp: -6, ArrowRight: 1, ArrowLeft: -1 } as Record<string, number>)[e.key]
    if (!step || typing && e.key !== 'ArrowDown') return
    e.preventDefault()
    if (at + step < 0) focusSearch()
    else tiles[Math.min(tiles.length - 1, at + step)]?.focus()
  })
  addEventListener('focus', () => { if (state.sheet === 'apps') focusSearch() })
  onAction(card, (action, value) => {
    if (actIsland(action, value, config())) return
    if (action === 'close') closeWindow()
    if (action === 'act') act(value)
    if (action === 'tab') { tab = value; show() }
    if (action === 'grant') { granting = true; problem = ''; show(); invoke('spotify_connect', { client: '' }).catch(e => { granting = false; fail(e) }) }
    if (['shuffle', 'repeat', 'list', 'song'].includes(action)) {
      const s = state.spot, next = s?.next ?? []
      problem = ''
      // Muda na hora; a resposta do Spotify confirma ou corrige.
      if (s && action === 'shuffle') s.shuffle = value === 'true'
      if (s && action === 'repeat') s.repeat = value as Spot['repeat']
      show()
      invoke('spotify_act', { name: action, value, from: action === 'song' ? s?.context ?? null : null, uris: next.slice(next.findIndex(t => t.uri === value)).map(t => t.uri) }).catch(fail)
    }
    if (action === 'view') view(value)
    if (action === 'app') launch(value)
    if (action === 'admin') launch(value, true)
    if (action === 'output') invoke('pick_output', { id: value }).catch(fail)
    if (action === 'join') invoke('join_wifi', { name: value }).then(() => { problem = ''; show() }, fail)
    if (action === 'clear') { updateConfig({ island: { cleared: Math.max(0, ...notes!.map(n => n.id)) } }); notes = []; show() }
    // O primeiro clique só pergunta; o segundo desliga.
    if (action === 'power') { if (sure === value) invoke('power', { name: value }).catch(fail); else { sure = value; show() } }
    if (action === 'panel') { closeWindow(); openPanel() }
    if (action === 'month') { month = +value ? month + +value : 0; show() }
  })
  startOrder(card, order => updateConfig({ island: { items: order } }))
  startCity(card, show, city => updateConfig({ island: { city } }))
  getCurrentWindow().listen<string | null>('spotify', e => { granting = false; problem = e.payload ?? ''; show() })
  getCurrentWindow().listen<State>('island', ({ payload }) => {
    const other = payload.sheet && payload.sheet !== state.sheet, song = state.media?.title
    state = { ...state, ...payload }
    if (other) return load()
    if (state.sheet === 'media' && state.media?.title !== song) loadCover()
    if (state.sheet) show()
  })
  state = await invoke<State | null>('island_state') ?? {}
  load()
}
