export interface Data {
  volume?: { level: number; muted: boolean } | null
  media?: { title: string; artist: string; playing: boolean; now?: number; end?: number; volume?: number | null; spotify?: boolean } | null
  /** A música atual está nas curtidas; vazio enquanto o Spotify não contou. */
  liked?: boolean | null
  /** Identificador do Spotify, se instalado. */
  player?: string | null
  fresh?: number | null
  weather?: { degrees: number; code: number; day: boolean; city: string; days?: { date: string; code: number; high: number; low: number }[] } | null
  gpu?: number | null
}
/** Ícone verdadeiro do Spotify, tirado do próprio app. */
let logo = ''
export const setLogo = (url: string) => { logo = url }

interface Item { name: string; render(d: Data): string }

const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
export const icon = (body: string) => `<svg viewBox="0 0 16 16">${body}</svg>`
const button = (act: string, title: string, inside: string, sheet = '') => `<button data-act="${act}" data-value="${sheet}" title="${escape(title)}" aria-label="${escape(title)}">${inside}</button>`

export const SPEAKER = '<path d="M2.5 6.2v3.6h2.3L8 12.6V3.4L4.8 6.2z"/>'
export const COG = '<path d="M6.6 3.5L6.9 1.6L9.1 1.6L9.4 3.5L10.2 3.8L11.8 2.7L13.3 4.2L12.2 5.8L12.5 6.6L14.4 6.9L14.4 9.1L12.5 9.4L12.2 10.2L13.3 11.8L11.8 13.3L10.2 12.2L9.4 12.5L9.1 14.4L6.9 14.4L6.6 12.5L5.8 12.2L4.2 13.3L2.7 11.8L3.8 10.2L3.5 9.4L1.6 9.1L1.6 6.9L3.5 6.6L3.8 5.8L2.7 4.2L4.2 2.7L5.8 3.8z"/><circle cx="8" cy="8" r="2.1"/>'
const SUN = '<circle cx="8" cy="8" r="2.8"/><path d="M8 1.6v1.4M8 13v1.4M1.6 8H3M13 8h1.4M3.5 3.5l1 1M11.5 11.5l1 1M3.5 12.5l1-1M11.5 4.5l1-1"/>'
const MOON = '<path d="M12.8 9.6A5.3 5.3 0 0 1 6.4 3.2a5.3 5.3 0 1 0 6.4 6.4z"/>'
const CLOUD = '<path d="M4.7 12h6.5a2.6 2.6 0 0 0 .3-5.2 3.6 3.6 0 0 0-6.9.7A2.3 2.3 0 0 0 4.7 12z"/>'
const LOW = '<path d="M4.7 9.7h6.5a2.5 2.5 0 0 0 .3-5A3.5 3.5 0 0 0 4.7 5.3a2.2 2.2 0 0 0 0 4.4z"/>'

/** Códigos de tempo da OMM, agrupados pelo que dá para desenhar em 16 pontos. */
export function sky(code: number, day: boolean): [string, string] {
  if (code <= 1) return [day ? SUN : MOON, 'Céu limpo']
  if (code <= 48) return [CLOUD, code >= 45 ? 'Névoa' : 'Nublado']
  if (code >= 95) return [`${LOW}<path d="M8.6 10.5L7 12.7h2L7.6 15"/>`, 'Tempestade']
  if (code >= 71 && code <= 77 || code === 85 || code === 86) return [`${LOW}<path d="M5.5 12.5h.01M8 14h.01M10.5 12.5h.01"/>`, 'Neve']
  return [`${LOW}<path d="M5.7 11.8l-.6 1.7M8.3 11.8l-.6 1.7M10.9 11.8l-.6 1.7"/>`, 'Chuva']
}

const date = new Intl.DateTimeFormat('pt-BR', { weekday: 'short', day: 'numeric', month: 'short' })
const time = new Intl.DateTimeFormat('pt-BR', { hour: '2-digit', minute: '2-digit', second: '2-digit' })

