import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { closeWindow, openLink } from '../core/api'
import { controls, onAction } from '../core/form'
import { text, escape } from './text'
import { around, attach, dots, findDots, hue, look, pickDot, setNet, whole, type Net } from './graph'
import './brain.css'

/** Uma nota do cérebro. `head` traz o cabeçalho dela: situação, projeto, destino, data e perfil. */
interface Note { id: string; place: string; folder: string; title: string; about: string; group: string; link: string; head: Record<string, string>; pics: number; read: boolean }
interface Shelf { places: { name: string; manages: boolean; count: number }[]; notes: Note[] }
interface Moved { from: string; to: string }
interface Change { state?: string; goal?: string; projects?: string[]; themes?: string[] }
/** Uma nota pode estar em vários projetos (trabalho) e em vários temas (assuntos da pessoa). */
type Kind = 'projects' | 'themes'
type Sets = Record<Kind, string[]>

const LATER = 'a definir'
const GOALS: Record<string, string> = { pauta: 'Pauta', 'formato-e-conteudo': 'Formato e conteúdo', 'referencia-visual': 'Referência visual', ferramenta: 'Ferramenta', melhoria: 'Melhoria', concorrente: 'Concorrente' }
const STATES: Record<string, string> = { nova: 'Nova', revisada: 'Revisada pela IA', referencia: 'Referência', aprovada: 'Aprovada', adiada: 'Adiada', 'em-uso': 'Em uso', descartada: 'Descartada' }
const WAITING = new Set(['nova', 'revisada', 'referencia'])
const PAGE = 48
const FIELD: Record<Kind, string> = { projects: 'projeto', themes: 'tema' }
const TITLE: Record<Kind, [string, string, string]> = { projects: ['Projetos', 'Projeto', 'Outro projeto'], themes: ['Temas', 'Tema', 'Outro tema'] }
const KINDS: Kind[] = ['projects', 'themes']
/** Projetos e temas criados que ainda não têm nota. */
const made: Sets = { projects: [], themes: [], ...JSON.parse(localStorage.getItem('brain-made') ?? '{}') }
const keep = () => localStorage.setItem('brain-made', JSON.stringify(made))

const icon = (d: string) => `<svg viewBox="0 0 16 16">${d}</svg>`
const I = {
  search: icon('<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>'),
  check: icon('<path d="M3 8.5l3.2 3.2L13 5"/>'),
  back: icon('<path d="M10 3.5L5.5 8l4.5 4.5"/>'),
  next: icon('<path d="M6 3.5L10.5 8L6 12.5"/>'),
  plus: icon('<path d="M8 3.5v9M3.5 8h9"/>'),
  whole: icon('<path d="M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10"/>'),
  again: icon('<path d="M13 8a5 5 0 1 1-1.6-3.7M13 2.5v3h-3"/>'),
}

let shelf: Shelf = { places: [], notes: [] }
let view = 'graph', inside: { kind: Kind; name: string } | null = null, naming: Kind | '' = '', place = '', goal = '', query = '', many = PAGE
let dot = -1, drawn = false, tied = 40
let open = '', body = '', shot = 0, picking = false, busy = '', problem = '', sure = false
let picked = new Set<string>(), draft: Sets = { projects: [], themes: [] }, bulk: Sets & { goal: string } = { projects: [], themes: [], goal: '' }
let undo: { text: string; run: () => Promise<unknown> } | null = null
let root: HTMLElement, loaded = false

