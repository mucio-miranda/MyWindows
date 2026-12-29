/** Contas da barra: onde fica cada ícone e quanto ele cresce. Sem tela, só números. */
export interface Slot { w: number; zooms: boolean }
interface Place { x: number; w: number; scale: number }

/** Onda de ampliação: cheia sob o mouse, some a pouco mais de dois ícones de distância. */
function wave(distance: number, reach: number) {
  const t = Math.min(1, Math.abs(distance) / reach)
  return Math.cos(t * Math.PI / 2) ** 2
}

/** Posição de cada item com a barra centrada em `middle`. `mouse` é o cursor na mesma escala e
 *  `amount`, de 0 a 1, o quanto a ampliação já entrou. O ponto sob o mouse não sai do lugar. */
export function arrange(slots: Slot[], middle: number, mouse: number, amount: number, zoom: number, size: number) {
  const total = slots.reduce((n, s) => n + s.w, 0), start = middle - total / 2
  let base = start, wide = 0, anchor: number | null = null
  const out: Place[] = slots.map(s => {
    const near = s.zooms ? wave(mouse - (base + s.w / 2), size * 2.7) * amount : 0
    const scale = 1 + (zoom - 1) * near, w = s.w + size * (scale - 1)
    if (mouse >= base && mouse < base + s.w) anchor = wide + (mouse - base) / s.w * w
    const place = { x: wide, w, scale }
    base += s.w
    wide += w
    return place
  })
  const left = anchor !== null ? mouse - anchor : mouse < start ? start : start + total - wide
  out.forEach(p => { p.x += left })
  return { places: out, left, width: wide, rest: { left: start, width: total } }
}

/** Em que posição entra o item arrastado, com o centro dele em `x`. */
export function dropAt(widths: number[], start: number, x: number) {
  let at = start
  for (let i = 0; i < widths.length; i++) {
    if (x < at + widths[i] / 2) return i
    at += widths[i]
  }
  return widths.length
}
