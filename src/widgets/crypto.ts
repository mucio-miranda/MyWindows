import type { Options } from '../core/api'
import type { Widget } from './index'

export const COINS: Record<string, string> = {
  BTC: 'Bitcoin', ETH: 'Ethereum', SOL: 'Solana', BNB: 'BNB', XRP: 'XRP', DOGE: 'Dogecoin', ADA: 'Cardano', LINK: 'Chainlink', AVAX: 'Avalanche', LTC: 'Litecoin',
}
export const CURRENCIES: Record<string, { name: string; quote: string; code: string }> = {
  BRL: { name: 'Real', quote: 'BRL', code: 'BRL' },
  USD: { name: 'Dólar', quote: 'USDT', code: 'USD' },
}
const REST = 'https://data-api.binance.vision/api/v3'
const STREAM = 'wss://data-stream.binance.vision/stream?streams='

interface Quote { price: number; open: number; history: number[] }
let quotes: Record<string, Quote> = {}
let coins: string[] = [], list: string[] = [], main = 'BTC', quote = 'BRL', key = '', live = false
let socket: WebSocket | undefined, retry = 0, timer = 0
let changed = () => {}

async function history(coin: string) {
  const rows: string[][] = await (await fetch(`${REST}/klines?symbol=${coin}${quote}&interval=15m&limit=96`)).json()
  return rows.map(r => +r[4])
}

/** Preço de abertura e gráfico vêm por consulta; o preço ao vivo, pelo streaming. */
async function load() {
  const session = key
  await Promise.all(coins.map(async coin => {
    try {
      const [day, points] = await Promise.all([fetch(`${REST}/ticker/24hr?symbol=${coin}${quote}`).then(r => r.ok ? r.json() : Promise.reject(r.status)), history(coin)])
      if (session === key) quotes[coin] = { price: +day.lastPrice, open: +day.openPrice, history: points }
    } catch (e) { console.warn(coin, e) }
  }))
  if (session === key) changed()
}

function connect() {
  clearTimeout(timer)
  if (socket) { socket.onclose = null; socket.close() }
  if (!coins.length) return
  const ws = socket = new WebSocket(STREAM + coins.map(c => `${(c + quote).toLowerCase()}@miniTicker`).join('/'))
  ws.onopen = () => { live = true; retry = 0; load() }
  ws.onmessage = e => {
    const { data } = JSON.parse(e.data), q = quotes[data.s.slice(0, -quote.length)]
    if (!q) return
    q.price = +data.c; q.open = +data.o
    q.history[q.history.length - 1] = q.price
    changed()
  }
  ws.onclose = () => {
    live = false
    changed()
    timer = setTimeout(connect, Math.min(60_000, 2000 * 2 ** retry++))
  }
}