const button = (action: string, value: string, inside: string, extra = '') => `<button data-action="${action}" data-value="${escape(value)}" ${extra}>${inside}</button>`
const byId = (id: string) => shelf.notes.find(n => n.id === id)
const manages = (n: Note) => shelf.places.some(p => p.name === n.place && p.manages)
const chosenOf = (n: Note, kind: Kind) => (n.head[FIELD[kind]] ?? '').split(',').map(p => p.trim()).filter(p => p && p !== LATER)
const setsOf = (n: Note): Sets => ({ projects: chosenOf(n, 'projects'), themes: chosenOf(n, 'themes') })
/** Falta arrumar só o que não está em projeto nem em tema. */
const loose = (n: Note) => n.head.projeto === LATER && !chosenOf(n, 'themes').length
const within = (n: Note, kind: Kind) => kind === 'projects' && loose(n) ? [LATER] : chosenOf(n, kind)
/** O que mudou na escolha em relação ao que a nota tem. */
const changed = (n: Note): Change => Object.fromEntries(KINDS.filter(k => !same(draft[k], chosenOf(n, k))).map(k => [k, draft[k]]))
const waits = (n: Note) => manages(n) && WAITING.has(n.head.status ?? '')
const same = (a: string[], b: string[]) => a.length === b.length && a.every(x => b.includes(x))
const plain = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase()
const counted = <T>(list: T[], keys: (x: T) => string[]) => {
  const all = new Map<string, number>()
  for (const x of list) for (const k of keys(x)) all.set(k, (all.get(k) ?? 0) + 1)
  return [...all].sort((a, b) => b[1] - a[1])
}

/** Se um texto combina com a busca. */
function asked() {
  // Formas da mesma palavra valem: "edição" também acha "editar".
  const words = plain(query).split(/\s+/).filter(w => w.length > 2 || /\d/.test(w)).map(w => w.length < 5 ? [w] : [w.replace(/(s|[aeiou]r?|cao|coes)$/, ''), w.replace(/ic(ao|oes)$/, 'it')].filter(x => x.length > 3))
  return (s: string) => { const all = plain(s); return words.every(forms => forms.some(w => all.includes(w))) }
}

/** O que a coluna da esquerda e a busca deixam passar. O destino fica de fora para as contagens dele. */
function base() {
  const has = asked()
  return shelf.notes.filter(n => (view !== 'waiting' || waits(n)) && (!place || n.place === place) && (!inside || within(n, inside.kind).includes(inside.name))
    && has(`${n.title} ${n.about} ${n.group} ${n.head.perfil ?? ''} ${n.head.projeto ?? ''} ${n.head.tema ?? ''} ${GOALS[n.head.destino] ?? ''} ${n.folder}`))
}
/** Na fila, vem primeiro o que já tem resumo: é o que dá para decidir sem abrir o original. */
const shown = () => { const all = base().filter(n => !goal || n.head.destino === goal); return view === 'waiting' ? all.sort((a, b) => +b.read - +a.read) : all }
const options = (kind: Kind) => [...new Set([...counted(shelf.notes, n => chosenOf(n, kind)).map(([p]) => p), ...made[kind]])]

/* Desenho */

export const renderBrain = () => `<div class="panel brain"><nav><strong>Cérebro</strong><div class="scroll" data-part="rail"></div></nav>
  <div class="content"><div class="brain-top"><label class="brain-search">${I.search}<input class="search" type="search" placeholder="Buscar por tema, ferramenta, perfil ou projeto" aria-label="Buscar no cérebro" spellcheck="false"></label><span data-part="tools"></span>
    ${controls}</div>
    <div class="brain-body"><div class="scroll brain-list" data-part="list"></div><aside class="scroll brain-note" data-part="note"></aside></div><div data-part="foot"></div></div></div>`

const part = (name: string) => root.querySelector<HTMLElement>(`[data-part="${name}"]`)!
const last: Record<string, string> = {}
function put(name: string, html: string) {
  if (last[name] === html) return false
  last[name] = html
  const el = part(name), active = document.activeElement as HTMLElement | null, mine = active && el.contains(active)
  const focus = mine && active.dataset.action ? `[data-action="${active.dataset.action}"][data-value="${CSS.escape(active.dataset.value ?? '')}"]` : ''
  const typed = mine && active instanceof HTMLInputElement ? { value: active.value, at: active.dataset.make ? '[data-make]' : `[data-new="${active.dataset.new}"]` } : null
  el.innerHTML = html
  if (typed) { const field = el.querySelector<HTMLInputElement>(typed.at); if (field) { field.value = typed.value; field.focus() } }
  else if (focus) el.querySelector<HTMLElement>(focus)?.focus({ focusVisible: false } as FocusOptions)
  return true
}

