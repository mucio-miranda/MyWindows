import { updateConfig, voiceReady, type Config } from '../core/api'
import { choices } from '../core/form'
import { MODELS, PLACES } from '../widgets/ask'

let voice: boolean | null = null

export function renderAgent({ agent }: Config) {
  return `<div class="row"><h1>Sherex</h1></div>
    <p class="muted">O agente da ilha: abre suas sessões do Claude Code, seus projetos e apps. Clique no mascote para conversar. Com o botão direito, ele já começa a ouvir. De qualquer programa, use Ctrl+Shift+Espaço.</p>
    <section><h2>Modelo</h2>${choices('agent-model', MODELS, k => k === agent.model)}<p class="muted">As perguntas contam no limite do seu plano.</p></section>
    <section><h2>Expandir abre em</h2>${choices('agent-place', PLACES, k => k === agent.place)}</section>
    <section><h2>Voz</h2><p class="muted">${voice === false ? 'Ainda não configurada. O passo a passo está no README do projeto.' : 'Pronta. O áudio é transcrito neste computador e não é guardado.'}</p></section>`
}

/** Devolve falso quando a ação não é desta seção. */
export function actAgent(action: string, value: string, show: () => void) {
  if (action === 'section' && value === 'agent') voiceReady().then(on => { voice = on; show() })
  if (action === 'agent-model') updateConfig({ agent: { model: value } })
  else if (action === 'agent-place') updateConfig({ agent: { place: value } })
  else return false
  return true
}
