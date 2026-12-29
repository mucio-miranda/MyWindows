import { getUsage, onUsage, type Limit, type Usage } from '../core/api'
import type { Widget } from './index'

let usage: Usage = { status: 'loading', five_hour: null, week: null, month_tokens: 0, month_days: [] }

const compact = new Intl.NumberFormat('pt-BR', { notation: 'compact', maximumFractionDigits: 1 })
const weekday = new Intl.DateTimeFormat('pt-BR', { weekday: 'short', hour: '2-digit', minute: '2-digit' })
const month = new Intl.DateTimeFormat('pt-BR', { month: 'long' })

/** Janela que já virou conta como zerada, mesmo antes da próxima consulta. */
function read(limit: Limit | null) {
  if (!limit) return { value: null, label: '–', level: 0, left: null as number | null, at: null as Date | null }
  const at = limit.resets_at ? new Date(limit.resets_at) : null
  const left = at ? at.getTime() - Date.now() : null
  const value = left !== null && left <= 0 ? 0 : limit.utilization
  return { value, label: String(Math.round(value)), level: Math.min(value / 100, 1), left, at }
}
const tone = (v: number | null) => v === null ? '' : v >= 90 ? 'critical' : v >= 75 ? 'warn' : ''

function remaining(ms: number | null) {
  if (ms === null || ms <= 0) return 'janela livre'
  const minutes = Math.ceil(ms / 60000), h = Math.floor(minutes / 60)
  return h ? `${h}h ${String(minutes % 60).padStart(2, '0')}min` : `${minutes}min`
}

const problem = () => ({ loading: 'Carregando', expired: 'Abra o Claude Code', login: 'Faça login no Claude Code', offline: 'Sem conexão', busy: 'Tentando de novo', ok: '' })[usage.status]
const percent = (label: string) => label === '–' ? label : `<span>${label}<span class="unit">%</span></span>`

function ring(r: number, width: number, level: number, tone: string) {
  const length = 2 * Math.PI * r
  return `<circle class="track" cx="64" cy="64" r="${r}" stroke-width="${width}"/>` +
    (level > 0 ? `<circle class="level ${tone}" cx="64" cy="64" r="${r}" stroke-width="${width}" stroke-dasharray="${length * level} ${length}" transform="rotate(-90 64 64)"/>` : '')
}
const bar = (level: number, tone: string, width: number) =>
  `<svg width="${width}" height="6"><path class="track" stroke-width="6" stroke-linecap="round" d="M3 3H${width - 3}"/>${level > 0 ? `<path class="level ${tone}" stroke-width="6" d="M3 3H${3 + (width - 6) * level}"/>` : ''}</svg>`

function days(width: number, height: number) {
  const total = new Date(new Date().getFullYear(), new Date().getMonth() + 1, 0).getDate()
  const top = Math.max(...usage.month_days, 1), step = width / total
  return `<svg class="bars" width="${width}" height="${height}">${Array.from({ length: total }, (_, i) => {
    const h = Math.max(2, (usage.month_days[i] ?? 0) / top * height)
    return `<rect class="${i === usage.month_days.length - 1 ? 'now' : ''}" x="${i * step}" y="${height - h}" width="${step - 2}" height="${h}" rx="1.5"/>`
  }).join('')}</svg>`
}

export const claude: Widget = {
  name: 'Uso do Claude',
  designs: {
    aneis: { name: 'Anéis', size: () => [350, 164] },
    barras: { name: 'Barras', size: () => [350, 164] },
    foco: { name: 'Foco', size: () => [165, 165] },
  },
  start(changed) {
    const apply = (u: Usage) => { usage = u; changed() }
    onUsage(apply).then(getUsage).then(apply)
    setInterval(changed, 30_000)
  },
  render(design) {
    const five = read(usage.five_hour), week = read(usage.week), note = problem()
    const stale = usage.status === 'ok' ? '' : 'stale'
    const weekEnds = week.at && week.left! > 0 ? weekday.format(week.at).replace('.', '') : ''
    const tokens = usage.month_days.length ? `${compact.format(usage.month_tokens)} tokens` : 'contando'

    if (design === 'foco') return `<div class="stack">
      <div class="muted">Claude, 5 horas</div>
      <div class="big ${stale}" style="font-size:54px;margin-top:10px">${percent(five.label)}</div>
      <div class="muted num" style="margin-top:4px">${note || remaining(five.left)}</div>
      <div class="push ${stale}">${bar(five.level, tone(five.value), 129)}</div></div>`

    if (design === 'barras') return `<div class="stack meters">
      <div><div class="row"><span><b>5 horas</b> <span class="muted num">${note || remaining(five.left)}</span></span><b class="num">${five.label}%</b></div><div class="${stale}">${bar(five.level, tone(five.value), 314)}</div></div>
      <div><div class="row"><span><b>Semana</b> <span class="muted num">${weekEnds}</span></span><b class="num">${week.label}%</b></div><div class="${stale}">${bar(week.level, tone(week.value), 314)}</div></div>
      <div><div class="row"><span><b>Mês</b> <span class="muted">${month.format(new Date())}</span></span><b class="num">${tokens}</b></div>${days(314, 20)}</div></div>`

    return `<div class="rings">
      <div class="dial ${stale}"><svg width="128" height="128">${ring(59, 9, five.level, tone(five.value))}${ring(46, 9, week.level, tone(week.value))}</svg><div class="big">${percent(five.label)}</div></div>
      <div class="legend">
        <div><div class="row"><span>5 horas</span><span class="num">${five.label}%</span></div><small class="muted num">${note || remaining(five.left)}</small></div>
        <div><div class="row"><span>Semana</span><span class="num">${week.label}%</span></div><small class="muted num">${weekEnds ? `renova ${weekEnds}` : 'janela livre'}</small></div>
        <div class="row"><span>Mês</span><span class="num">${tokens}</span></div>
      </div></div>`
  },
}