function rail() {
  const line = (action: string, value: string, label: string, n: number, on: boolean) => button(action, value, `<span>${escape(label)}</span><small class="num">${n}</small>`, `aria-current="${on}"`)
  const scope = shelf.notes.filter(n => (view !== 'waiting' || waits(n)) && (!place || n.place === place))
  const group = (kind: Kind) => {
    const all = counted(scope, n => within(n, kind)).sort((a, b) => +(b[0] === LATER) - +(a[0] === LATER) || b[1] - a[1])
    for (const p of [...made[kind], ...(inside?.kind === kind ? [inside.name] : [])]) if (!all.some(([x]) => x === p)) all.push([p, 0])
    return `<div class="brain-group"><h2>${TITLE[kind][0]}</h2>${button('naming', kind, I.plus, `class="round" aria-label="Criar ${TITLE[kind][1].toLowerCase()}" title="Criar ${TITLE[kind][1].toLowerCase()}"`)}</div>
      ${naming === kind ? `<input class="search brain-new" data-make="${kind}" placeholder="Nome do ${TITLE[kind][1].toLowerCase()}" aria-label="Nome do ${TITLE[kind][1].toLowerCase()}" maxlength="60" spellcheck="false">` : ''}
      ${all.map(([p, n]) => line(kind, p, p === LATER ? 'A definir' : p, n, inside?.kind === kind && inside.name === p)).join('')}`
  }
  const ways = `${button('view', 'graph', '<span>Rede</span>', `aria-current="${view === 'graph'}"`)}${line('view', 'waiting', 'Para decidir', shelf.notes.filter(waits).length, view === 'waiting')}${line('view', 'all', 'Todas as notas', shelf.notes.length, view === 'all')}`
  if (view === 'graph') return `${ways}<h2>Listas</h2>${tops('list')}<h2>Projetos</h2>${tops('project')}`
  return `${ways}
    ${KINDS.map(group).join('')}
    ${view === 'all' && shelf.places.length > 1 ? `<h2>Pastas</h2>${shelf.places.map(p => line('place', p.name, p.name, p.count, place === p.name)).join('')}` : ''}`
}

/* Rede */

/** Listas ou projetos, do que tem mais ligações para o que tem menos. */
function tops(kind: 'list' | 'project') {
  const all = dots().map((d, i) => ({ d, i, n: 0 })).filter(x => x.d.kind === kind)
  for (const x of all) x.n = kind === 'list' ? dots().filter(d => d.kind === 'item' && d.list === x.i).length : around(x.i).length
  return all.sort((a, b) => b.n - a.n).map(({ d, i, n }) => button('dot', String(i), `<span>${kind === 'list' ? `<i class="brain-dot" style="background:${hue(i)}"></i>` : ''}${escape(d.name)}</span><small class="num">${n}</small>`, `aria-current="${dot === i}"`)).join('')
}

const SORT = { project: 'Projeto', list: 'Lista', part: 'Parte da lista', item: 'Item', note: 'Anotação' }
const MANY = { project: 'Projetos', list: 'Lista', part: 'Partes', item: 'Itens', note: 'Anotações' }
function dotNote() {
  const d = dots()[dot]
  if (!d) return ''
  const groups = (['project', 'list', 'part', 'item', 'note'] as const).map(k => ({ k, some: around(dot).filter(i => dots()[i].kind === k) })).filter(g => g.some.length)
  return `<div class="row"><span class="muted">${escape(d.list !== null && d.kind !== 'list' ? dots()[d.list].name : SORT[d.kind])}</span></div><h1>${escape(d.name)}</h1>
    ${d.about ? `<section class="brain-text"><p>${escape(d.about)}</p></section>` : ''}
    ${d.link || d.file ? `<div class="choices">${/^https?:/.test(d.link) ? button('link', d.link, 'Ver o original') : ''}${d.file ? button('dot-file', d.file, 'Abrir o arquivo') : ''}</div>` : ''}
    ${groups.map(({ k, some }) => `<section><h2>${MANY[k]}</h2><div class="brain-ties">${some.slice(0, tied).map(i => button('dot', String(i), escape(dots()[i].name))).join('')}</div>${some.length > tied ? button('ties', '', `Mostrar mais ${some.length - tied}`, 'class="text"') : ''}</section>`).join('')}`
}

