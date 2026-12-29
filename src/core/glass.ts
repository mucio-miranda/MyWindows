import type { Backdrop } from './wallpaper'

/** Parâmetros do Liquid Glass, com os nomes e valores do kit iOS 27 da Apple. */
export interface Material {
  name: string
  mode: 0 | 1 | 2 | 3 // transparente, escuro, claro, fumê
  frost: number
  refraction: number
  depth: number
  dispersion: number
  splay: number
  light: number
  edge: number
  shadow: number
}

const VERTEX = `attribute vec2 p; void main(){ gl_Position = vec4(p, 0., 1.); }`

const FRAGMENT = `precision highp float;
uniform sampler2D wall;
uniform vec2 canvas, origin, screen;   // px físicos
uniform float scale, margin, radius, mode;
uniform float refraction, depth, dispersion, splay, light, edge, shadow;

float box(vec2 p, vec2 half_, float r){ vec2 q = abs(p) - half_ + r; return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - r; }
float luma(vec3 c){ return dot(c, vec3(.3, .59, .11)); }
vec3 setLuma(vec3 c, float l){
  c += l - luma(c);
  float n = min(min(c.r, c.g), c.b), x = max(max(c.r, c.g), c.b);
  if (n < 0.) c = l + (c - l) * l / (l - n);
  if (x > 1.) c = l + (c - l) * (1. - l) / (x - l);
  return c;
}
vec3 wallAt(vec2 px){ return texture2D(wall, clamp((origin + px * scale) / screen, 0., 1.)).rgb; }

void main(){
  vec2 size = canvas / scale;
  vec2 px = vec2(gl_FragCoord.x, canvas.y - gl_FragCoord.y) / scale;
  vec2 half_ = size * .5 - margin, p = px - size * .5;
  float d = box(p, half_, radius), e = .5 / scale;
  vec2 n = normalize(vec2(
    box(p + vec2(.5, 0.), half_, radius) - box(p - vec2(.5, 0.), half_, radius),
    box(p + vec2(0., .5), half_, radius) - box(p - vec2(0., .5), half_, radius)) + 1e-5);

  float inside = 1. - smoothstep(-e, e, d);
  // Perfil de lente: quase plano no meio, inclinando até a borda.
  float t = clamp(1. + d / depth, 0., 1.);
  float bend = 1. - sqrt(max(1. - t * t, 0.));
  vec2 shift = -n * bend * depth * refraction * 1.6 - p * splay * .12;
  vec2 split = n * bend * depth * dispersion * .5;
  vec3 c = vec3(wallAt(px + shift - split).r, wallAt(px + shift).g, wallAt(px + shift + split).b);

  if (mode < .5) { c = min(c + .0627, 1.); c = mix(c, setLuma(c, 1.), .04); }
  else if (mode < 1.5) { c = mix(c, setLuma(c, .102), .7); c = mix(c, setLuma(c, .102), .55); c = max(c, vec3(.102)); }
  // Fumê: comprime a luz em vez de achatar, então cor e formas do fundo continuam visíveis.
  else if (mode > 2.5) { c = setLuma(c, .08 + .26 * luma(c)); }
  else { c = mix(c, vec3(1.), .7); c = mix(c, min(c, vec3(.749)), .1); }

  // Brilho interno no topo e na base, depois o fio de luz na borda.
  float band = smoothstep(half_.y - 12., half_.y, abs(p.y)) * step(d, 0.);
  c += edge * band * .7;
  float rim = smoothstep(-1.6, -.5, d);
  c += rim * light * (.25 + 1.1 * pow(abs(n.y), 1.5)) * (n.y < 0. ? 1. : .65);

  float drop = shadow * (1. - smoothstep(-6., margin, box(p - vec2(0., 4.), half_, radius)));
  float alpha = inside + (1. - inside) * drop;
  gl_FragColor = vec4(clamp(c, 0., 1.) * inside, alpha);
}`

export class Glass {
  private gl: WebGLRenderingContext
  private at: (name: string) => WebGLUniformLocation | null
  private textures = new Map<Backdrop, WebGLTexture>()
  private backdrops: Backdrop[] = []

  constructor(private canvas: HTMLCanvasElement) {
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

  /** Só desenha quando algo muda; parado, o vidro não gasta GPU. */
  draw(m: Material, window: { x: number; y: number }, radius: number, margin: number) {
    const { gl, canvas } = this, scale = devicePixelRatio
    const w = Math.round(innerWidth * scale), h = Math.round(innerHeight * scale)
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h }
    const cx = window.x + w / 2, cy = window.y + h / 2
    const b = this.backdrops.find(b => cx >= b.x && cx < b.x + b.width && cy >= b.y && cy < b.y + b.height) ?? this.backdrops[0]
    if (!b) return
    gl.viewport(0, 0, w, h)
    gl.bindTexture(gl.TEXTURE_2D, this.textures.get(b)!)
    gl.uniform2f(this.at('canvas'), w, h)
    gl.uniform2f(this.at('origin'), window.x - b.x, window.y - b.y)
    gl.uniform2f(this.at('screen'), b.width, b.height)
    const values = { scale, margin, radius, ...m }
    for (const key of ['scale', 'margin', 'radius', 'mode', 'refraction', 'depth', 'dispersion', 'splay', 'light', 'edge', 'shadow'] as const)
      gl.uniform1f(this.at(key), values[key])
    gl.drawArrays(gl.TRIANGLES, 0, 3)
  }
}
