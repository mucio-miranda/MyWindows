import type { Options } from '../core/api'
import type { Widget } from './index'

const PLACES: Record<string, { name: string; zone?: string }> = {
  local: { name: 'Local' },
  brasilia: { name: 'Brasília', zone: 'America/Sao_Paulo' },
  novayork: { name: 'Nova York', zone: 'America/New_York' },
  losangeles: { name: 'Los Angeles', zone: 'America/Los_Angeles' },
  lisboa: { name: 'Lisboa', zone: 'Europe/Lisbon' },
  londres: { name: 'Londres', zone: 'Europe/London' },
  dubai: { name: 'Dubai', zone: 'Asia/Dubai' },
  toquio: { name: 'Tóquio', zone: 'Asia/Tokyo' },
}
const FORMATS = { h24: '24 horas', h12: '12 horas' }
const SECONDS = { sim: 'Mostrar', nao: 'Esconder' }

const pick = (list: object, value: unknown, fallback: string) => Object.hasOwn(list, String(value)) ? String(value) : fallback
function read(o: Options) {
  return { place: pick(PLACES, o.place, 'local'), format: pick(FORMATS, o.format, 'h24'), seconds: pick(SECONDS, o.seconds, 'sim') }
}
let options = read({}), clock = format(options.place)

function format(place: string) {
  const timeZone = PLACES[place].zone
  const numbers = new Intl.DateTimeFormat('en-US', { timeZone, hourCycle: 'h23', hour: 'numeric', minute: 'numeric', second: 'numeric' })
  const words = new Intl.DateTimeFormat('pt-BR', { timeZone, weekday: 'long', day: 'numeric', month: 'long' })
  return { numbers, words }
}

function now() {
  const date = new Date()
  const part = (f: Intl.DateTimeFormat, type: string) => f.formatToParts(date).find(p => p.type === type)!.value
  const [h, m, s] = ['hour', 'minute', 'second'].map(t => +part(clock.numbers, t))
  const weekday = part(clock.words, 'weekday')
  return { h, m, s, weekday: weekday[0].toUpperCase() + weekday.slice(1), day: part(clock.words, 'day'), month: part(clock.words, 'month') }
}

const two = (n: number) => String(n).padStart(2, '0')
function digits(t: { h: number; m: number; s: number }) {
  const half = options.format === 'h12'
  return { time: `${half ? t.h % 12 || 12 : two(t.h)}:${two(t.m)}`, side: [options.seconds === 'sim' ? two(t.s) : '', half ? (t.h < 12 ? 'AM' : 'PM') : ''].filter(Boolean).join(' ') }
}

const dial = Array.from({ length: 60 }, (_, i) => `<path class="${i % 5 ? 'minor' : ''}" d="M72.5 3V${i % 5 ? 7 : 12}" transform="rotate(${i * 6} 72.5 72.5)"/>`).join('')
const hand = (kind: string, tip: number, tail: number, angle: number) => `<path class="${kind}" d="M72.5 ${72.5 + tail}V${72.5 - tip}" transform="rotate(${angle.toFixed(1)} 72.5 72.5)"/>`

export const relogio: Widget = {
  name: 'Relógio',
  designs: {
    ponteiros: { name: 'Ponteiros', size: () => [165, 165] },
    digital: { name: 'Digital', size: () => [165, 165] },
    amplo: { name: 'Amplo', size: () => [350, 164] },
  },
  start(changed) {
    // Acerta o passo com a virada do segundo, para vários relógios baterem juntos.
    const tick = () => { changed(); setTimeout(tick, 1000 - Date.now() % 1000 + 5) }
    tick()
  },
  fields: design => [
    { key: 'place', label: 'Fuso horário', choices: Object.fromEntries(Object.entries(PLACES).map(([k, p]) => [k, p.name])) },
    ...design === 'ponteiros' ? [] : [{ key: 'format', label: 'Formato', choices: FORMATS }],
    { key: 'seconds', label: 'Segundos', choices: SECONDS },
  ],
  value: (o, key) => read(o)[key as 'place'],
  summary: (_, o) => PLACES[read(o).place].name.replace('Local', 'horário local'),
  configure(o) { options = read(o); clock = format(options.place) },
  render(design) {
    const t = now(), away = options.place !== 'local', city = PLACES[options.place].name
    // O texto fica do lado oposto ao ponteiro das horas.
    const low = t.h % 12 > 2 && t.h % 12 < 9
    if (design === 'ponteiros') return `<svg class="clock" viewBox="0 0 145 145" role="img" aria-label="${two(t.h)}:${two(t.m)}">${dial}
      <text x="72.5" y="${low ? 46 : 106}">${away ? city : `${t.weekday.slice(0, 3)} ${t.day}`}</text>
      ${hand('hour', 34, 0, (t.h % 12 + t.m / 60) * 30)}${hand('minute', 54, 0, (t.m + (options.seconds === 'sim' ? t.s / 60 : 0)) * 6)}
      ${options.seconds === 'sim' ? hand('second', 58, 12, t.s * 6) : ''}<circle class="${options.seconds === 'sim' ? 'pin' : ''}" cx="72.5" cy="72.5" r="3.5"/></svg>`
    const { time, side } = digits(t)
    if (design === 'digital') return `<div class="stack">
      <div class="row"><b style="font-weight:600">${away ? city : t.weekday.split('-')[0]}</b><span class="muted num">${side}</span></div>
      <div class="big" style="font-size:50px;margin:auto 0 auto -2px">${time}</div>
      <div class="muted">${away ? `${t.weekday.split('-')[0]}, ` : ''}${t.day} de ${away ? t.month.slice(0, 3) : t.month}</div></div>`
    return `<div class="stack"><div class="row"><b style="font-weight:600">${away ? city : t.weekday}</b><span class="muted">${away ? `${t.weekday.split('-')[0]}, ` : ''}${t.day} de ${t.month}</span></div>
      <div class="push" style="display:flex;align-items:baseline;gap:12px"><span class="big" style="font-size:92px;margin:0 0 -8px -5px">${time}</span><span class="big muted" style="font-size:26px">${side}</span></div></div>`
  },
}