function tile(n: Note) {
  const tags = [...KINDS.flatMap(k => chosenOf(n, k)), loose(n) ? 'A definir' : '', GOALS[n.head.destino]].filter(Boolean)
  const on = picking ? picked.has(n.id) : open === n.id
  return `<button class="brain-card" data-action="${picking ? 'pick' : 'open'}" data-value="${escape(n.id)}" aria-pressed="${on}">
    ${n.pics ? `<canvas data-pic="${escape(n.id)}" width="4" height="5"></canvas>` : `<span class="brain-words muted">${escape(n.about || n.group || n.title)}</span>`}
    ${picking && on ? `<i>${I.check}</i>` : ''}<b>${escape(n.title)}</b><small class="muted">${escape(tags.join(', ') || n.place)}</small></button>`
}

function list() {
  if (view === 'graph') return drawn && !dots().length ? '<p class="muted brain-empty">Ainda não há listas nem projetos para mostrar.</p>' : '<canvas class="brain-graph" role="img" aria-label="Rede do cérebro. As listas e os projetos ao lado fazem o mesmo pelo teclado."></canvas>'
  if (!loaded) return '<p class="muted brain-empty">Lendo as notas…</p>'
  if (!shelf.notes.length) return '<p class="muted brain-empty">O cérebro ainda não tem notas. As pastas ficam em cerebro.json, na pasta de dados do Sherex.</p>'
  const goals = counted(base(), n => n.head.destino in GOALS ? [n.head.destino] : []), all = shown()
  if (goal && !goals.some(([g]) => g === goal)) goals.push([goal, 0])
  const chips = goals.length ? `<div class="choices">${goals.map(([g, n]) => button('goal', g, `${GOALS[g]} <small class="num">${n}</small>`, `aria-pressed="${goal === g}"`)).join('')}</div>` : ''
  if (!all.length && inside && !goal && !query && made[inside.kind].includes(inside.name) && !shelf.notes.some(n => chosenOf(n, inside!.kind).includes(inside!.name))) return `<div class="brain-empty"><p class="muted">Nenhuma nota aqui ainda. Em Todas as notas, toque em Selecionar, marque as notas e escolha "${escape(inside.name)}".</p><div class="choices">${button('unmake', '', `Apagar ${TITLE[inside.kind][1].toLowerCase()}`)}</div></div>`
  if (!all.length) return `${chips}<p class="muted brain-empty">${view === 'waiting' && !inside && !goal && !query ? 'Nada esperando decisão.' : 'Nenhuma nota com esses filtros.'}</p>`
  return `${chips}<div class="brain-grid">${all.slice(0, many).map(tile).join('')}</div>${all.length > many ? button('more', '', `Mostrar mais ${Math.min(PAGE, all.length - many)}`, 'class="text"') : ''}`
}

/** Os que já existem e um campo para outro. `where` diz se é a nota aberta ou a seleção. */
function picker(where: 'own' | 'bulk', kind: Kind, chosen: string[]) {
  const action = `${where}-${kind}`, all = [...new Set([...options(kind), ...chosen])]
  return `<div class="choices">${all.map(p => button(action, p, escape(p), `aria-pressed="${chosen.includes(p)}"`)).join('')}<input class="search brain-new" data-new="${action}" placeholder="${TITLE[kind][2]}" aria-label="${TITLE[kind][2]}" maxlength="60" spellcheck="false"></div>`
}
const goals = (action: string, chosen: string) => `<div class="choices">${Object.entries(GOALS).map(([g, label]) => button(action, g, label, `aria-pressed="${chosen === g}"`)).join('')}</div>`

