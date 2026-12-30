import { listen } from '@tauri-apps/api/event'
import { openBrain, openLink, spotifyConnect, spotifyForget, spotifyUntil, updateConfig, voiceReady, type Config } from '../core/api'
import { choices } from '../core/form'
import { PLACES } from '../widgets/ask'

let voice: boolean | null = null, until: string | null = null, waiting = false, problem = ''

/** Qualquer porta serve na hora de autorizar; o cadastro só exige que haja uma. */
const BACK = 'http://127.0.0.1:43117/callback'

const spotify = () => until ? `<p class="muted">Conectado até ${until}. Depois disso, o Spotify pede uma nova autorização.</p><div class="choices"><button data-action="spotify-off" data-value="">Desconectar</button></div>`
  : `<p class="muted">Para ele tocar suas músicas, crie um app gratuito no Spotify for Developers. É preciso ter Premium. No cadastro, use este Redirect URI: <code>${BACK}</code></p>
    <input class="search" data-keep="spotify" type="text" placeholder="Cole aqui o Client ID do app" aria-label="Client ID do Spotify" autocomplete="off" spellcheck="false" maxlength="64">
    <div class="choices"><button data-action="spotify-site" data-value="">Abrir o site</button><button data-action="spotify-on" data-value="">${waiting ? 'Tentar de novo' : 'Conectar'}</button></div>
    ${problem || waiting ? `<p class="muted" role="status">${problem || 'Autorize no navegador que se abriu.'}</p>` : ''}`

export function renderAgent({ agent }: Config) {
  return `<div class="row"><h1>Sherex</h1></div>
    <p class="muted">O agente da ilha: abre suas sessões do Claude Code, seus projetos e apps, e toca o que você pedir no Spotify. Clique no mascote para conversar. O botão direito liga e encerra o modo voz, uma chamada em que ele responde falando. Para um áudio só, de qualquer programa, use Ctrl+Shift+Espaço.</p>
    <div class="item"><span><b>Cérebro</b><small class="muted">Suas notas, ideias e referências, por projeto.</small></span><div class="choices"><button data-action="brain" data-value="">Abrir</button></div></div>
    <section><h2>Modelo</h2><p class="muted">Opus 5.6. As perguntas contam no limite do seu plano.</p></section>
    <section><h2>Expandir abre em</h2>${choices('agent-place', PLACES, k => k === agent.place)}</section>
    <section><h2>Áudio avulso</h2><p class="muted">${voice === false ? 'Ainda não configurada. O passo a passo está no README do projeto.' : 'Pronta. O áudio é transcrito neste computador e não é guardado.'}</p></section>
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
  if (action === 'agent-place') updateConfig({ agent: { place: value } })
  else if (action === 'brain') openBrain()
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
