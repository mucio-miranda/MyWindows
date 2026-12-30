import { getCurrentWindow } from '@tauri-apps/api/window'
import { agentSpeech, ask as send, askClear, askOpen, askStop, callAnswer, callNow, callSay, callShow, closeWindow, openLink, voiceStart, voiceStop, type Live, type Options } from '../core/api'
import type { Widget } from './index'

export const MODELS = { haiku: 'Haiku, mais rápido', sonnet: 'Sonnet', opus: 'Opus, mais capaz' }
export const PLACES = { terminal: 'Terminal', desktop: 'App do Claude' }
const OPEN: [number, number] = [350, 400]

type Step = { type: 'text'; text: string } | { type: 'search' | 'act' } | { type: 'end'; error: string | null }
interface Turn { question: string; answer: string; error?: string }
let turns: Turn[] = [], busy = false, searching = false, acting = false, notice = ''
let model = 'sonnet', place = 'terminal', card: HTMLElement | undefined
let hearing: '' | 'on' | 'wait' = ''
let changed = () => {}
let voicing = false, speech = 100
/** A chamada de voz em andamento: a conversa dela, o pedido de permissão e o texto a caminho. */
let live: Live = { state: '', lines: [], card: null }, sending = false, asked = 0
const calling = () => live.state !== ''

function read(o: Options) {
  return { model: String(o.model) in MODELS ? String(o.model) : 'sonnet', place: String(o.place) in PLACES ? String(o.place) : 'terminal' }
}

const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
const inline = (s: string) => s.split(/(`[^`\n]+`)/).map((p, i) => i % 2 ? `<code>${p.slice(1, -1)}</code>` : p.replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<button class="link" data-link="$2" title="$2">$1</button>')).join('')

/** Só o essencial de Markdown. O texto é escapado antes, então nada dele vira HTML. */
function rich(text: string) {
  return text.trim().split(/```[^\n]*\n?/).map((part, i) => i % 2 ? `<pre>${escape(part.trimEnd())}</pre>` : escape(part).split('\n').filter(l => l.trim()).map(line => {
    const item = line.match(/^\s*(?:[-*]|(\d+)[.)])\s+(.*)/)
    return item ? `<p class="li"><span>${item[1] ? `${item[1]}.` : '•'}</span><span>${inline(item[2])}</span></p>` : `<p>${inline(line.replace(/^#+\s*/, ''))}</p>`
  }).join('')).join('')
}

const icon = (d: string) => `<svg viewBox="0 0 16 16"><path d="${d}"/></svg>`
const field = (hint: string, settings = true) => `<div class="ask-field"><textarea rows="1" placeholder="${hint}" aria-label="${hint}" spellcheck="false" maxlength="8000"></textarea>
  ${settings ? `<button class="ask-more" data-tool="settings" aria-label="Ajustes" title="Ajustes"><svg viewBox="0 0 16 16"><path d="M2 5h6M12 5h2M2 11h2M8 11h6"/><circle cx="10" cy="5" r="2"/><circle cx="6" cy="11" r="2"/></svg></button>` : ''}<button class="ask-mic" data-ask="mic" aria-label="Falar" title="Falar"><svg viewBox="0 0 16 16"><rect x="5.8" y="1.8" width="4.4" height="7.4" rx="2.2"/><path d="M3.4 7.6a4.6 4.6 0 0 0 9.2 0M8 12.2v2"/></svg></button><button class="ask-send" data-ask="send" aria-label="Enviar" title="Enviar">${icon('M8 13V3M3.5 7.5L8 3l4.5 4.5')}</button><button class="ask-stop" data-ask="stop" aria-label="Parar" title="Parar"><svg viewBox="0 0 16 16"><rect x="4.5" y="4.5" width="7" height="7" rx="1.5"/></svg></button></div>`

const mark = (bar: HTMLInputElement) => { bar.style.setProperty('--at', `${speech}%`); bar.nextElementSibling!.textContent = `${speech}%` }

const input = () => card?.querySelector<HTMLTextAreaElement>('textarea')

/** O que foi dito vira texto no campo e já é enviado. */
function heard(step: { level?: number; wait?: boolean; text?: string | null; error?: string }) {
  if (step.level !== undefined) return card?.style.setProperty('--level', String(step.level))
  hearing = step.wait ? 'wait' : ''
  notice = step.error ?? ''
  changed()
  const box = input()
  if (!step.text || !box) return
  box.value = step.text
  submit()
}

export async function talk() {
  if (busy || hearing || calling()) return
  const unmute = notice.includes('está mudo')
  hearing = 'on'
  notice = ''
  card?.style.setProperty('--level', '0')
  changed()
  try { await voiceStart(unmute) } catch (e) { heard({ error: String(e) }) }
}

async function submit() {
  const box = input(), question = box?.value.trim()
  if (!box || !question || busy || sending) return
  if (calling()) return say(box, question)
  box.value = ''
  turns.push({ question, answer: '' })
  busy = true
  searching = false
  notice = ''
  changed()
  input()?.focus()
  // A pergunta nova sobe para o topo, e a resposta cresce embaixo dela.
  card?.querySelector('.turn:last-child')?.scrollIntoView({ block: 'start' })
  try { await send(question, model) } catch (e) { finish(String(e)) }
}