function note() {
  if (view === 'graph') return dotNote()
  const n = byId(open)
  if (!n || picking) return ''
  const mine = manages(n), state = n.head.status ?? '', all = shown(), at = all.indexOf(n)
  const decide = (s: string, label: string, key: string) => button('state', s, label, `aria-pressed="${state === s}" title="Tecla ${key}" ${busy ? 'disabled' : ''}`)
  return `<div class="row"><span class="muted">${escape([n.head.perfil && `@${n.head.perfil}`, n.head.data, n.group].filter(Boolean).join(', ') || n.folder || n.place)}</span>
      <span class="brain-steps">${button('step', '-1', I.back, `class="round" aria-label="Nota anterior" ${at > 0 ? '' : 'disabled'}`)}${button('step', '1', I.next, `class="round" aria-label="Próxima nota" ${at < all.length - 1 ? '' : 'disabled'}`)}</span></div>
    <h1>${escape(n.title)}</h1>
    ${n.pics ? `<div class="brain-shot"><canvas data-pic="${escape(n.id)}" data-at="${shot}" width="4" height="5"></canvas>${n.pics > 1 ? `<div>${button('shot', '-1', I.back, `class="round" aria-label="Imagem anterior" ${shot ? '' : 'disabled'}`)}<span class="num">${shot + 1} de ${n.pics}</span>${button('shot', '1', I.next, `class="round" aria-label="Próxima imagem" ${shot < n.pics - 1 ? '' : 'disabled'}`)}</div>` : ''}</div>` : ''}
    ${mine ? `<section><h2>Decisão</h2><div class="choices">${decide('aprovada', 'Aprovar', 'A')}${decide('adiada', 'Adiar', 'D')}${decide('descartada', 'Descartar', 'X')}</div>
      ${state && !['aprovada', 'adiada', 'descartada'].includes(state) ? `<p class="muted">Agora está como ${(STATES[state] ?? state).toLowerCase()}.</p>` : ''}</section>
    ${KINDS.map(k => `<section><h2>${TITLE[k][1]}</h2>${picker('own', k, draft[k])}</section>`).join('')}
    ${Object.keys(changed(n)).length ? button('save', '', busy || 'Salvar', `class="solid" ${busy ? 'disabled' : ''}`) : ''}
    <section><h2>Para que serve</h2>${goals('own-goal', n.head.destino ?? '')}</section>` : ''}
    <section class="brain-text">${body}</section>
    <div class="choices">${/^https?:/.test(n.link) ? button('link', n.link, 'Ver o original') : ''}${button('file', '', 'Abrir o arquivo')}${mine ? button('remove', '', sure ? 'Confirmar remoção' : 'Remover', busy ? 'disabled' : '') : ''}</div>`
}

function tools() {
  const again = button('refresh', '', I.again, `class="round ${busy === 'Lendo' ? 'turning' : ''}" aria-label="Ler as pastas de novo" title="Ler as pastas de novo"`)
  if (view === 'graph') return `${button('whole', '', I.whole, 'class="round" aria-label="Ver tudo" title="Ver tudo"')}${again}`
  if (!shelf.places.some(p => p.manages)) return ''
  return `${again}${button('picking', '', picking ? 'Cancelar' : 'Selecionar', `class="pill" aria-pressed="${picking}"`)}`
}

function foot() {
  const said = problem ? `<div class="brain-said" role="alert"><span>${escape(problem)}</span>${button('hush', '', 'Fechar')}</div>` : undo ? `<div class="brain-said" role="status"><span>${escape(undo.text)}</span>${button('undo', '', 'Desfazer')}${button('hush', '', 'Fechar')}</div>` : ''
  if (!picking) return said
  const n = chosen().length, all = shown().filter(manages).length
  return `${said}<div class="brain-bulk"><div class="row"><b>${n === 1 ? '1 selecionada' : `${n} selecionadas`}</b>${button('all', '', n === all ? 'Limpar' : `Selecionar as ${all}`, 'class="text"')}</div>
    ${KINDS.map(k => `<h2>${TITLE[k][1]}</h2>${picker('bulk', k, bulk[k])}`).join('')}<h2>Para que serve</h2>${goals('bulk-goal', bulk.goal)}
    <div class="choices">${button('apply', '', busy || 'Aplicar', `class="solid" ${busy || !n || !bulk.projects.length && !bulk.themes.length && !bulk.goal ? 'disabled' : ''}`)}${button('bulk-remove', '', sure ? `Confirmar: remover ${n}` : 'Remover', busy || !n ? 'disabled' : '')}</div>
    <p class="muted">O que você escolher substitui o que a nota tinha. O resto não muda.</p></div>`
}

/** Só conta o que está nos filtros de agora: o que saiu de vista não muda. */
const chosen = () => shown().filter(n => picked.has(n.id) && manages(n)).map(n => n.id)

