const choice = (action: string, value: string, label: string, on: boolean) =>
  `<button data-action="${action}" data-value="${value}" aria-pressed="${on}">${label}</button>`
export const choices = (action: string, list: Record<string, string>, on: (key: string) => boolean) =>
  `<div class="choices">${Object.entries(list).map(([k, label]) => choice(action, k, label, on(k))).join('')}</div>`
export const names = (list: Record<string, { name: string }>) => Object.fromEntries(Object.entries(list).map(([k, v]) => [k, v.name]))
export const toggle = (action: string, label: string, on: boolean, value = '') =>
  `<button class="switch" role="switch" data-action="${action}" data-value="${value}" aria-label="${label}" aria-checked="${on}"></button>`
export const close = `<button class="round" data-action="close" data-value="" aria-label="Fechar"><svg viewBox="0 0 12 12"><path d="M1 1l10 10M11 1L1 11"/></svg></button>`

/** Os botões das janelas que podem ocupar a tela: minimizar, tela cheia e fechar. */
export const controls = `<button class="round" data-action="minimize" data-value="" aria-label="Minimizar" title="Minimizar"><svg viewBox="0 0 12 12"><path d="M1.5 6h9"/></svg></button><button class="round" data-action="full" data-value="" aria-label="Tela cheia" title="Tela cheia (F11)"><svg viewBox="0 0 12 12"><path d="M7.2 1.5h3.3v3.3M4.8 10.5H1.5V7.2"/></svg></button>${close}`

/** Liga os botões [data-action] de uma janela a uma função. */
export function onAction(card: HTMLElement, fn: (action: string, value: string) => void) {
  card.addEventListener('click', e => {
    const button = (e.target as Element).closest<HTMLElement>('[data-action]')
    if (button) fn(button.dataset.action!, button.dataset.value ?? '')
  })
}
