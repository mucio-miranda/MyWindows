const choice = (action: string, value: string, label: string, on: boolean) =>
  `<button data-action="${action}" data-value="${value}" aria-pressed="${on}">${label}</button>`
export const choices = (action: string, list: Record<string, string>, on: (key: string) => boolean) =>
  `<div class="choices">${Object.entries(list).map(([k, label]) => choice(action, k, label, on(k))).join('')}</div>`
export const names = (list: Record<string, { name: string }>) => Object.fromEntries(Object.entries(list).map(([k, v]) => [k, v.name]))
export const toggle = (action: string, label: string, on: boolean, value = '') =>
  `<button class="switch" role="switch" data-action="${action}" data-value="${value}" aria-label="${label}" aria-checked="${on}"></button>`
export const close = `<button class="round" data-action="close" data-value="" aria-label="Fechar"><svg viewBox="0 0 12 12"><path d="M1 1l10 10M11 1L1 11"/></svg></button>`

/** Liga os botões [data-action] de uma janela a uma função. */
export function onAction(card: HTMLElement, fn: (action: string, value: string) => void) {
  card.addEventListener('click', e => {
    const button = (e.target as Element).closest<HTMLElement>('[data-action]')
    if (button) fn(button.dataset.action!, button.dataset.value ?? '')
  })
}
