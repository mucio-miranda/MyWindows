import type { Config, Options } from '../core/api'
import { ask } from './ask'
import { claude } from './claude'
import { relogio } from './clock'
import { crypto } from './crypto'
import { weather } from './weather'

export interface Design { name: string; size: (o: Options) => [number, number] }
/** Uma opção do widget. A tela de ajustes é montada a partir desta lista. */
export interface Field { key: string; label: string; many?: boolean; choices: Record<string, string>; note?: string; city?: boolean }
export interface Widget {
  name: string
  designs: Record<string, Design>
  /** Liga os dados e chama `changed` quando há algo novo para mostrar. */
  start(changed: () => void): void
  configure?(options: Options, common?: Config): void
  /** `preview` pede um exemplo quando ainda não há dados. */
  render(design: string, preview?: boolean): string
  /** Roda depois de cada desenho, para conteúdo que muda sem refazer a tela. */
  after?(card: HTMLElement): void
  /** Falso quando o próprio widget já mostra o botão de ajustes. */
  tools?: false
  fields?(design: string): Field[]
  value?(options: Options, key: string): string | string[]
  /** Texto curto que diferencia dois widgets do mesmo tipo. */
  summary?(design: string, options: Options): string
}

/** Tipos disponíveis. Um widget novo é um arquivo nesta pasta e uma linha aqui. */
export const kinds: Record<string, Widget> = { relogio, weather, ask, claude, crypto }

export const designOf = (widget: Widget, design: string) => design in widget.designs ? design : Object.keys(widget.designs)[0]
