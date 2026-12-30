/** O cérebro como rede: um canvas que se arruma sozinho, para e só volta a desenhar quando algo muda. */
export interface Dot { kind: 'project' | 'list' | 'part' | 'item' | 'note'; name: string; about: string; link: string; file: string | null; list: number | null }
export interface Net { dots: Dot[]; ties: [number, number][] }
interface Body { x: number; y: number; vx: number; vy: number; r: number }

const SIZE = { project: 9, list: 12, part: 5, item: 3, note: 3 }
const HUES = [250, 150, 60, 320, 200, 100, 20, 285]
const FONT = '"Segoe UI Variable Text", "Segoe UI", sans-serif'

let net: Net = { dots: [], ties: [] }, near: number[][] = [], bodies: Body[] = [], colors: string[] = []
let canvas: HTMLCanvasElement | null = null, picked = -1, over = -1, found: Set<number> | null = null
let zoom = 1, cx = 0, cy = 0, heat = 0, frame = 0, wide = 0, high = 0, ink = '#fff', fitted = false
let choose: (i: number) => void = () => {}

export const dots = () => net.dots
export const around = (i: number) => near[i] ?? []
/** A cor da lista na tela e na legenda. Clara no vidro escuro, escura no claro. */
export const hue = (list: number) => `oklch(${light() ? '.8 .12' : '.52 .15'} ${HUES[net.dots.slice(0, list).filter(d => d.kind === 'list').length % HUES.length]})`
const light = () => +(/\d+/.exec(ink)?.[0] ?? 255) > 128

/** Um projeto que só se liga ao de cima, como um cliente da agência: ponto menor, nome só de perto. */
const minor = (i: number) => near[i].length === 1 && net.dots[near[i][0]].kind === 'project'

export function setNet(next: Net) {
  net = next
  near = net.dots.map(() => [])
  for (const [a, b] of net.ties) { near[a].push(b); near[b].push(a) }
  // Começa espalhado por grupo: listas e projetos em volta do centro, o resto perto de quem o liga.
  const tops = net.dots.map((d, i) => d.kind === 'list' || d.kind === 'project' ? i : -1).filter(i => i >= 0)
  bodies = []
  net.dots.forEach((d, i) => {
    const at = tops.indexOf(i), up = near[i].find(n => n < i && bodies[n]), a = at < 0 ? i * 2.4 : at / tops.length * Math.PI * 2
    const from = at < 0 && up !== undefined ? bodies[up] : { x: 0, y: 0 }, far = at < 0 ? 30 : 320
    bodies.push({ x: from.x + Math.cos(a) * far, y: from.y + Math.sin(a) * far, vx: 0, vy: 0, r: d.kind === 'project' ? minor(i) ? 5 : 8 + Math.min(6, Math.sqrt(near[i].length) * .7) : SIZE[d.kind] })
  })
  picked = over = -1
  fitted = false
  heat = 1
  // Abre quase no lugar: só o fim da arrumação aparece.
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches
  while (heat > (still ? 0 : .3)) step()
  paint()
}

function step() {
  heat = heat < .02 ? 0 : heat * .982
  for (let i = 0; i < bodies.length; i++) {
    const a = bodies[i]
    for (let j = i + 1; j < bodies.length; j++) {
      const b = bodies[j], dx = a.x - b.x || .1, dy = a.y - b.y || .1, d = dx * dx + dy * dy
      if (d > 90000) continue
      const push = heat * 26 * (a.r * b.r / 14 + 1) / (d + 30)
      a.vx += dx * push; a.vy += dy * push; b.vx -= dx * push; b.vy -= dy * push
    }
    a.vx -= a.x * .006 * heat; a.vy -= a.y * .006 * heat
  }
  for (const [i, j] of net.ties) {
    const a = bodies[i], b = bodies[j], kinds = [net.dots[i].kind, net.dots[j].kind]
    // Um item é da lista dele; a ligação com um projeto só puxa de leve.
    const loose = kinds.includes('project') && kinds.includes('item'), rest = kinds.includes('list') ? 80 : kinds[0] === kinds[1] ? 60 : 34, dx = b.x - a.x, dy = b.y - a.y, d = Math.hypot(dx, dy) || 1
    // Quem tem muitas ligações pesa mais e quase não se move; sem isso, a soma delas o arremessa.
    const na = near[i].length, nb = near[j].length, pull = heat * (loose ? .06 : .9) / Math.min(na, nb) * (d - (loose ? 160 : rest)) / d, mine = nb / (na + nb)
    a.vx += dx * pull * mine; a.vy += dy * pull * mine; b.vx -= dx * pull * (1 - mine); b.vy -= dy * pull * (1 - mine)
  }
  for (const b of bodies) { b.vx *= .72; b.vy *= .72; b.x += b.vx; b.y += b.vy }
}