function draw() {
  put('rail', rail())
  put('tools', tools())
  if (put('list', list())) pictures(part('list'))
  if (put('note', note())) pictures(part('note'))
  const web = part('list').querySelector<HTMLCanvasElement>('.brain-graph')
  if (web) attach(web, i => choose(i))
  part('list').classList.toggle('holds-graph', !!web)
  part('note').hidden = view === 'graph' ? dot < 0 : !byId(open) || picking
  put('foot', foot())
}

/* Imagens: só as que estão à vista, já no tamanho em que aparecem */

const kept = new Map<string, ImageBitmap>()
async function fill(c: HTMLCanvasElement) {
  const id = c.dataset.pic!, at = +(c.dataset.at ?? 0), big = 'at' in c.dataset, key = `${id}|${at}|${big}`
  try {
    let pic = kept.get(key)
    if (!pic) {
      const blob = new Blob([await invoke<ArrayBuffer>('brain_picture', { id, at })])
      pic = await createImageBitmap(blob, { resizeWidth: big ? 640 : 300, resizeQuality: 'medium' })
    }
    kept.delete(key)
    kept.set(key, pic)
    if (kept.size > 150) { const [old, bitmap] = kept.entries().next().value!; kept.delete(old); bitmap.close() }
    c.width = pic.width
    c.height = pic.height
    c.getContext('2d')!.drawImage(pic, 0, 0)
    c.classList.add('ready')
  } catch { c.classList.add('missing') }
}
const watch = new IntersectionObserver(seen => { for (const s of seen) if (s.isIntersecting) { watch.unobserve(s.target); fill(s.target as HTMLCanvasElement) } }, { rootMargin: '200px' })
const pictures = (el: HTMLElement) => { watch.disconnect(); root.querySelectorAll<HTMLCanvasElement>('canvas[data-pic]:not(.ready, .missing)').forEach(c => el.contains(c) || part('list').contains(c) ? watch.observe(c) : 0) }

/* Ações */

function choose(i: number, move = false) {
  dot = i
  tied = 40
  draw()
  part('note').scrollTop = 0
  // O painel ao lado muda a largura do desenho: a vista só vai até o ponto depois disso.
  requestAnimationFrame(() => requestAnimationFrame(() => pickDot(i, move)))
}
/** A busca acende os pontos que combinam. */
function lightUp() {
  const has = asked()
  findDots(query.trim() ? new Set(dots().map((d, i) => has([d.name, d.about, ...(d.kind === 'item' ? around(i).filter(n => dots()[n].kind === 'part').map(n => dots()[n].name) : [])].join(' ')) ? i : -1).filter(i => i >= 0)) : null)
}
async function weave() {
  try { setNet(await invoke<Net>('brain_graph')); dot = -1; drawn = true; draw(); look(); lightUp() } catch (e) { fail(e) }
  draw()
}

const fail = (e: unknown) => { problem = String(e) }
async function load(fresh: boolean) {
  if (busy) return
  busy = 'Lendo'
  draw()
  try { shelf = await invoke<Shelf>('brain_notes', { fresh }); loaded = true } catch (e) { fail(e); loaded = true }
  busy = ''
  draw()
  if (view === 'graph') await weave(); else drawn = false
}

async function show(id: string) {
  open = id
  shot = 0
  sure = false
  body = ''
  draft = byId(id) ? setsOf(byId(id)!) : { projects: [], themes: [] }
  draw()
  part('note').scrollTop = 0
  if (!id) return
  try { const got = text(await invoke<string>('brain_note', { id })); if (open === id) body = got } catch (e) { fail(e) }
  draw()
}

function merge(news: Note[]) {
  const by = new Map(news.map(n => [n.id, n]))
  shelf.notes = shelf.notes.map(n => by.get(n.id) ?? n)
}

/** Grava em partes, para o que já foi aparecer logo. Devolve se tudo foi gravado. */
async function change(ids: string[], what: Change) {
  problem = ''
  const before = ids.length
  try {
    for (let done = 0; done < before; done += 20) {
      busy = before > 20 ? `Gravando ${done} de ${before}` : 'Gravando'
      draw()
      const some = ids.slice(done, done + 20), news = await invoke<Note[]>('brain_edit', { ids: some, change: what })
      merge(news)
      if (news.length < some.length) throw `${some.length - news.length} ${some.length - news.length === 1 ? 'nota não foi gravada' : 'notas não foram gravadas'}. Tente de novo.`
    }
    return true
  } catch (e) { fail(e); return false } finally { busy = '' }
}

