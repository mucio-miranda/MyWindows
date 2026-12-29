import { findCity, type City } from './api'

const escape = (s: string) => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`)
let found: City[] = [], state: '' | 'busca' | 'vazio' = '', problem = '', timer = 0, asked = ''

/** Campo de cidade com sugestões. `now` é a cidade em uso. */
export function cityField(now?: City | null) {
  return `<input class="search" data-keep="city" type="search" placeholder="${now ? 'Trocar de cidade' : 'Digite o nome da cidade'}" aria-label="Cidade" autocomplete="off" spellcheck="false">
    ${found.length ? `<div class="cities">${found.map((c, n) => { const [name, ...rest] = c.name.split(', '); return `<button data-action="city" data-value="${n}"><b>${escape(name)}</b><small class="muted">${escape(rest.join(', '))}</small></button>` }).join('')}</div>` : ''}
    ${problem ? `<p role="alert">${escape(problem)}</p>` : state === 'busca' ? '<p class="muted">Procurando</p>' : state === 'vazio' ? '<p class="muted">Nenhuma cidade com esse nome.</p>' : now && !found.length ? `<p>Usando ${escape(now.name)}</p>` : ''}
    <p class="muted">A previsão e a busca usam o Open-Meteo, que recebe o que você digita aqui.</p>`
}

/** Sugere enquanto se digita; Enter ou clique escolhe. */
export function startCity(card: HTMLElement, show: () => void, pick: (city: City) => void) {
  const box = () => card.querySelector<HTMLInputElement>('[data-keep="city"]')
  const choose = (city: City) => {
    found = []
    state = ''
    asked = ''
    if (box()) box()!.value = ''
    pick(city)
    show()
  }
  const search = async (text: string) => {
    asked = text
    problem = ''
    if (text.length < 2) { found = []; state = ''; return show() }
    state = 'busca'
    show()
    try {
      const list = await findCity(text)
      // Uma resposta atrasada não pode trocar as sugestões do texto novo.
      if (asked !== text) return
      found = list
      state = list.length ? '' : 'vazio'
    } catch (e) {
      if (asked !== text) return
      found = []
      state = ''
      problem = String(e)
    }
    show()
  }
  card.addEventListener('input', e => {
    const el = e.target as HTMLInputElement
    if (el.dataset?.keep !== 'city') return
    clearTimeout(timer)
    timer = window.setTimeout(() => search(el.value.trim()), 300)
  })
  card.addEventListener('keydown', e => {
    if (e.key !== 'Enter' || (e.target as HTMLElement).dataset?.keep !== 'city') return
    const text = box()!.value.trim()
    if (found.length && asked === text) return choose(found[0])
    clearTimeout(timer)
    search(text)
  })
  card.addEventListener('click', e => {
    const button = (e.target as Element).closest<HTMLElement>('[data-action="city"]')
    if (button) choose(found[+button.dataset.value!])
  })
}
