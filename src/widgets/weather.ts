import type { City } from '../core/api'
import type { Field, Widget } from './index'

const API = 'https://api.open-meteo.com/v1/forecast'
interface Hour { time: string; degrees: number; code: number; day: boolean; rain: number }
interface Day { date: string; code: number; low: number; high: number; rain: number; sunrise: string; sunset: string }
interface Forecast { now: Hour; hours: Hour[]; days: Day[] }

let city: City | null = null, data: Forecast | null = null, back = 'ceu', timer = 0, read = 0, failed = false, started = false
let changed = () => {}

const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)

/* Ícones cheios e coloridos. O desenho é nosso; a leitura é a mesma do app Tempo. */
const CLOUD = 'M7.2 18.5a4.2 4.2 0 0 1-.5-8.37A5.6 5.6 0 0 1 17.3 9a4.8 4.8 0 0 1-.6 9.5z'
const sun = (x: number, y: number, r: number) => `<g fill="#ffd21f" stroke="#ffd21f"><circle cx="${x}" cy="${y}" r="${r}" stroke="none"/><path stroke-width="1.6" stroke-linecap="round" d="${[...Array(8)].map((_, i) => { const a = i * Math.PI / 4, p = (k: number) => `${(x + Math.cos(a) * r * k).toFixed(1)} ${(y + Math.sin(a) * r * k).toFixed(1)}`; return `M${p(1.55)}L${p(1.95)}` }).join('')}"/></g>`
const moon = (k = 1, x = 0, y = 0) => `<path fill="#ffe08a" transform="translate(${x} ${y}) scale(${k})" d="M19.5 14.6A8.3 8.3 0 0 1 9.4 4.5a8.3 8.3 0 1 0 10.1 10.1z"/>`
const cloud = (dy = 0, fill = '#fff') => `<path fill="${fill}" transform="translate(0 ${dy})" d="${CLOUD}"/>`
const drops = (xs: number[], color = '#5ac8fa') => `<path stroke="${color}" stroke-width="1.7" stroke-linecap="round" d="${xs.map(x => `M${x} 18.4l-1.1 2.8`).join('')}"/>`
const dots = (xs: number[]) => `<path stroke="#fff" stroke-width="2" stroke-linecap="round" d="${xs.map((x, i) => `M${x} ${i % 2 ? 21.4 : 19.2}h.01`).join('')}"/>`

/** Desenho e palavras de cada código de tempo da OMM. */
export function condition(code: number, day: boolean): [string, string, string] {
  if (code === 0) return [day ? sun(12, 12, 4.8) : moon(), 'Céu limpo', 'limpo']
  if (code <= 2) return [(day ? sun(16.2, 8.2, 3.3) : moon(.62, 9.5, -1)) + cloud(2), code === 1 ? 'Poucas nuvens' : 'Parcialmente nublado', 'limpo']
  if (code === 3) return [cloud(-1), 'Nublado', 'nublado']
  if (code <= 48) return [cloud(-4) + '<path stroke="#fff" stroke-opacity=".8" stroke-width="1.7" stroke-linecap="round" d="M5 18.3h14M8 21.6h8"/>', 'Névoa', 'nublado']
  if (code <= 57) return [cloud(-3) + drops([9, 15]), 'Garoa', 'chuva']
  if (code >= 95) return [cloud(-3, '#dfe4ee') + '<path fill="#ffd21f" d="M12.9 14.6l-3.7 4.7h2.5l-1 3.7 4.1-5.1h-2.6l1.3-3.3z"/>', 'Tempestade', 'tempestade']
  if (code >= 71 && code <= 77 || code === 85 || code === 86) return [cloud(-3) + dots([8, 12, 16]), 'Neve', 'neve']
  return [cloud(-3) + drops([8, 12, 16]), code === 65 || code === 82 ? 'Chuva forte' : code >= 80 ? 'Pancadas de chuva' : 'Chuva', 'chuva']
}
export const picture = (code: number, day: boolean) => `<svg class="sky" viewBox="0 0 24 24" aria-hidden="true">${condition(code, day)[0]}</svg>`

const horizon = (up: boolean) => `<svg class="sky" viewBox="0 0 24 24" aria-hidden="true"><path fill="#ffb340" d="M6.5 17a5.5 5.5 0 0 1 11 0z"/><path stroke="#fff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none" d="M3.5 17h17M12 3.5V9M9.7 ${up ? '5.8L12 3.5l2.3 2.3' : '6.7L12 9l2.3-2.3'}"/></svg>`