/** Na chamada, o texto vai para a mesma conversa da voz. Ele só sai do campo depois de aceito. */
async function say(box: HTMLTextAreaElement, text: string) {
  sending = true
  notice = ''
  changed()
  try { await callSay(text); box.value = '' } catch (e) { notice = String(e) }
  sending = false
  changed()
  input()?.focus()
}

async function answer(option: string) {
  // O pedido pode surgir bem debaixo do cursor: um clique que já vinha não conta.
  if (!live.card || sending || Date.now() - asked < 600) return
  sending = true
  notice = ''
  changed()
  try { await callAnswer(live.card.id, option) } catch (e) { notice = String(e) }
  sending = false
  changed()
}

function hear(next: Live) {
  if (next.card && next.card.id !== live.card?.id) asked = Date.now()
  if (next.state !== live.state) notice = ''
  live = next
  changed()
}

function finish(error: string | null) {
  busy = searching = false
  // O volume da voz pode ter mudado pela conversa.
  if (voicing) agentSpeech().then(v => { speech = v; changed() }).catch(() => {})
  if (error) turns[turns.length - 1].error = error
  changed()
}

async function act(action: string) {
  if (action === 'hide') { if (hearing) voiceStop(true); return closeWindow() }
  if (action === 'send') return submit()
  if (action === 'show' || action === 'open' && calling()) { try { await callShow() } catch (e) { notice = String(e); changed() } return }
  if (action === 'speech') { voicing = !voicing; if (voicing) speech = await agentSpeech().catch(() => speech); return changed() }
  if (action === 'mic') return hearing ? voiceStop(false) : talk()
  if (action === 'stop') { await askStop(); return finish('Resposta interrompida.') }
  if (hearing) await voiceStop(true)
  if (action === 'clear') await askClear()
  if (action === 'open') {
    try { await askOpen(place === 'desktop') } catch (e) { notice = String(e); return changed() }
  }
  turns = []
  busy = searching = false
  notice = ''
  changed()
}

const html = (t: Turn, last: boolean) => `<p class="question">${escape(t.question)}</p>${rich(t.answer)}
  ${last && busy && (searching || !t.answer.trim()) ? `<p class="muted wait">${searching ? acting ? 'Fazendo' : 'Pesquisando na web' : 'Pensando'}</p>` : ''}${!(last && busy) && !t.answer.trim() && !t.error ? '<p class="muted">Feito</p>' : ''}${t.error ? `<p class="muted">${escape(t.error)}</p>` : ''}`

/** O que a chamada mostra: as falas e, no fim, o pedido que espera resposta. */
function talkHtml() {
  const lines = live.lines.map(l => l.mine ? `<p class="question">${escape(l.text)}</p>` : rich(l.text))
  if (!lines.length && !live.card && !live.deaf) lines.push(`<p class="muted">${live.state === 'dialing' ? 'Ligando' : live.state === 'quiet' ? 'Em silêncio. Chame pelo nome para continuar.' : 'Fale ou escreva abaixo.'}</p>`)
  if (live.deaf && !live.card) lines.push('<p class="muted">Há som tocando. Diga “Sherex” para falar.</p>')
  if (live.card) lines.push(`<div class="permit"><p>${escape(live.card.text[0])}</p>${live.card.text.slice(1).map(t => `<p class="muted">${escape(t)}</p>`).join('')}<div class="permit-row">${live.card.options.map(o => `<button data-option="${escape(o)}">${escape(o)}</button>`).join('')}<button data-ask="show">Ver no app</button></div></div>`)
  return lines
}

