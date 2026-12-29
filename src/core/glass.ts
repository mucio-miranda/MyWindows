import { lightOf, toneOf, type Light } from './tone'
import type { Backdrop } from './wallpaper'

/** Quem decide se o vidro é claro ou escuro, e o ponto do controle do iOS 27:
 *  0 é o mais transparente, .5 o padrão da Apple, 1 o mais tingido. */
export interface Material { name: string; mode: 'auto' | 'dark' | 'light'; level: number; depth?: number; /** Força da sombra, 1 se não vier. */ shadow?: number }

/** Valores do kit iOS 27: o material Clear numa ponta e o Regular no meio do controle. */
const KIT = { frost: [6, 16], light: [.4, .25], shadow: { clear: .02, light: .25, dark: .45 }, depth: 30, refraction: .7 }
const between = ([a, b]: number[], level: number) => a + (b - a) * Math.min(1, level * 2)

/** Desvio do desfoque em pontos. O número do Figma equivale a 2,3 desvios, medido no próprio kit. */
export const frostOf = (level: number) => Math.round(between(KIT.frost, level) * 2) / 2 * .435

const VERTEX = `attribute vec2 p; void main(){ gl_Position = vec4(p, 0., 1.); }`

const FRAGMENT = `precision highp float;
uniform sampler2D wall;
uniform vec2 canvas, origin, screen;   // px físicos
uniform float scale, margin, radius, level, side, veil;   // side: 0 vidro escuro, 1 claro
uniform float depth, refraction, light, shadow;

float R, N;
/** Canto contínuo da Apple: começa a curvar 60% antes e passa pelo mesmo ponto na diagonal. */
float box(vec2 p, vec2 h){
  vec2 q = abs(p) - h + R, a = max(q, 0.);
  float m = max(a.x, a.y);
  float l = m > 0. ? m * pow(pow(a.x / m, N) + pow(a.y / m, N), 1. / N) : 0.;
  return l + min(max(q.x, q.y), 0.) - R;
}
float luma(vec3 c){ return dot(c, vec3(.3, .59, .11)); }
vec3 setLuma(vec3 c, float l){
  c += l - luma(c);
  float n = min(min(c.r, c.g), c.b), x = max(max(c.r, c.g), c.b);
  if (n < 0.) c = l + (c - l) * l / (l - n);
  if (x > 1.) c = l + (c - l) * (1. - l) / (x - l);
  return c;
}
/** Quanto de uma sombra gaussiana ainda chega a uma distância da borda. */
float fall(float d, float s){ return 1. / (1. + exp(1.7 * d / s)); }

vec3 behind(vec2 at){ return texture2D(wall, clamp((origin + at * scale) / screen, 0., 1.)).rgb; }
/** Vidro escuro do kit: guarda a cor do fundo e fixa a luz lá embaixo. */
vec3 shade(vec3 c){
  c = mix(c, setLuma(c, .102), .7);
  c = mix(c, setLuma(c, .102), .9);
  return max(c, vec3(.102));
}

void main(){
  vec2 size = canvas / scale, px = vec2(gl_FragCoord.x, canvas.y - gl_FragCoord.y) / scale;
  vec2 h = size * .5 - margin, p = px - size * .5;
  float k = clamp(min(h.x, h.y) / radius, 1., 1.6);
  R = radius * k; N = .6931 / -log(1. - .2929 / k);
  float d = box(p, h), e = .5 / scale;
  vec2 n = vec2(box(p + vec2(.25, 0.), h) - box(p - vec2(.25, 0.), h), box(p + vec2(0., .25), h) - box(p - vec2(0., .25), h)) * 2.;
  float steep = max(length(n), .001);
  d /= max(steep, .7); n /= steep;

  float inside = 1. - smoothstep(-e, e, d);
  // Lente ajustada pixel a pixel ao material do kit: quase nada no meio, forte junto da borda.
  float t = clamp(1. + d / depth, 0., 1.);
  float bend = pow(1. - sqrt(max(1. - t * t, 0.)), 1.39) * depth * refraction * 1.9;
  bend = min(bend, depth * .75);
  vec2 from = px - n * bend;
  vec3 c = behind(from);

  vec3 clear = min(c + .0627, 1.);
  clear = mix(clear, setLuma(clear, 1.), .04);
  clear = veil < 0. ? clear * (1. + veil) : mix(clear, vec3(1.), veil);
  vec3 pale = mix(c, vec3(1.), .7); pale = mix(pale, min(pale, vec3(.749)), .1);
  // No kit o escuro é tingido antes de desfocar; a média de oito vizinhos dá o mesmo resultado liso.
  vec3 deep = shade(c);
  if (side < 1. && level > 0.) for (int i = 0; i < 8; i++) {
    float turn = float(i) * .7854;
    deep += shade(behind(from + vec2(cos(turn), sin(turn)) * (mod(float(i), 2.) < .5 ? 5. : 9.)));
    if (i == 7) deep /= 9.;
  }
  float body = min(level * 2., 1.), tint = max(level * 2. - 1., 0.);
  c = mix(clear, mix(deep, pale, side), body);
  c = mix(c, mix(vec3(.125), vec3(.955), side), tint * .8);

  // A borda reflete o que está em volta: sem luz no fundo, quase não brilha; ao mover, muda.
  vec3 around = (behind(px + n * 12.) + behind(px + n * 34.) + behind(px + n * 72.)) / 3.;
  float aim = .4 + .6 * pow(abs(dot(n, vec2(.45, .89))), 2.), glow = mix(mix(.157, .102, body), .157, side);
  c *= 1. - .13 * (1. - body) * fall(p.y + h.y, 14.);
  c += around * aim * glow * 1.4 * fall(-d, 5.);
  // Fio de luz com a largura de pelo menos um pixel e meio, para não virar degrau em tela comum.
  float w = .6 + e;
  c += (around + .06) * aim * light * exp(-d * d / (w * w));

  // Por fora, um contorno que só escurece o fundo, e a sombra projetada.
  float line = exp(-d * d / (w * w)) * mix(.22, mix(.3, .16, side), body);
  float drop = shadow * .8 * (1. - smoothstep(-6., margin - 4., box(p - vec2(0., 4.), h)));
  // Grão menor que um tom: desfaz as faixas dos degradês sem aparecer.
  float grain = fract(52.9829 * fract(dot(gl_FragCoord.xy, vec2(.06711, .00584)))) - .5;
  float alpha = inside + (1. - inside) * max(line, drop);
  gl_FragColor = vec4(clamp(c + grain / 255., 0., 1.) * inside, alpha);
}`