/** Enquadra tudo, ou só os pontos pedidos. */
function fit(only?: number[]) {
  const some = only?.map(i => bodies[i]) ?? bodies
  if (!some.length || !wide) return
  const xs = some.map(b => b.x), ys = some.map(b => b.y), l = Math.min(...xs), r = Math.max(...xs), t = Math.min(...ys), b = Math.max(...ys)
  zoom = Math.min(only ? 1.8 : 1.4, Math.max(.25, Math.min((wide - 90) / (r - l || 1), (high - 70) / (b - t || 1))))
  cx = (l + r) / 2; cy = (t + b) / 2
}

export const paint = () => { frame ||= requestAnimationFrame(draw) }
function draw() {
  frame = 0
  if (!canvas?.isConnected || !wide) return
  if (heat) { step(); step(); if (!fitted) fit() ; paint() }
  const c = canvas.getContext('2d')!, k = canvas.width / wide
  c.setTransform(k, 0, 0, k, 0, 0)
  c.clearRect(0, 0, wide, high)
  c.translate(wide / 2, high / 2); c.scale(zoom, zoom); c.translate(-cx, -cy)
  const focus = over >= 0 ? over : picked, lit = focus >= 0 ? new Set([focus, ...near[focus]]) : found
  c.strokeStyle = ink
  for (const strong of [false, true]) {
    c.globalAlpha = strong ? .6 : lit ? .05 : .16
    c.lineWidth = (strong ? 1.4 : 1) / zoom
    c.beginPath()
    for (const [a, b] of net.ties) if ((focus >= 0 && (a === focus || b === focus)) === strong) { c.moveTo(bodies[a].x, bodies[a].y); c.lineTo(bodies[b].x, bodies[b].y) }
    c.stroke()
  }
  bodies.forEach((b, i) => {
    const d = net.dots[i]
    c.globalAlpha = lit && !lit.has(i) ? .16 : d.kind === 'note' ? .6 : 1
    c.fillStyle = d.list === null ? ink : colors[d.list]
    c.beginPath(); c.arc(b.x, b.y, b.r, 0, 7); c.fill()
    if (i === picked) { c.strokeStyle = ink; c.lineWidth = 2 / zoom; c.beginPath(); c.arc(b.x, b.y, b.r + 4 / zoom, 0, 7); c.stroke() }
  })
  // Nomes: os maiores sempre, os outros quando há espaço. Um nunca fica em cima do outro.
  const taken: number[][] = [], rank = (i: number) => (i === focus ? 9 : 0) + (lit?.has(i) ? 4 : 0) + ({ list: 3, project: 2, part: 1, item: 0, note: 0 })[net.dots[i].kind] + bodies[i].r / 100
  c.textAlign = 'center'; c.textBaseline = 'top'; c.fillStyle = ink
  const named = bodies.map((_, i) => i).filter(i => { const kind = net.dots[i].kind; return lit ? lit.has(i) : kind === 'list' || kind === 'project' && !minor(i) || zoom > (kind === 'item' || kind === 'note' ? 1.7 : .9) }).sort((a, b) => rank(b) - rank(a))
  for (const i of named) {
    const d = net.dots[i], b = bodies[i], px = d.kind === 'list' ? 13 : 12, text = d.name.length > 34 ? `${d.name.slice(0, 32)}…` : d.name
    c.font = `${d.kind === 'list' || d.kind === 'project' || i === focus ? 600 : 400} ${px / zoom}px ${FONT}`
    const w = c.measureText(text).width * zoom, x = (b.x - cx) * zoom + wide / 2, y = (b.y + b.r - cy) * zoom + high / 2 + 4
    if (x + w / 2 < 0 || x - w / 2 > wide || y > high || y < -20) continue
    if (taken.some(([l, t, r, u]) => x - w / 2 < r && x + w / 2 > l && y < u && y + px + 3 > t)) continue
    taken.push([x - w / 2 - 4, y, x + w / 2 + 4, y + px + 3])
    c.globalAlpha = lit || d.kind === 'list' || d.kind === 'project' ? 1 : .75
    c.fillText(text, b.x, b.y + b.r + 4 / zoom)
  }
  c.globalAlpha = 1
}

