import { updateConfig, type Config } from '../core/api'
import { Glass } from '../core/glass'
import type { Backdrop } from '../core/wallpaper'
import { resolve } from '../themes'

/** Amostra do Liquid Glass: dois vidros sobre uma cena nossa, com claro, escuro e linhas finas
 *  para dar para ver a lente e o desfoque em qualquer ponto do controle. */
const PAD = 14, SHAPES = [{ x: .27, w: 150, h: 116, r: 28, html: '<span class="big num">9:41</span><span>Segunda, 9 de junho</span>' }, { x: .73, w: 156, h: 48, r: 24, html: '<span>Liquid Glass</span>' }]
let level = -1, wall: HTMLCanvasElement | null = null, drawn = ''
let samples: { el: HTMLElement; canvas: HTMLCanvasElement; glass: Glass }[] = []

function build() {
  wall = document.createElement('canvas')
  wall.className = 'wall'
  samples = SHAPES.map(s => {
    const canvas = document.createElement('canvas'), el = document.createElement('div')
    el.className = 'sample'
    el.dataset.theme = 'glass'
    el.innerHTML = s.html
    el.style.color = 'var(--text)'
    return { el, canvas, glass: new Glass(canvas, tone => { el.dataset.tone = tone }) }
  })
}

/** Fitas de cor desenhadas por código, sempre na resolução da tela. */
function scene(ctx: OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D, w: number, h: number) {
  const sky = ctx.createLinearGradient(0, 0, w, h)
  ;[['#fff1d6', 0], ['#ffc79a', .28], ['#ff8f8a', .5], ['#8a5cf0', .78], ['#1b1464', 1]].forEach(([c, at]) => sky.addColorStop(at as number, c as string))
  ctx.fillStyle = sky
  ctx.fillRect(0, 0, w, h)
  const ribbons = [['#ffe9b8', '#ff9d6b', -.06, .34], ['#ff9a76', '#f0457e', .12, .5], ['#ff5f8f', '#8b3df0', .3, .68], ['#a35bff', '#3a49f5', .48, .86], ['#4d7dff', '#12c2e9', .66, 1.02], ['#1c2fae', '#0a0f3d', .84, 1.22]] as const
  for (const [from, to, left, right] of ribbons) {
    const edge = new Path2D(), y0 = h * (left + .32), y1 = h * (right - .42)
    edge.moveTo(0, y0)
    edge.bezierCurveTo(w * .26, y0 - h * .5, w * .4, y1 + h * .72, w * .62, y1 + h * .22)
    edge.bezierCurveTo(w * .78, y1 - h * .14, w * .9, y1 - h * .1, w, y1 + h * .12)
    const body = new Path2D(edge)
    body.lineTo(w, h * 1.4)
    body.lineTo(0, h * 1.4)
    body.closePath()
    const fill = ctx.createLinearGradient(0, h * left, w, h * right)
    fill.addColorStop(0, from)
    fill.addColorStop(1, to)
    ctx.save()
    ctx.shadowColor = 'rgb(20 8 60 / .38)'
    ctx.shadowBlur = h * .13
    ctx.shadowOffsetY = -h * .02
    ctx.fillStyle = fill
    ctx.fill(body)
    ctx.restore()
    ctx.strokeStyle = 'rgb(255 255 255 / .55)'
    ctx.lineWidth = h / 150
    ctx.stroke(edge)
  }
}

function paint(box: HTMLElement, c: Config) {
  const w = box.clientWidth, h = box.clientHeight, k = devicePixelRatio, { frost } = resolve(c.theme, c.material, level)
  if (!w) return
  const size = `${w}x${h}@${k}`
  if (drawn !== `${size}:${frost}`) {
    const W = Math.round(w * k), H = Math.round(h * k)
    if (!drawn.startsWith(`${size}:`)) {
      Object.assign(wall!, { width: W, height: H })
      scene(wall!.getContext('2d')!, W, H)
    }
    drawn = `${size}:${frost}`
    const image = new OffscreenCanvas(W, H), ctx = image.getContext('2d')!
    ctx.drawImage(wall!, 0, 0)
    ctx.filter = `blur(${frost * k}px)`
    ctx.drawImage(wall!, 0, 0)
    const back: Backdrop = { x: 0, y: 0, width: W, height: H, image }
    samples.forEach(s => s.glass.setBackdrops([back]))
  }
  const { material } = resolve(c.theme, c.material, level)
  SHAPES.forEach((s, i) => {
    const { el, canvas, glass } = samples[i], left = Math.round(w * s.x - s.w / 2), top = Math.round((h - s.h) / 2)
    Object.assign(canvas.style, { left: `${left - PAD}px`, top: `${top - PAD}px`, width: `${s.w + PAD * 2}px`, height: `${s.h + PAD * 2}px` })
    Object.assign(el.style, { left: `${left}px`, top: `${top}px`, width: `${s.w}px`, height: `${s.h}px` })
    el.dataset.clear = String(level < .4)
    glass.draw(s.h < 60 ? { ...material, depth: 14 } : material, { x: (left - PAD) * k, y: (top - PAD) * k }, s.r, PAD, [s.w + PAD * 2, s.h + PAD * 2])
  })
}

export function fillStage(card: HTMLElement, c: Config) {
  const box = card.querySelector<HTMLElement>('[data-stage]')
  if (!box) return
  if (level < 0) level = c.glass
  if (!wall) build()
  // A tela pode ter sido refeita: os mesmos vidros voltam para o lugar.
  if (!box.firstChild) box.append(wall!, ...samples.flatMap(s => [s.canvas, s.el]))
  const slide = card.querySelector<HTMLInputElement>('[data-glass]')!
  if (document.activeElement !== slide) { level = c.glass; slide.value = String(Math.round(level * 100)) }
  paint(box, c)
}

export function startStage(card: HTMLElement, current: () => Config) {
  let timer = 0
  card.addEventListener('input', e => {
    const slide = e.target as HTMLInputElement
    if (slide.dataset.glass === undefined) return
    // Perto do meio, encaixa no padrão da Apple.
    if (Math.abs(+slide.value - 50) < 4) slide.value = '50'
    level = +slide.value / 100
    paint(card.querySelector('[data-stage]')!, current())
    // As janelas acompanham o dedo, sem gravar a cada pixel.
    timer ||= window.setTimeout(() => { timer = 0; updateConfig({ glass: level }) }, 70)
  })
}
