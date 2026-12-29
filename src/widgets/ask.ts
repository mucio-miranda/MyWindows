import { getCurrentWindow } from '@tauri-apps/api/window'
import { ask as send, askClear, askOpen, askStop, openLink, type Options } from '../core/api'
import type { Widget } from './index'

const MODELS = { haiku: 'Haiku, mais rápido', sonnet: 'Sonnet', opus: 'Opus, mais capaz' }
const PLACES = { terminal: 'Terminal', desktop: 'App do Claude' }
const OPEN: [number, number] = [350, 400]

type Step = { type: 'text'; text: string } | { type: 'search' } | { type: 'end'; error: string | null }
interface Turn { question: string; answer: string; error?: string }
let turns: Turn[] = [], busy = false, searching = false, notice = ''
let model = 'sonnet', place = 'terminal', card: HTMLElement | undefined
let changed = () => {}

function read(o: Options) {
  return { model: String(o.model) in MODELS ? String(o.model) : 'sonnet', place: String(o.place) in PLACES ? String(o.place) : 'terminal' }
}

const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
const inline = (s: string) => s.split(/(`[^`\n]+`)/).map((p, i) => i % 2 ? `<code>${p.slice(1, -1)}</code>` : p.replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<button class="link" data-link="$2" title="$2">$1</button>')).join('')

/** Só o essencial de Markdown. O texto é escapado antes, então nada dele vira HTML. */
export function rich(text: string) {
  return text.trim().split(/```[^\n]*\n?/).map((part, i) => i % 2 ? `<pre>${escape(part.trimEnd())}</pre>` : escape(part).split('\n').filter(l => l.trim()).map(line => {
    const item = line.match(/^\s*(?:[-*]|(\d+)[.)])\s+(.*)/)
    return item ? `<p class="li"><span>${item[1] ? `${item[1]}.` : '•'}</span><span>${inline(item[2])}</span></p>` : `<p>${inline(line.replace(/^#+\s*/, ''))}</p>`
  }).join('')).join('')
}

const icon = (d: string) => `<svg viewBox="0 0 16 16"><path d="${d}"/></svg>`
const field = (hint: string) => `<div class="ask-field"><textarea rows="1" placeholder="${hint}" aria-label="${hint}" spellcheck="false" maxlength="8000"></textarea>
  <button class="ask-send" data-ask="send" aria-label="Enviar" title="Enviar">${icon('M8 13V3M3.5 7.5L8 3l4.5 4.5')}</button><button class="ask-stop" data-ask="stop" aria-label="Parar" title="Parar"><svg viewBox="0 0 16 16"><rect x="4.5" y="4.5" width="7" height="7" rx="1.5"/></svg></button></div>`

const input = () => card?.querySelector<HTMLTextAreaElement>('textarea')

async function submit() {
  const box = input(), question = box?.value.trim()
  if (!box || !question || busy) return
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

function finish(error: string | null) {
  busy = searching = false
  if (error) turns[turns.length - 1].error = error
  changed()
}

async function act(action: string) {
  if (action === 'send') return submit()
  if (action === 'stop') { await askStop(); return finish('Resposta interrompida.') }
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
  ${last && busy && (searching || !t.answer.trim()) ? `<p class="muted wait">${searching ? 'Pesquisando na web' : 'Pensando'}</p>` : ''}${t.error ? `<p class="muted">${escape(t.error)}</p>` : ''}`

export const ask: Widget = {
  name: 'Perguntar ao Claude',
  designs: {
    barra: { name: 'Barra', size: () => turns.length ? OPEN : [350, 60] },
    cartao: { name: 'Cartão', size: () => turns.length ? OPEN : [350, 164] },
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
    getCurrentWindow().listen<Step>('ask', ({ payload: step }) => {
      const turn = turns[turns.length - 1]
      if (!busy || !turn) return
      if (step.type === 'end') return finish(step.error)
      if (step.type === 'search') searching = true
      else { turn.answer += step.text; if (step.text.trim()) searching = false }
      changed()
    })
  },
  render(design) {
    if (turns.length) return `<div class="stack ask"><div class="row"><b>Claude</b><span class="ask-tools"><button data-ask="open" title="Abrir a sessão completa" aria-label="Abrir a sessão completa">${icon('M9.5 2.5h4v4M13.5 2.5L9 7M6.5 13.5h-4v-4M2.5 13.5L7 9')}</button><button data-ask="clear" title="Fechar conversa" aria-label="Fechar conversa">${icon('M4 4l8 8M12 4l-8 8')}</button></span></div>
      <div class="scroll" aria-live="polite"></div><p class="ask-notice muted"></p>${field('Continuar a conversa')}</div>`
    return design === 'cartao' ? `<div class="stack ask"><div class="ask-title">Pergunte ao Claude</div><div class="push">${field('Escreva sua pergunta')}</div></div>` : `<div class="ask bar">${field('Pergunte ao Claude')}</div>`
  },
  /** O campo de texto fica intacto; só a conversa e os botões são atualizados. */
  after(el) {
    if (!card) {
      card = el
      el.addEventListener('click', e => { const b = (e.target as Element).closest<HTMLElement>('[data-ask]'); if (b) act(b.dataset.ask!); const link = (e.target as Element).closest<HTMLElement>('[data-link]')?.dataset.link; if (link) openLink(link) })
      el.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && e.target instanceof HTMLTextAreaElement) { e.preventDefault(); submit() } })
    }
    el.classList.toggle('busy', busy)
    const list = el.querySelector('.ask .scroll')
    if (!list) return
    while (list.children.length < turns.length) list.append(Object.assign(document.createElement('div'), { className: 'turn' }))
    turns.forEach((t, i) => { const next = html(t, i === turns.length - 1), box = list.children[i] as HTMLElement & { shown?: string }; if (box.shown !== next) { box.shown = next; box.innerHTML = next } })
    el.querySelector<HTMLButtonElement>('[data-ask="open"]')!.disabled = busy
    el.querySelector('.ask-notice')!.textContent = notice
  },
}