/** Na ordem em que aparecem. O mascote entra depois do relógio. */
export const items: Record<string, Item> = {
  volume: {
    name: 'Volume',
    render: ({ volume: v }) => v ? button('sheet', `Volume ${v.level}%${v.muted ? ', sem som' : ''}. Gire a roda para mudar.`,
      icon(SPEAKER + (v.muted || !v.level ? '<path d="M11 6.2l3 3.6M14 6.2l-3 3.6"/>' : `<path d="M10.3 6.2a2.6 2.6 0 0 1 0 3.6"/>${v.level > 50 ? '<path d="M12.2 4.4a5.2 5.2 0 0 1 0 7.2"/>' : ''}`)) + `<span class="num level-text">${v.level}%</span>`, 'sound') : '',
  },
  media: {
    name: 'Spotify',
    // Sempre à mão: sem nada tocando, o clique abre o player e acorda o Spotify.
    render: ({ media: m, player }) => m || player ? button('sheet', m ? `${m.title}${m.artist ? `, ${m.artist}` : ''}` : 'Spotify',
      (logo ? `<img class="logo" src="${logo}" alt="">` : icon('<path d="M6 12.2V3.6l7-1.4v8.4"/><circle cx="4.4" cy="12.2" r="1.7"/><circle cx="11.4" cy="10.8" r="1.7"/>')) + (m ? `<span class="song">${escape(m.title)}</span>` : ''), 'media') : '',
  },
  clock: {
    name: 'Relógio',
    render: () => {
      const now = new Date(), day = date.format(now).replace(/\./g, '').replace(/ de /g, ' ')
      return button('sheet', 'Calendário', `<span class="day">${day}</span><b class="num">${time.format(now)}</b>`, 'calendar')
    },
  },
  start: { name: 'Apps', render: () => button('sheet', 'Apps', icon('<rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1.2"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1.2"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1.2"/><rect x="9" y="9" width="4.5" height="4.5" rx="1.2"/>'), 'apps') },
  bell: { name: 'Notificações', render: ({ fresh }) => button('sheet', fresh ? `${fresh} ${fresh === 1 ? 'notificação nova' : 'notificações novas'}` : 'Notificações', icon('<path d="M3.2 11.5h9.6c-1-1-1.3-2-1.3-4a3.5 3.5 0 0 0-7 0c0 2-.3 3-1.3 4zM6.8 13.7h2.4"/>') + (fresh ? '<i class="dot"></i>' : ''), 'notes') },
  controls: { name: 'Controles e ajustes', render: () => button('sheet', 'Controles e ajustes', icon('<path d="M2 5h6M12 5h2M2 11h2M8 11h6"/><circle cx="10" cy="5" r="2"/><circle cx="6" cy="11" r="2"/>'), 'controls') },
  weather: {
    name: 'Clima',
    render: ({ weather: w }) => {
      if (!w) return button('sheet', 'Escolher a cidade do clima', icon(CLOUD), 'weather')
      const [art, words] = sky(w.code, w.day)
      return button('sheet', `${words} em ${w.city}`, `${icon(art)}<span class="num">${w.degrees}°</span>`, 'weather')
    },
  },
  gpu: { name: 'Uso da placa de vídeo', render: ({ gpu }) => gpu === undefined || gpu === null ? '' : button('sheet', 'Uso do sistema', `<small>GPU</small><span class="num gpu">${gpu}%</span>`, 'system') },
}
export const GEAR = icon(COG)
/** Itens dos dois lados do mascote, na ordem escolhida. Sem a marca dele, vale a divisão original. */
export function split(list: string[]): [string[], string[]] {
  const at = list.indexOf('mascot'), known = (l: string[]) => l.filter(k => k in items)
  if (at >= 0) return [known(list.slice(0, at)), known(list.slice(at + 1))]
  const before = ['volume', 'media', 'clock']
  return [known(list).filter(k => before.includes(k)), known(list).filter(k => !before.includes(k))]
}