const spot = (e: { offsetX: number; offsetY: number }) => ({ x: (e.offsetX - wide / 2) / zoom + cx, y: (e.offsetY - high / 2) / zoom + cy })
function hit(e: MouseEvent) {
  const p = spot(e)
  let best = -1, least = Infinity
  bodies.forEach((b, i) => { const d = Math.hypot(b.x - p.x, b.y - p.y) - b.r; if (d < 7 / zoom && d < least) { least = d; best = i } })
  return best
}

/** Marca um ponto. Vindo de fora do desenho, leva a vista até ele e os vizinhos. */
export function pickDot(i: number, move = false) {
  picked = i
  over = -1
  if (move && i >= 0) { fitted = true; fit([i, ...near[i]]) }
  paint()
}
export function findDots(some: Set<number> | null) { found = some; paint() }
export function whole() { fitted = heat > 0 ? false : true; fit(); paint() }

export function attach(el: HTMLCanvasElement, onPick: (i: number) => void) {
  choose = onPick
  if (canvas === el) return paint()
  canvas = el
  new ResizeObserver(() => {
    if (!el.isConnected || !el.clientWidth) return
    const first = !wide
    wide = el.clientWidth; high = el.clientHeight
    el.width = wide * devicePixelRatio; el.height = high * devicePixelRatio
    look()
    if (first || !fitted) fit()
    paint()
  }).observe(el)
  let held = -1, from: { x: number; y: number } | null = null, moved = false
  el.onpointerdown = e => { if (e.button) return; el.setPointerCapture(e.pointerId); held = hit(e); from = { x: e.offsetX, y: e.offsetY }; moved = false }
  el.onpointermove = e => {
    if (!from) { const at = hit(e); if (at !== over) { over = at; el.style.cursor = at < 0 ? '' : 'pointer'; paint() } return }
    if (!moved && Math.hypot(e.offsetX - from.x, e.offsetY - from.y) < 4) return
    moved = fitted = true
    if (held >= 0) { Object.assign(bodies[held], spot(e), { vx: 0, vy: 0 }); heat = Math.max(heat, .25) }
    else { cx -= (e.offsetX - from.x) / zoom; cy -= (e.offsetY - from.y) / zoom; from = { x: e.offsetX, y: e.offsetY } }
    paint()
  }
  el.onpointerup = () => { if (from && !moved) choose(held); from = null; held = -1 }
  el.onpointercancel = () => { from = null; held = -1 }
  el.onpointerleave = () => { if (!from && over >= 0) { over = -1; paint() } }
  el.addEventListener('wheel', e => {
    e.preventDefault()
    const before = spot(e)
    zoom = Math.min(5, Math.max(.2, zoom * Math.exp(-e.deltaY * .0012)))
    const after = spot(e)
    cx += before.x - after.x; cy += before.y - after.y
    fitted = true
    paint()
  }, { passive: false })
}

/** Relê a cor do texto do vidro, que muda com o tema. */
export function look() {
  if (canvas?.isConnected) ink = `rgb(${getComputedStyle(canvas).getPropertyValue('--ink')})`
  colors = net.dots.map((d, i) => d.kind === 'list' ? hue(i) : '')
  paint()
}