/** Cores da faixa de temperatura, do frio ao quente. */
const HEAT: [number, number[]][] = [[-5, [94, 124, 250]], [5, [90, 200, 250]], [14, [92, 215, 170]], [20, [186, 220, 90]], [25, [250, 205, 60]], [30, [255, 149, 40]], [36, [255, 80, 60]]]
function heat(t: number) {
  const i = HEAT.findIndex(([k]) => t <= k)
  if (i <= 0) return `rgb(${(i ? HEAT[HEAT.length - 1] : HEAT[0])[1].join(' ')})`
  const [a, ca] = HEAT[i - 1], [b, cb] = HEAT[i], k = (t - a) / (b - a)
  return `rgb(${ca.map((v, n) => Math.round(v + (cb[n] - v) * k)).join(' ')})`
}

async function load() {
  clearTimeout(timer)
  if (!city) return
  const asked = city
  const q = new URLSearchParams({
    latitude: String(city.lat), longitude: String(city.lon), timezone: 'auto', forecast_days: '7',
    current: 'temperature_2m,weather_code,is_day',
    hourly: 'temperature_2m,weather_code,is_day,precipitation_probability',
    daily: 'weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset',
  })
  try {
    const r = await fetch(`${API}?${q}`)
    if (!r.ok) throw r.status
    const { current: c, hourly: h, daily: d } = await r.json()
    if (asked !== city) return
    data = {
      now: { time: c.time, degrees: c.temperature_2m, code: c.weather_code, day: !!c.is_day, rain: 0 },
      hours: h.time.map((time: string, i: number) => ({ time, degrees: h.temperature_2m[i], code: h.weather_code[i], day: !!h.is_day[i], rain: h.precipitation_probability[i] ?? 0 })),
      days: d.time.map((date: string, i: number) => ({ date, code: d.weather_code[i], low: d.temperature_2m_min[i], high: d.temperature_2m_max[i], rain: d.precipitation_probability_max[i] ?? 0, sunrise: d.sunrise[i], sunset: d.sunset[i] })),
    }
    read = Date.now()
    failed = false
  } catch (e) {
    console.warn('clima', e)
    if (asked !== city) return
    failed = true
  }
  timer = window.setTimeout(load, failed ? 60_000 : 15 * 60_000)
  changed()
}

/** Previsão inventada, só para a prévia da galeria de quem ainda não escolheu cidade. */
function sample(): Forecast {
  const at = (h: number) => `2026-01-0${1 + Math.floor(h / 24)}T${String(h % 24).padStart(2, '0')}:00`
  const hours = [...Array(48)].map((_, i) => ({ time: at(i), degrees: 26 + Math.round(4 * Math.sin((i - 8) / 24 * 2 * Math.PI)), code: [0, 1, 2, 61][Math.floor(i / 3) % 4], day: i % 24 > 5 && i % 24 < 18, rain: 0 }))
  const days = [0, 2, 61, 1, 80, 3, 0].map((code, i) => ({ date: at(i * 6 % 24).slice(0, 8) + `0${i + 1}`, code, low: 22 + i % 3, high: 28 + i % 4, rain: code > 50 ? 60 : 0, sunrise: `2026-01-0${i + 1}T05:10`, sunset: `2026-01-0${i + 1}T17:35` }))
  return { now: { ...hours[14], degrees: 28 }, hours, days }
}

const deg = (n: number) => `${Math.round(n)}°`

/** Próximas horas, com o nascer e o pôr do sol no lugar certo. */
function hourly(f: Forecast, count: number) {
  const start = f.hours.findIndex(h => h.time.slice(0, 13) === f.now.time.slice(0, 13))
  const list = f.hours.slice(Math.max(0, start), start + count + 1).map((h, i) => ({
    time: h.time, html: `<b>${i ? `${+h.time.slice(11, 13)}h` : 'Agora'}</b>${picture(i ? h.code : f.now.code, i ? h.day : f.now.day)}<span class="num">${deg(i ? h.degrees : f.now.degrees)}</span>`,
  }))
  const end = list[list.length - 1]?.time ?? ''
  for (const d of f.days) for (const [time, up] of [[d.sunrise, true], [d.sunset, false]] as const)
    if (time > f.now.time && time < end) list.push({ time, html: `<b class="num">${time.slice(11, 16)}</b>${horizon(up)}<span>${up ? 'Nascer' : 'Pôr'}</span>` })
  return `<div class="hours" style="--n:${count}">${list.sort((a, b) => a.time < b.time ? -1 : 1).slice(0, count).map(h => `<span>${h.html}</span>`).join('')}</div>`
}

