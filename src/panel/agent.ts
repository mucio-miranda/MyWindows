import { listen } from '@tauri-apps/api/event'
import { openLink, spotifyConnect, spotifyForget, spotifyUntil, updateConfig, voiceReady, type Config } from '../core/api'
import { choices } from '../core/form'
import { MODELS, PLACES } from '../widgets/ask'

let voice: boolean | null = null, until: string | null = null, waiting = false, problem = ''

/** Qualquer porta serve na hora de autorizar; o cadastro só exige que haja uma. */
const BACK = 'http://127.0.0.1:43117/callback'

const spotify = () => until ? `<p class="muted">Conectado até ${until}. Depois disso, o Spotify pede uma nova autorização.</p><div class="choices"><button data-action="spotify-off" data-value="">Desconectar</button></div>`
  : `<p class="muted">Para ele tocar suas playlists, crie um app gratuito no Spotify for Developers. É preciso ter Premium. No cadastro, use este Redirect URI: <code>${BACK}</code></p>
    <input class="search" data-keep="spotify" type="text" placeholder="Cole aqui o Client ID do app" aria-label="Client ID do Spotify" autocomplete="off" spellcheck="false" maxlength="64">
    <div class="choices"><button data-action="spotify-site" data-value="">Abrir o site</button><button data-action="spotify-on" data-value="">${waiting ? 'Tentar de novo' : 'Conectar'}</button></div>
    ${problem || waiting ? `<p class="muted" role="status">${problem || 'Autorize no navegador que se abriu.'}</p>` : ''}`

export function renderAgent({ agent }: Config) {
  return `<div class="row"><h1>Sherex</h1></div>
    <p class="muted">O agente da ilha: abre suas sessões do Claude Code, seus projetos e apps, e toca suas playlists. Clique no mascote para conversar. Com o botão direito, ele já começa a ouvir. De qualquer programa, use Ctrl+Shift+Espaço.</p>
    <section><h2>Modelo</h2>${choices('agent-model', MODELS, k => k === agent.model)}<p class="muted">As perguntas contam no limite do seu plano.</p></section>
    <section><h2>Expandir abre em</h2>${choices('agent-place', PLACES, k => k === agent.place)}</section>
    <section><h2>Voz</h2><p class="muted">${voice === false ? 'Ainda não configurada. O passo a passo está no README do projeto.' : 'Pronta. O áudio é transcrito neste computador e não é guardado.'}</p></section>
    <section><h2>Spotify</h2>${spotify()}</section>`
}

let heard: Promise<unknown> | undefined, again = () => {}

/** Devolve falso quando a ação não é desta seção. */
export function actAgent(action: string, value: string, show: () => void) {
  if (action === 'section' && value === 'agent') {
    voiceReady().then(on => { voice = on; show() })
    spotifyUntil().then(d => { until = d; show() })
    heard ??= listen<string | null>('spotify', async e => { waiting = false; problem = e.payload ?? ''; until = await spotifyUntil(); again() })
  }
  again = show
  if (action === 'agent-model') updateConfig({ agent: { model: value } })
  else if (action === 'agent-place') updateConfig({ agent: { place: value } })
  else if (action === 'spotify-site') openLink('https://developer.spotify.com/dashboard')
  else if (action === 'spotify-off') spotifyForget().then(() => { until = null; show() })
  else if (action === 'spotify-on') {
    problem = ''
    waiting = true
    spotifyConnect(document.querySelector<HTMLInputElement>('[data-keep="spotify"]')?.value ?? '').catch(e => { waiting = false; problem = String(e) }).then(show)
  }
  else return false
  return true
}
