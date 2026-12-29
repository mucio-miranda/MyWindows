/** Lista que se arruma arrastando, como a da Central de Controle do iOS: segure a linha e leve para cima ou para baixo. */
interface Drag { row: HTMLElement; rows: HTMLElement[]; scroll: HTMLElement | null; y: number; top: number; from: number; to: number; h: number; moving: boolean }

export const GRIP = '<svg class="grip" viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 5h11M2.5 8h11M2.5 11h11"/></svg>'

export function startOrder(card: HTMLElement, done: (order: string[]) => void) {
  let drag: Drag | null = null
  const list = () => [...card.querySelectorAll<HTMLElement>('.order [data-sort]')]
  const save = (rows: HTMLElement[], from: number, to: number) => {
    const order = rows.map(r => r.dataset.sort!)
    order.splice(to, 0, ...order.splice(from, 1))
    done(order)
  }
  const place = (d: Drag, shift: number) => d.rows.forEach((r, i) => {
    const y = i === d.from ? shift : i > d.from && i <= d.to ? -d.h : i < d.from && i >= d.to ? d.h : 0
    r.style.transform = y ? `translateY(${y}px)` : ''
  })

  function end(keep: boolean) {
    const d = drag
    drag = null
    if (!d?.moving) return
    d.row.classList.remove('held')
    if (!keep) d.to = d.from
    // A linha pousa no lugar novo; a lista refeita já vem nessa ordem.
    place(d, (d.to - d.from) * d.h)
    if (d.to !== d.from) save(d.rows, d.from, d.to)
  }

  card.addEventListener('pointerdown', e => {
    const at = e.target as Element, row = at.closest<HTMLElement>('.order [data-sort]')
    if (e.button || !row || at.closest('.switch')) return
    const rows = list(), from = rows.indexOf(row), scroll = row.closest<HTMLElement>('.scroll')
    drag = { row, rows, scroll, y: e.clientY, top: scroll?.scrollTop ?? 0, from, to: from, h: row.offsetHeight, moving: false }
  })
  addEventListener('pointermove', e => {
    const d = drag
    if (!d) return
    if (!e.buttons || !d.row.isConnected) return end(false)
    if (!d.moving && Math.abs(e.clientY - d.y) < 4) return
    d.moving = true
    d.row.classList.add('held')
    if (d.scroll) {
      const r = d.scroll.getBoundingClientRect()
      if (e.clientY < r.top + 36) d.scroll.scrollTop -= 8
      else if (e.clientY > r.bottom - 36) d.scroll.scrollTop += 8
    }
    const last = d.rows.length - 1, shift = Math.max(-d.from * d.h, Math.min((last - d.from) * d.h, e.clientY - d.y + (d.scroll?.scrollTop ?? 0) - d.top))
    d.to = d.from + Math.round(shift / d.h)
    place(d, shift)
  })
  addEventListener('pointerup', () => end(true))
  addEventListener('pointercancel', () => end(false))

  card.addEventListener('keydown', e => {
    const row = (e.target as Element).closest<HTMLElement>('.order [data-sort]'), step = { ArrowUp: -1, ArrowDown: 1 }[e.key]
    if (!row || e.target !== row || !step) return
    e.preventDefault()
    const rows = list(), from = rows.indexOf(row), to = from + step, name = row.dataset.sort
    if (to < 0 || to >= rows.length) return
    save(rows, from, to)
    setTimeout(() => card.querySelector<HTMLElement>(`[data-sort="${name}"]`)?.focus(), 120)
  })
}