async function decide(state: string) {
  const n = byId(open)
  if (!n || !manages(n) || busy) return
  const all = shown(), next = all[all.indexOf(n) + 1] ?? all[all.indexOf(n) - 1], was = n.head.status ?? 'nova', { id, title } = n, had = setsOf(n)
  const extra = changed(n)
  if (!await change([id], { state, ...extra })) return draw()
  undo = { text: `${title.slice(0, 60)}: ${STATES[state].toLowerCase()}.`, run: async () => { await change([id], { state: was, ...Object.fromEntries(KINDS.filter(k => k in extra).map(k => [k, had[k]])) }); await show(id) } }
  // Na fila de decisão, a próxima já entra.
  if (view === 'waiting') return show(next?.id ?? '')
  draw()
}

async function remove(ids: string[]) {
  if (!sure) { sure = true; return draw() }
  sure = false
  busy = 'Removendo'
  draw()
  try {
    const moved = await invoke<Moved[]>('brain_remove', { ids }), gone = new Set(moved.map(m => m.from)), all = shown(), at = all.findIndex(n => n.id === open), next = all.slice(at + 1).find(n => !gone.has(n.id))
    shelf.notes = shelf.notes.filter(n => !gone.has(n.id))
    undo = { text: `${moved.length === 1 ? 'Uma nota saiu' : `${moved.length} notas saíram`} do cérebro. ${moved.length === 1 ? 'Ela está' : 'Elas estão'} em _apagados.`, run: async () => { await invoke('brain_restore', { moved }); await load(false) } }
    if (moved.length < ids.length) problem = `${ids.length - moved.length} não puderam ser movidas.`
    busy = ''
    if (picking) stop(); else if (gone.has(open)) return show(next?.id ?? '')
  } catch (e) { fail(e) }
  busy = ''
  draw()
}

const stop = () => { picking = false; picked = new Set(); bulk = { projects: [], themes: [], goal: '' }; sure = false }
const flip = (all: string[], p: string) => all.includes(p) ? all.filter(x => x !== p) : [...all, p]
const step = (by: number) => { const all = shown(), next = all[all.findIndex(n => n.id === open) + by]; if (next) show(next.id) }
const reset = () => { many = PAGE; part('list').scrollTop = 0 }

async function act(action: string, value: string) {
  if (action !== 'remove' && action !== 'bulk-remove') sure = false
  if (action === 'close') return closeWindow()
  if (action === 'minimize') return getCurrentWindow().minimize()
  if (action === 'open') return show(open === value ? '' : value)
  if (action === 'step') return step(+value)
  if (action === 'state') return decide(value)
  if (action === 'refresh') return load(true)
  if (action === 'link') return openLink(value)
  if (action === 'dot') return choose(+value, true)
  if (action === 'dot-file') return void invoke('brain_file', { id: value }).catch(e => { fail(e); draw() })
  if (action === 'ties') { tied = Infinity; return draw() }
  if (action === 'whole') return whole()
  if (action === 'file') return void invoke('brain_file', { id: open }).catch(e => { fail(e); draw() })
  if (action === 'remove') return remove([open])
  if (action === 'bulk-remove') return remove(chosen())
  if (action === 'undo' && undo) { const { run } = undo; undo = null; try { await run() } catch (e) { fail(e) } }
  if (action === 'hush') { problem = ''; undo = null }
  if (action === 'view') { view = value; inside = null; place = goal = ''; if (picking) stop(); reset(); draw(); if (view === 'graph') { if (drawn) { look(); lightUp() } else await weave() } }
  if (action === 'projects' || action === 'themes') { inside = inside?.kind === action && inside.name === value ? null : { kind: action, name: value }; goal = ''; reset() }
  if (action === 'naming') { naming = naming === value ? '' : value as Kind; draw(); return root.querySelector<HTMLInputElement>('[data-make]')?.focus() }
  if (action === 'unmake' && inside) { const { kind, name } = inside; made[kind] = made[kind].filter(p => p !== name); keep(); inside = null }
  if (action === 'place') { place = place === value ? '' : value; inside = null; goal = ''; reset() }
  if (action === 'goal') { goal = goal === value ? '' : value; reset() }
  if (action === 'more') many += PAGE
  if (action === 'shot') shot += +value
  const pick = /^(own|bulk)-(projects|themes)$/.exec(action)
  if (pick) { const set = pick[1] === 'own' ? draft : bulk, kind = pick[2] as Kind; set[kind] = flip(set[kind], value) }
  if (action === 'save' && byId(open)) await change([open], changed(byId(open)!))
  if (action === 'own-goal') await change([open], { goal: value })
  if (action === 'picking') { if (picking) stop(); else { picking = true; undo = null } }
  if (action === 'pick') { if (manages(byId(value)!)) { if (!picked.delete(value)) picked.add(value) } else problem = 'As notas dessa pasta são só para leitura aqui.' }
  if (action === 'all') { const all = shown().filter(manages); picked = chosen().length === all.length ? new Set() : new Set(all.map(n => n.id)) }
  if (action === 'bulk-goal') bulk.goal = bulk.goal === value ? '' : value
  if (action === 'apply') {
    const done = await change(chosen(), { ...Object.fromEntries(KINDS.filter(k => bulk[k].length).map(k => [k, bulk[k]])), ...(bulk.goal ? { goal: bulk.goal } : {}) })
    if (done) stop()
  }
  draw()
}