function money(value: number) {
  const digits = value >= 10_000 ? 0 : value >= 1 ? 2 : 4
  return new Intl.NumberFormat('pt-BR', { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(value)
}
const symbol = () => quote === 'BRL' ? 'R$' : 'US$'

function change(q: Quote) {
  const value = (q.price / q.open - 1) * 100
  const text = Math.abs(value).toLocaleString('pt-BR', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
  return { up: value >= 0, html: `<span class="num ${value >= 0 ? 'up' : 'down'}">${value >= 0 ? '↑' : '↓'} ${text}%</span>` }
}

function spark(points: number[], w: number, h: number, area = false) {
  if (points.length < 2) return ''
  const low = Math.min(...points), range = Math.max(...points) - low || 1
  const d = points.map((p, i) => `${(i / (points.length - 1) * w).toFixed(1)} ${(h - 2 - (p - low) / range * (h - 4)).toFixed(1)}`).join('L')
  return `<svg viewBox="0 0 ${w} ${h}" preserveAspectRatio="none">${area ? `<path class="area" d="M${d}L${w} ${h}L0 ${h}Z"/>` : ''}<path class="spark" d="M${d}"/></svg>`
}

const codes = Object.fromEntries(Object.keys(COINS).map(c => [c, c]))

/** Completa o que falta e descarta moeda que não existe mais. */
function read(o: Options) {
  const list = (Array.isArray(o.coins) ? o.coins : ['BTC', 'ETH', 'SOL']).filter(c => c in COINS)
  return { coin: String(o.coin) in COINS ? String(o.coin) : 'BTC', coins: list, list, currency: String(o.currency) in CURRENCIES ? String(o.currency) : 'BRL' }
}

export const crypto: Widget = {
  name: 'Criptomoedas',
  designs: {
    destaque: { name: 'Destaque', size: () => [350, 164] },
    lista: { name: 'Lista', size: o => [350, Math.max(1, read(o).list.length) * 48 + 24] },
    foco: { name: 'Foco', size: () => [165, 165] },
  },
  start(fn) {
    changed = fn
    setInterval(load, 5 * 60_000)
  },
  fields: design => [
    design === 'lista'
      ? { key: 'coins', label: 'Moedas', many: true, choices: codes, note: 'Aparecem na ordem em que você escolhe.' }
      : { key: 'coin', label: 'Moeda', choices: codes },
    { key: 'currency', label: 'Preço em', choices: Object.fromEntries(Object.entries(CURRENCIES).map(([k, c]) => [k, c.name])) },
  ],
  value: (options, key) => read(options)[key as 'coin'],
  summary: (design, options) => { const o = read(options); return `${design === 'lista' ? o.list.join(', ') : COINS[o.coin]} em ${CURRENCIES[o.currency].name.toLowerCase()}` },
  configure(options) {
    const o = read(options), next = JSON.stringify(o)
    if (next === key) return
    key = next
    main = o.coin
    list = o.list
    coins = [...new Set([main, ...list])]
    quote = CURRENCIES[o.currency].quote
    quotes = {}
    connect()
  },
  render(design) {
    const stale = live ? '' : 'stale'
    if (design === 'lista') return `<div class="coins ${stale}" style="margin:-6px 0">${list.map(coin => {
      const q = quotes[coin]
      if (!q) return `<div class="coin"><span><b>${coin}</b><small class="muted">${COINS[coin]}</small></span><span></span><span class="price muted">–</span></div>`
      const c = change(q)
      return `<div class="coin"><span><b>${coin}</b><small class="muted">${COINS[coin]}</small></span><span class="${c.up ? 'up' : 'down'}">${spark(q.history, 100, 24)}</span><span class="price"><b class="num">${symbol()} ${money(q.price)}</b><small>${c.html}</small></span></div>`
    }).join('')}</div>`

    const coin = main, q = quotes[coin]
    if (!q) return `<div class="stack"><div>${COINS[coin]}</div><div class="muted push">${live ? 'Carregando' : 'Conectando'}</div></div>`
    const c = change(q)
    if (design === 'foco') return `<div class="stack ${stale}">
      <div class="row"><b style="font-weight:600">${coin}</b>${c.html}</div>
      <div class="muted" style="margin-top:14px">${symbol()}</div>
      <div class="big" style="font-size:${money(q.price).length > 8 ? 28 : 33}px;margin-top:3px">${money(q.price)}</div>
      <div class="push ${c.up ? 'up' : 'down'}" style="height:34px">${spark(q.history, 129, 34)}</div></div>`
    return `<div class="hero ${stale}">
      <div class="row"><span><b style="font-weight:600">${COINS[coin]}</b> <span class="muted">${coin}</span></span>${c.html}</div>
      <div class="big" style="font-size:40px;margin-top:10px"><span class="unit" style="margin:0 .3em 0 0">${symbol()}</span>${money(q.price)}</div>
      <div class="chart ${c.up ? 'up' : 'down'}">${spark(q.history, 350, 62, true)}</div></div>`
  },
}
