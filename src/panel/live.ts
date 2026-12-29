import { liveDownload, liveList, liveOwn, livePhoto, livePicture, openLink, updateConfig, type Config } from '../core/api'
import { toggle } from '../core/form'

let shelf: Awaited<ReturnType<typeof liveList>> = { scenes: [], photos: [], own: null }, busy = '', failure = '', asked = false
const thumbs: Record<string, string> = {}

/** As miniaturas só são baixadas quando a pessoa abre esta seção, e aparecem uma a uma. */
async function load(show: () => void) {
  shelf = await liveList()
  show()
  const missing = [...shelf.photos.map(p => p.id), ...(shelf.own ? [shelf.own] : [])].filter(id => !thumbs[id])
  await Promise.all(missing.map(async id => {
    try { thumbs[id] = URL.createObjectURL(new Blob([await livePicture(id)])); show() } catch (e) { console.warn('miniatura', id, e) }
  }))
}

const pick = (action: string, value: string, name: string, on: boolean, thumb = '', inside = '') =>
  `<button class="pick" data-action="${action}" data-value="${value}" aria-pressed="${on}"${busy ? ' disabled' : ''}><span class="shot"${thumb ? ` style="background-image:url(${thumb})"` : ''}>${busy === (value || action) ? 'Baixando…' : inside}</span>${name}</button>`

export function renderLive({ live }: Config, show: () => void) {
  if (!asked) { asked = true; load(show) }
  const scene = shelf.scenes.find(s => s.id === live.scene)
  const photos = shelf.photos.map(p => pick('live-photo', p.id, p.name, live.image === p.id, thumbs[p.id])).join('')
  const own = shelf.own ? pick('live-photo', shelf.own, 'Sua imagem', live.image === shelf.own, thumbs[shelf.own]) : ''
  const author = shelf.photos.find(p => p.id === live.image)?.author
  return `<div class="row"><h1>Fundo</h1></div>${failure ? `<p role="alert">${failure}</p>` : ''}
    <div class="picks">${pick('live', '', 'Do Windows', !scene, '', 'Papel de parede')}${shelf.scenes.map(s => pick('live', s.id, s.name, s === scene, thumbs[shelf.photos.some(p => p.id === live.image) || live.image === shelf.own ? live.image : 'city'])).join('')}</div>
    ${scene ? `<section class="rain-look"><h2>Imagem atrás da chuva</h2><div class="picks">${photos}${own}${pick('live-own', '', shelf.own ? 'Trocar a sua' : 'Do computador', false, '', 'Escolher imagem')}</div>
      <label class="item"><b>Chuva</b><input type="range" min="0" max="100" value="${live.amount}" data-rain></label>
      <div class="item"><b>Relâmpagos</b>${toggle('live-lightning', 'Relâmpagos', live.lightning)}</div>
      <p class="muted">${scene.author} Licença ${scene.license}.${author ? ` Foto de ${author}, no Unsplash.` : ''} <button class="link" data-action="live-source" data-value="${scene.source}">Ver o projeto</button></p></section>` : ''}
    <p class="muted">O fundo animado para de desenhar quando um programa cobre a tela inteira.</p>`
}

export function startLive(card: HTMLElement) {
  card.addEventListener('change', e => {
    const input = e.target as HTMLInputElement
    if (input.matches('[data-rain]')) updateConfig({ live: { amount: +input.value } })
  })
}

export function actLive(action: string, value: string, c: Config, show: () => void) {
  if (action === 'live-source') openLink(value)
  else if (action === 'live-lightning') updateConfig({ live: { lightning: !c.live.lightning } })
  else if (action === 'live') run(value || action, show, async () => { if (value) await liveDownload(value); await updateConfig({ live: { scene: value } }) })
  else if (action === 'live-photo') run(value, show, async () => { await livePhoto(value); await updateConfig({ live: { image: value } }) })
  else if (action === 'live-own') run('escolha', show, async () => { const image = await liveOwn(); if (image) await updateConfig({ live: { image } }) })
  else return false
  return true
}

/** Um pedido por vez, com o erro à vista se algo falhar. */
async function run(id: string, show: () => void, work: () => Promise<unknown>) {
  if (busy) return
  busy = id
  failure = ''
  show()
  try { await work() } catch (e) { failure = String(e) }
  busy = ''
  await load(show)
}