/** Um nome novo entra na escolha; um que já existe, com outra caixa, vira o existente. */
function add(field: HTMLInputElement) {
  const name = field.value.replace(/[,:#"'[\]{}]+/g, ' ').replace(/\s+/g, ' ').trim()
  field.value = ''
  if (!name || name.toLowerCase() === LATER) return
  const { make } = field.dataset, [where, kind] = make ? ['', make as Kind] : field.dataset.new!.split('-') as [string, Kind]
  const known = options(kind).find(p => p.toLowerCase() === name.toLowerCase()) ?? name
  if (make) {
    if (!options(kind).includes(known)) { made[kind].push(known); keep() }
    naming = ''
    field.blur()
    inside = { kind, name: known }
    view = 'all'
    place = goal = ''
    reset()
  } else { const set = where === 'own' ? draft : bulk; if (!set[kind].includes(known)) set[kind] = [...set[kind], known] }
  draw()
}

export function startBrain(card: HTMLElement) {
  root = card
  onAction(card, act)
  let wait = 0
  card.querySelector<HTMLInputElement>('.brain-search input')!.addEventListener('input', e => {
    clearTimeout(wait)
    wait = window.setTimeout(() => { query = (e.target as HTMLInputElement).value; reset(); draw(); if (view === 'graph') lightUp() }, 140)
  })
  card.addEventListener('keydown', e => { const field = e.target as HTMLInputElement; if (e.key === 'Enter' && (field.dataset.new || field.dataset.make)) { e.preventDefault(); add(field) } })
  addEventListener('keydown', e => {
    if (view === 'graph' || (e.target as Element).closest('input') || e.ctrlKey || e.altKey || e.metaKey || picking || !open) return
    const state = { a: 'aprovada', d: 'adiada', x: 'descartada' }[e.key.toLowerCase()]
    if (state) decide(state)
    else if (e.key === 'ArrowRight') step(1)
    else if (e.key === 'ArrowLeft') step(-1)
  })
  // O Esc fecha primeiro o que está aberto por dentro.
  addEventListener('keydown', e => {
    if (e.key === 'Escape' && view === 'graph' && dot >= 0) { e.stopImmediatePropagation(); return choose(-1) }
    if (e.key !== 'Escape' || view === 'graph' || !open && !picking && !naming) return
    e.stopImmediatePropagation()
    if (naming) { naming = ''; return draw() }
    if (picking) { stop(); draw() } else show('')
  }, true)
  // O vidro troca o texto entre claro e escuro conforme o que está atrás.
  new MutationObserver(() => { if (view === 'graph') { look(); draw() } }).observe(document.documentElement, { attributeFilter: ['data-tone', 'data-theme'] })
  draw()
  load(false)
}