export const ask: Widget = {
  name: 'Pergunte ao Claude',
  tools: false,
  designs: {
    barra: { name: 'Pílula', size: () => turns.length ? OPEN : [350, 60] },
  },
  fields: () => [
    { key: 'model', label: 'Modelo', choices: MODELS, note: 'As perguntas contam no limite do seu plano.' },
    { key: 'place', label: 'Expandir abre em', choices: PLACES },
  ],
  value: (options, key) => read(options)[key as 'model'],
  summary: (_, options) => MODELS[read(options).model as 'haiku'].split(',')[0],
  configure(options) { ({ model, place } = read(options)) },
  start(fn) {
    changed = fn
    getCurrentWindow().listen<Parameters<typeof heard>[0]>('voice', e => heard(e.payload))
    getCurrentWindow().listen<Live>('live', e => hear(e.payload))
    if (getCurrentWindow().label === 'agent') callNow().then(hear).catch(() => {})
    getCurrentWindow().listen('talk', () => { if (hearing) voiceStop(false); else talk() })
    getCurrentWindow().listen<Step>('ask', ({ payload: step }) => {
      const turn = turns[turns.length - 1]
      if (!busy || !turn) return
      if (step.type === 'end') return finish(step.error)
      if (step.type !== 'text') { searching = true; acting = step.type === 'act' }
      else { turn.answer += step.text; if (step.text.trim()) searching = false }
      changed()
    })
  },
  render(design) {
    const agent = design === 'agente'
    const on = agent && calling()
    if (turns.length || agent) return `<div class="stack ask"><div class="row"><b>${agent ? 'Sherex' : 'Claude'}</b><span class="ask-tools"><button data-ask="open" title="Abrir a sessão completa" ${turns.length || on ? '' : 'disabled'} aria-label="Abrir a sessão completa">${icon('M9.5 2.5h4v4M13.5 2.5L9 7M6.5 13.5h-4v-4M2.5 13.5L7 9')}</button>${agent ? `<button data-ask="speech" title="Volume da voz" aria-label="Volume da voz">${icon('M2.5 6.2v3.6h2.3L8 12.6V3.4L4.8 6.2zM10.3 6.2a2.6 2.6 0 0 1 0 3.6M12.2 4.4a5.2 5.2 0 0 1 0 7.2')}</button><button data-ask="clear" title="Nova conversa" aria-label="Nova conversa" ${turns.length && !on ? '' : 'disabled'}>${icon('M8 3v10M3 8h10')}</button><button data-ask="hide" title="Recolher" aria-label="Recolher">${icon('M4 10l4-4 4 4')}</button>` : `<button data-ask="clear" title="Fechar conversa" aria-label="Fechar conversa">${icon('M4 4l8 8M12 4l-8 8')}</button>`}</span></div>${agent ? '<label class="slide ask-speech"><span class="muted">Voz</span><input type="range" min="0" max="100" data-speech aria-label="Volume da voz"><span class="num muted"></span></label>' : ''}
      ${agent && !turns.length && !on ? `<div class="hello"><p>Oi! Em que posso ajudar?</p><p class="muted">Peça, por exemplo, para abrir suas sessões ou um projeto.</p></div>` : '<div class="scroll" aria-live="polite"></div>'}<p class="ask-notice muted"></p>${field(on ? 'Escrever na chamada' : turns.length ? 'Continuar a conversa' : agent ? 'Peça ao Sherex' : 'Pergunte ao Claude', !agent)}</div>`
    return `<div class="ask bar">${field('Pergunte ao Claude')}</div>`
  },
  /** O campo de texto fica intacto; só a conversa e os botões são atualizados. */
  after(el) {
    if (!card) {
      card = el
      el.addEventListener('click', e => { const o = (e.target as Element).closest<HTMLElement>('[data-option]'); if (o) return void answer(o.dataset.option!); const b = (e.target as Element).closest<HTMLElement>('[data-ask]'); if (b) act(b.dataset.ask!); const link = (e.target as Element).closest<HTMLElement>('[data-link]')?.dataset.link; if (link) openLink(link) })
      el.addEventListener('input', e => { const bar = e.target as HTMLInputElement; if (bar.dataset.speech === undefined) return; speech = bar.valueAsNumber; mark(bar); agentSpeech(speech) })
      el.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && e.target instanceof HTMLTextAreaElement) { e.preventDefault(); submit() } })
    }
    el.classList.toggle('busy', busy && !calling())
    el.classList.toggle('calling', calling())
    el.classList.toggle('sending', sending)
    el.classList.toggle('voicing', voicing)
    el.querySelector('[data-ask="speech"]')?.setAttribute('aria-pressed', String(voicing))
    const bar = el.querySelector<HTMLInputElement>('[data-speech]')
    if (bar) { bar.value = String(speech); mark(bar) }
    el.classList.toggle('hearing', hearing === 'on')
    el.classList.toggle('writing', hearing === 'wait')
    const box = input()
    if (box) {
      const hint = box.dataset.hint ??= box.placeholder
      box.placeholder = hearing === 'on' ? 'Ouvindo' : hearing === 'wait' ? 'Escrevendo o que você disse' : !turns.length && notice || hint
      box.readOnly = !!hearing || sending
    }
    const list = el.querySelector('.ask .scroll')
    if (!list) return
    const blocks = calling() ? talkHtml() : turns.map((t, i) => html(t, i === turns.length - 1)), kind = calling() ? 'said' : 'turn'
    const low = list.scrollHeight - list.scrollTop - list.clientHeight < 60
    if (list.firstElementChild && list.firstElementChild.className !== kind) list.replaceChildren()
    while (list.children.length > blocks.length) list.lastElementChild!.remove()
    while (list.children.length < blocks.length) list.append(Object.assign(document.createElement('div'), { className: kind }))
    blocks.forEach((next, i) => { const box = list.children[i] as HTMLElement & { shown?: string }; if (box.shown !== next) { box.shown = next; box.innerHTML = next } })
    if (calling() && (low || live.card)) list.scrollTop = list.scrollHeight
    el.querySelector<HTMLButtonElement>('[data-ask="open"]')!.disabled = !calling() && (busy || !!hearing || !turns.length)
    el.querySelector('.ask-notice')!.textContent = notice
  },
}