function daily(f: Forecast) {
  const days = f.days.slice(1, 6), low = Math.min(...days.map(d => d.low)), range = Math.max(...days.map(d => d.high)) - low || 1
  return `<div class="week">${days.map(d => {
    const [y, m, n] = d.date.split('-').map(Number), name = new Intl.DateTimeFormat('pt-BR', { weekday: 'short' }).format(new Date(y, m - 1, n)).replace('.', '')
    return `<b>${name[0].toUpperCase() + name.slice(1)}</b><span class="chance">${picture(d.code, true)}${d.rain >= 30 ? `<small class="num">${d.rain}%</small>` : ''}</span><span class="num soft">${deg(d.low)}</span>
      <i class="span"><i style="left:${(d.low - low) / range * 100}%;right:${100 - (d.high - low) / range * 100}%;background:linear-gradient(90deg,${heat(d.low)},${heat((d.low + d.high) / 2)},${heat(d.high)})"></i></i><span class="num">${deg(d.high)}</span>`
  }).join('')}</div>`
}

/** Fundo da cor do céu naquele momento, com sol, lua ou estrelas. */
function scene(f: Forecast) {
  const kind = condition(f.now.code, f.now.day)[2], today = f.days.find(d => f.now.time.startsWith(d.date))
  const minutes = (t: string) => +t.slice(11, 13) * 60 + +t.slice(14, 16), now = minutes(f.now.time)
  const edge = today && Math.min(Math.abs(now - minutes(today.sunrise)), Math.abs(now - minutes(today.sunset))) < 45
  return `<div class="scene ${kind} ${edge && kind === 'limpo' ? 'dourado' : f.now.day ? 'dia' : 'noite'}"></div>`
}

const cityOf = (v: unknown) => v && typeof v === 'object' && 'lat' in v ? v as City : null

export const weather: Widget = {
  name: 'Clima',
  designs: {
    agora: { name: 'Pequeno', size: () => [165, 165] },
    horas: { name: 'Médio', size: () => [350, 165] },
    semana: { name: 'Grande', size: () => [350, 365] },
  },
  start(fn) {
    changed = fn
    started = true
    load()
    // O computador pode ter dormido: ao voltar, confere se a leitura envelheceu.
    setInterval(() => { if (city && Date.now() - read > 20 * 60_000 && !failed) load() }, 60_000)
  },
  fields: (): Field[] => [
    { key: 'city', label: 'Cidade', city: true, choices: {} },
    { key: 'back', label: 'Fundo', choices: { ceu: 'Cor do céu', vidro: 'Vidro' } },
  ],
  value: (options, key) => key === 'back' ? String(options.back ?? 'ceu') : '',
  summary: (_, options) => cityOf(options.city)?.name.split(',')[0] ?? 'Cidade da ilha',
  configure(options, common) {
    back = String(options.back ?? 'ceu')
    const next = cityOf(options.city) ?? common?.island.city ?? null
    if (JSON.stringify(next) === JSON.stringify(city)) return
    city = next
    data = null
    failed = false
    if (started) load()
  },
  render(design, preview) {
    const f = data ?? (preview && !city ? sample() : null)
    if (!f) return city
      ? `<div class="stack"><b class="place">${escape(city.name.split(',')[0])}</b><span class="muted push">${failed ? 'Sem conexão. Tento de novo em um minuto.' : 'Carregando'}</span></div>`
      : `<div class="stack"><b class="place">Clima</b><button class="pill push" style="align-self:flex-start" data-tool="settings">Escolher cidade</button></div>`
    const today = f.days.find(d => f.now.time.startsWith(d.date)) ?? f.days[0], [, words] = condition(f.now.code, f.now.day)
    const name = `<b class="place">${escape(city?.name.split(',')[0] ?? 'Sua cidade')}</b>`, limits = `<span class="num">Máx.: ${deg(today.high)} Mín.: ${deg(today.low)}</span>`
    const old = read && Date.now() - read > 2 * 3600_000 ? ' stale' : ''
    const inside = design === 'agora'
      ? `<div class="stack">${name}<span class="degrees">${deg(f.now.degrees)}</span><span class="push">${picture(f.now.code, f.now.day)}</span><b>${words}</b>${limits}</div>`
      : `<div class="stack"><div class="top"><span>${name}<span class="degrees">${deg(f.now.degrees)}</span></span><span class="side-now">${picture(f.now.code, f.now.day)}<b>${words}</b>${limits}</span></div>${hourly(f, 6)}${design === 'semana' ? daily(f) : ''}</div>`
    return `${back === 'ceu' ? scene(f) : ''}<div class="weather ${design}${back === 'ceu' ? ' on-sky' : ''}${old}">${inside}</div>`
  },
}