export class Glass {
  private gl: WebGLRenderingContext
  private at: (name: string) => WebGLUniformLocation | null
  private textures = new Map<Backdrop, WebGLTexture>()
  private backdrops: Backdrop[] = []
  private lights = new Map<Backdrop, Light>()
  /** Véu na tela agora: negativo escurece, positivo clareia. */
  private veil = 0
  private dark = false
  /** Lado claro ou escuro na tela agora, entre 0 e 1. */
  private side = 0
  private last?: Parameters<Glass['draw']>
  private easing = 0

  /** `onTone` recebe `dark` quando o texto deve escurecer, como no Liquid Glass sobre fundo claro. */
  constructor(private canvas: HTMLCanvasElement, private onTone: (tone: 'dark' | 'white') => void) {
    const gl = this.gl = canvas.getContext('webgl', { premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' })!
    const program = gl.createProgram()!
    for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
      const shader = gl.createShader(type)!
      gl.shaderSource(shader, source)
      gl.compileShader(shader)
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader) ?? 'shader')
      gl.attachShader(program, shader)
    }
    gl.linkProgram(program)
    gl.useProgram(program)
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW)
    gl.enableVertexAttribArray(0)
    gl.bindAttribLocation(program, 0, 'p')
    gl.vertexAttribPointer(gl.getAttribLocation(program, 'p'), 2, gl.FLOAT, false, 0, 0)
    this.at = name => gl.getUniformLocation(program, name)
  }

  setBackdrops(backdrops: Backdrop[]) {
    const { gl } = this
    this.textures.forEach(t => gl.deleteTexture(t))
    this.textures.clear()
    this.lights.clear()
    this.backdrops = backdrops
    for (const b of backdrops) {
      const texture = gl.createTexture()!
      gl.bindTexture(gl.TEXTURE_2D, texture)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, b.image)
      for (const [key, value] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]])
        gl.texParameteri(gl.TEXTURE_2D, key, value)
      this.textures.set(b, texture)
    }
  }

  /** Mede o fundo sob a janela e leva o véu até o ponto certo em alguns quadros. */
  private adapt(m: Material, b: Backdrop, x: number, y: number, w: number, h: number) {
    let light = this.lights.get(b)
    if (!light) this.lights.set(b, light = lightOf(b))
    const { dark, veil } = toneOf(light, x - b.x, y - b.y, w, h, this.dark, m.mode === 'auto' ? undefined : m.mode === 'light'), goal = dark ? veil : -veil
    const first = !this.last
    if (first || dark !== this.dark) this.onTone(dark ? 'dark' : 'white')
    this.dark = dark
    this.veil = first || Math.abs(goal - this.veil) < .01 ? goal : this.veil + (goal - this.veil) * .25
    const end = dark ? 1 : 0
    this.side = first || Math.abs(end - this.side) < .02 ? end : this.side + (end - this.side) * .25
    if ((this.veil !== goal || this.side !== end) && !this.easing) this.easing = requestAnimationFrame(() => { this.easing = 0; if (this.last) this.draw(...this.last) })
  }

  /** Só desenha quando algo muda; parado, o vidro não gasta GPU. */
  draw(m: Material, window: { x: number; y: number }, radius: number, margin: number, size = [innerWidth, innerHeight]) {
    const { gl, canvas } = this, scale = devicePixelRatio
    const w = Math.round(size[0] * scale), h = Math.round(size[1] * scale)
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h }
    const cx = window.x + w / 2, cy = window.y + h / 2
    const b = this.backdrops.find(b => cx >= b.x && cx < b.x + b.width && cy >= b.y && cy < b.y + b.height) ?? this.backdrops[0]
    if (!b) return
    const pad = margin * scale
    this.adapt(m, b, window.x + pad, window.y + pad, w - pad * 2, h - pad * 2)
    this.last = [m, window, radius, margin, size]
    gl.viewport(0, 0, w, h)
    gl.bindTexture(gl.TEXTURE_2D, this.textures.get(b)!)
    gl.uniform2f(this.at('canvas'), w, h)
    gl.uniform2f(this.at('origin'), window.x - b.x, window.y - b.y)
    gl.uniform2f(this.at('screen'), b.width, b.height)
    const body = Math.min(1, m.level * 2), { clear, light, dark } = KIT.shadow
    const values = {
      scale, margin, radius, level: m.level, side: this.side, veil: this.veil, depth: m.depth ?? KIT.depth, refraction: KIT.refraction,
      light: between(KIT.light, m.level), shadow: (clear + ((this.dark ? light : dark) - clear) * body) * (m.shadow ?? 1),
    }
    for (const key in values) gl.uniform1f(this.at(key), values[key as keyof typeof values])
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }
}
