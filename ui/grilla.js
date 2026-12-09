// Grilla dibujada en canvas. Solo pide y dibuja los bloques de celdas visibles,
// así una hoja de un millón de filas pesa lo mismo que una de cien.

const ALTO = 22;
const CAB_ALTO = 24;
const BLOQUE_F = 64;
const BLOQUE_C = 32;
const MAX_BLOQUES = 400;
const MAX_FILAS = 1048576;
const MAX_COLS = 16384;
// Chromium no admite elementos mucho más altos; a partir de acá se escala el scroll.
const MAX_RELLENO = 15e6;
// Columnas hacia la izquierda que se miran por si su texto desborda a la vista.
const DESBORDE = 8;
const FUENTE = '"Segoe UI", sans-serif';

const limitar = (v, min, max) => Math.max(min, Math.min(max, v));
const clave = (r, c) => r * MAX_COLS + c;

export function letraCol(c) {
  let s = "";
  for (c += 1; c > 0; c = Math.floor((c - 1) / 26)) s = String.fromCharCode(65 + ((c - 1) % 26)) + s;
  return s;
}

export class Grilla {
  /** pedirBloque(zona) -> Promise<celdas>; alSeleccionar(zona, activa); alZoom(z) */
  constructor({ scroll, relleno, lienzo, pedirBloque, alSeleccionar, alZoom }) {
    Object.assign(this, { scroll, relleno, lienzo, pedirBloque, alSeleccionar, alZoom });
    this.ctx = lienzo.getContext("2d");
    this.zoom = 1;
    this.info = null;
    scroll.addEventListener("scroll", () => this.redibujar());
    scroll.addEventListener("pointerdown", (e) => this.#apretar(e));
    scroll.addEventListener("pointermove", (e) => this.#mover(e));
    scroll.addEventListener("pointerup", () => (this.arrastre = null));
    scroll.addEventListener("pointercancel", () => (this.arrastre = null));
    scroll.addEventListener("keydown", (e) => this.#tecla(e));
    scroll.addEventListener("wheel", (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      this.fijarZoom(this.zoom + (e.deltaY < 0 ? 0.1 : -0.1));
    }, { passive: false });
    new ResizeObserver(() => this.#medir()).observe(scroll);
  }

  /** Muestra una hoja. `previa` es lo que devolvió guardarVista() para ella. */
  mostrar(info, previa) {
    this.info = info;
    this.bloques = new Map();
    this.filas = Math.min(MAX_FILAS, Math.max(100, info.filas + 50));
    this.cols = Math.min(MAX_COLS, Math.max(26, info.cols + 5));
    this.anchos = previa?.anchos ?? Array.from({ length: this.cols }, (_, c) =>
      info.anchos[c] ? limitar(Math.round(info.anchos[c] * 7.4 + 16), 64, 420) : 80);
    this.cabAncho = 20 + String(this.filas).length * 8;
    this.ancla = previa?.ancla ?? { r: 0, c: 0 };
    this.punta = previa?.punta ?? { r: 0, c: 0 };
    this.#acumular();
    this.#medir();
    this.scroll.scrollTop = previa?.top ?? 0;
    this.scroll.scrollLeft = previa?.left ?? 0;
    this.#avisar();
  }

  guardarVista() {
    const { anchos, ancla, punta, scroll } = this;
    return { anchos, ancla, punta, top: scroll.scrollTop, left: scroll.scrollLeft };
  }

  get zona() {
    const { ancla: a, punta: p } = this;
    return [Math.min(a.r, p.r), Math.min(a.c, p.c), Math.max(a.r, p.r), Math.max(a.c, p.c)];
  }

  ir(r, c) {
    this.ancla = this.punta = this.#origen(r, c);
    this.#asegurarVisible(this.punta);
    this.#avisar();
  }

  fijarZoom(z) {
    if (!this.info) return;
    const fila = this.#y0() / ALTO;
    const x = this.scroll.scrollLeft / this.zoom;
    this.zoom = limitar(Math.round(z * 10) / 10, 0.5, 2.5);
    this.#medir();
    this.scroll.scrollLeft = x * this.zoom;
    this.scroll.scrollTop = (fila * ALTO * this.zoom) / this.escalaY;
    this.alZoom(this.zoom);
  }

  redibujar() {
    if (this.cuadro) return;
    this.cuadro = requestAnimationFrame(() => {
      this.cuadro = 0;
      if (this.info) this.#dibujar();
    });
  }

  // --- Medidas (en píxeles lógicos, antes del zoom) ---

  #acumular() {
    this.xs = [0];
    for (const a of this.anchos) this.xs.push(this.xs.at(-1) + a);
  }

  #medir() {
    if (!this.info) return;
    const ancho = (this.cabAncho + this.xs.at(-1)) * this.zoom;
    const alto = (CAB_ALTO + this.filas * ALTO) * this.zoom;
    const relleno = Math.min(alto, MAX_RELLENO);
    this.relleno.style.width = `${ancho}px`;
    this.relleno.style.height = `${relleno}px`;
    const { clientWidth: w, clientHeight: h } = this.scroll;
    this.escalaY = relleno < alto ? (alto - h) / (relleno - h) : 1;
    const dpr = window.devicePixelRatio || 1;
    this.lienzo.width = Math.round(w * dpr);
    this.lienzo.height = Math.round(h * dpr);
    this.lienzo.style.width = `${w}px`;
    this.lienzo.style.height = `${h}px`;
    this.vistaW = w / this.zoom;
    this.vistaH = h / this.zoom;
    this.redibujar();
  }

  #x0() { return this.scroll.scrollLeft / this.zoom; }
  #y0() { return (this.scroll.scrollTop * this.escalaY) / this.zoom; }

  #colEn(x) {
    let a = 0, b = this.cols - 1;
    while (a < b) {
      const m = (a + b + 1) >> 1;
      if (this.xs[m] <= x) a = m; else b = m - 1;
    }
    return a;
  }
  #filaEn(y) { return limitar(Math.floor(y / ALTO), 0, this.filas - 1); }

  #asegurarVisible({ r, c }) {
    const y0 = this.#y0(), x0 = this.#x0();
    const altoUtil = this.vistaH - CAB_ALTO, anchoUtil = this.vistaW - this.cabAncho;
    const y = r * ALTO, x = this.xs[c], w = this.anchos[c];
    let ny = y0, nx = x0;
    if (y + ALTO > y0 + altoUtil) ny = y + ALTO - altoUtil;
    if (y < ny) ny = y;
    if (x + w > x0 + anchoUtil) nx = x + w - anchoUtil;
    if (x < nx) nx = x;
    if (ny !== y0) this.scroll.scrollTop = (ny * this.zoom) / this.escalaY;
    if (nx !== x0) this.scroll.scrollLeft = nx * this.zoom;
  }

  // --- Datos ---

  #celda(r, c) {
    const bf = Math.floor(r / BLOQUE_F), bc = Math.floor(c / BLOQUE_C), k = `${bf},${bc}`;
    const b = this.bloques.get(k);
    if (b) return b.get(clave(r, c));
    if (r >= this.info.filas + BLOQUE_F || c >= this.info.cols + BLOQUE_C) return undefined;

    const bloques = this.bloques, celdas = new Map();
    if (bloques.size >= MAX_BLOQUES) bloques.delete(bloques.keys().next().value);
    bloques.set(k, celdas);
    const f0 = bf * BLOQUE_F, c0 = bc * BLOQUE_C;
    this.pedirBloque([f0, c0, f0 + BLOQUE_F - 1, c0 + BLOQUE_C - 1]).then((lista) => {
      for (const x of lista) celdas.set(clave(x.r, x.c), x);
      // Si mientras tanto se cambió de hoja, este bloque ya no se muestra.
      if (bloques === this.bloques) this.redibujar();
    }, () => bloques.delete(k));
    return undefined;
  }

  #unionDe(r, c) {
    return this.info.uniones.find((u) => r >= u[0] && r <= u[2] && c >= u[1] && c <= u[3]);
  }
  #origen(r, c) {
    const u = this.#unionDe(r, c);
    return u ? { r: u[0], c: u[1] } : { r, c };
  }

  // --- Dibujo ---

  #dibujar() {
    const { ctx, xs, anchos, cabAncho } = this;
    const dpr = window.devicePixelRatio || 1;
    const e = dpr * this.zoom;
    const x0 = this.#x0(), y0 = this.#y0();
    const f0 = this.#filaEn(y0), f1 = this.#filaEn(y0 + this.vistaH - CAB_ALTO);
    const c0 = this.#colEn(x0), c1 = this.#colEn(x0 + this.vistaW - cabAncho);
    // Se alinea a píxeles físicos para que las líneas salgan nítidas.
    const px = (v) => Math.round(v * e) / e;
    const X = (c) => px(cabAncho + xs[c] - x0);
    const Y = (r) => px(CAB_ALTO + r * ALTO - y0);
    const fino = 1 / e;

    ctx.setTransform(e, 0, 0, e, 0, 0);
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, this.vistaW + 1, this.vistaH + 1);
    ctx.textBaseline = "middle";

    ctx.save();
    ctx.beginPath();
    ctx.rect(cabAncho, CAB_ALTO, this.vistaW, this.vistaH);
    ctx.clip();

    ctx.fillStyle = "#e1e6e5";
    for (let r = f0; r <= f1; r++) ctx.fillRect(cabAncho, Y(r + 1) - fino, X(c1 + 1) - cabAncho, fino);
    for (let c = c0; c <= c1; c++) ctx.fillRect(X(c + 1) - fino, CAB_ALTO, fino, Y(f1 + 1) - CAB_ALTO);

    const uniones = this.info.uniones.filter((u) => u[0] <= f1 && u[2] >= f0 && u[1] <= c1 && u[3] >= c0);
    const tapadas = new Set();
    for (const u of uniones)
      for (let r = Math.max(u[0], f0); r <= Math.min(u[2], f1); r++)
        for (let c = Math.max(u[1], c0 - DESBORDE); c <= Math.min(u[3], c1); c++) tapadas.add(clave(r, c));

    for (let r = f0; r <= f1; r++)
      for (let c = c0; c <= c1; c++) {
        const bg = !tapadas.has(clave(r, c)) && this.#celda(r, c)?.bg;
        if (!bg) continue;
        ctx.fillStyle = bg;
        ctx.fillRect(X(c), Y(r), X(c + 1) - X(c), Y(r + 1) - Y(r));
      }

    for (let r = f0; r <= f1; r++)
      for (let c = Math.max(0, c0 - DESBORDE); c <= c1; c++) {
        const x = this.#celda(r, c);
        if (x?.t && !tapadas.has(clave(r, c))) this.#texto(x, X, Y(r), c, c, r, tapadas, fino);
      }

    for (const u of uniones) {
      const x = this.#celda(u[0], u[1]);
      ctx.fillStyle = x?.bg ?? "#fff";
      ctx.fillRect(X(u[1]), Y(u[0]), X(u[3] + 1) - X(u[1]) - fino, Y(u[2] + 1) - Y(u[0]) - fino);
      if (x?.t) this.#texto(x, X, (Y(u[0]) + Y(u[2] + 1) - ALTO) / 2, u[1], u[3], u[0], null, fino);
    }

    ctx.fillStyle = "#3c4644";
    for (let r = f0; r <= f1; r++)
      for (let c = c0; c <= c1; c++) {
        const bd = this.#celda(r, c)?.bd;
        if (!bd) continue;
        const x = X(c) - fino, y = Y(r) - fino, w = X(c + 1) - X(c), h = Y(r + 1) - Y(r);
        if (bd & 1) ctx.fillRect(x, y, fino, h + fino);
        if (bd & 2) ctx.fillRect(x, y, w + fino, fino);
        if (bd & 4) ctx.fillRect(x + w, y, fino, h + fino);
        if (bd & 8) ctx.fillRect(x, y + h, w + fino, fino);
      }

    this.#seleccion(X, Y);
    ctx.restore();
    this.#cabeceras(X, Y, f0, f1, c0, c1, fino);
  }

  #texto(x, X, y, desde, hasta, r, tapadas, fino) {
    const { ctx } = this;
    const margen = 5;
    const izq = X(desde);
    let der = X(hasta + 1);
    ctx.font = `${x.i ? "italic " : ""}${x.b ? "600 " : ""}13px ${FUENTE}`;
    let t = x.t.length > 500 ? x.t.slice(0, 500) : x.t;
    if (/[\r\n]/.test(t)) t = t.replace(/\s*[\r\n]+\s*/g, " ");
    let w = ctx.measureText(t).width;

    if (w + margen * 2 > der - izq) {
      if (x.n) {
        // Un número cortado se lee como otro número: mejor numerales, como Excel.
        t = "#".repeat(Math.max(1, Math.floor((der - izq - margen * 2) / ctx.measureText("#").width)));
        w = ctx.measureText(t).width;
      } else if (tapadas && x.a === "l") {
        // El texto sigue sobre las celdas vacías de la derecha.
        let c = hasta + 1;
        const borde = der;
        while (c < this.cols && izq + w + margen > der && !tapadas.has(clave(r, c))) {
          const vecina = this.#celda(r, c);
          if (vecina?.t || vecina?.bg) break;
          der = X(++c);
        }
        if (der > borde) {
          ctx.fillStyle = x.bg ?? "#fff";
          ctx.fillRect(borde - fino, y, fino, ALTO - fino);
          ctx.fillStyle = "#fff";
          ctx.fillRect(borde, y, der - borde - fino, ALTO - fino);
        }
      }
    }

    ctx.save();
    ctx.beginPath();
    ctx.rect(izq, y, der - izq - 1, ALTO);
    ctx.clip();
    const entra = w + margen * 2 <= der - izq;
    let tx = izq + margen;
    if (x.a === "r" && (entra || x.n)) tx = der - margen - w;
    if (x.a === "c" && entra) tx = (izq + der - w) / 2;
    ctx.fillStyle = x.fg ?? "#1d2624";
    ctx.fillText(t, tx, y + ALTO / 2);
    if (x.u) ctx.fillRect(tx, y + ALTO / 2 + 7, w, 1);
    ctx.restore();
  }

  #seleccion(X, Y) {
    const { ctx } = this;
    const z = this.zona;
    const una = z[0] === z[2] && z[1] === z[3];
    const [r0, cc0, r1, cc1] = (una && this.#unionDe(z[0], z[1])) || z;
    const x = X(cc0), y = Y(r0), w = X(cc1 + 1) - x, h = Y(r1 + 1) - y;
    if (!una) {
      ctx.fillStyle = "rgba(31, 111, 92, 0.12)";
      ctx.fillRect(x, y, w, h);
    }
    ctx.strokeStyle = "#1f6f5c";
    ctx.lineWidth = 2;
    ctx.strokeRect(x, y, w - 1, h - 1);
  }

  #cabeceras(X, Y, f0, f1, c0, c1, fino) {
    const { ctx, cabAncho, vistaW, vistaH } = this;
    const z = this.zona;
    ctx.font = `12px ${FUENTE}`;
    ctx.textAlign = "center";
    const casilla = (texto, activa, x, y, w, h) => {
      ctx.fillStyle = activa ? "#cfe3dc" : "#f4f7f6";
      ctx.fillRect(x, y, w, h);
      ctx.fillStyle = "#d5dddb";
      ctx.fillRect(x + w - fino, y, fino, h);
      ctx.fillRect(x, y + h - fino, w, fino);
      ctx.fillStyle = activa ? "#17574a" : "#5a6865";
      ctx.fillText(texto, x + w / 2, y + h / 2);
    };

    ctx.save();
    ctx.beginPath();
    ctx.rect(cabAncho, 0, vistaW, CAB_ALTO);
    ctx.clip();
    for (let c = c0; c <= c1; c++) casilla(letraCol(c), c >= z[1] && c <= z[3], X(c), 0, X(c + 1) - X(c), CAB_ALTO);
    ctx.restore();

    ctx.save();
    ctx.beginPath();
    ctx.rect(0, CAB_ALTO, cabAncho, vistaH);
    ctx.clip();
    for (let r = f0; r <= f1; r++) casilla(r + 1, r >= z[0] && r <= z[2], 0, Y(r), cabAncho, Y(r + 1) - Y(r));
    ctx.restore();

    casilla("", false, 0, 0, cabAncho, CAB_ALTO);
    ctx.textAlign = "left";
  }

  // --- Mouse y teclado ---

  #punto(e) {
    const caja = this.scroll.getBoundingClientRect();
    const x = (e.clientX - caja.left) / this.zoom, y = (e.clientY - caja.top) / this.zoom;
    const gx = x - this.cabAncho + this.#x0();
    return {
      gx,
      enCol: y < CAB_ALTO,
      enFila: x < this.cabAncho,
      fuera: x > this.vistaW || y > this.vistaH,
      r: this.#filaEn(y - CAB_ALTO + this.#y0()),
      c: this.#colEn(gx),
    };
  }

  /** Columna cuyo borde derecho está bajo el mouse, o -1. */
  #bordeEn(p) {
    if (!p.enCol || p.enFila) return -1;
    if (this.xs[p.c + 1] - p.gx < 5) return p.c;
    return p.c > 0 && p.gx - this.xs[p.c] < 5 ? p.c - 1 : -1;
  }

  #apretar(e) {
    if (!this.info || e.button !== 0) return;
    const p = this.#punto(e);
    if (p.fuera) return; // barra de desplazamiento
    this.scroll.setPointerCapture(e.pointerId);
    const borde = this.#bordeEn(p);
    if (borde >= 0) {
      this.arrastre = { tipo: "ancho", c: borde, x: p.gx, w: this.anchos[borde] };
      return;
    }
    const tipo = p.enCol && p.enFila ? "todo" : p.enCol ? "col" : p.enFila ? "fila" : "celda";
    this.arrastre = { tipo };
    if (tipo === "celda") {
      const o = this.#origen(p.r, p.c);
      if (!e.shiftKey) this.ancla = o;
      this.punta = o;
    } else {
      if (!e.shiftKey) this.ancla = { r: tipo === "fila" ? p.r : 0, c: tipo === "col" ? p.c : 0 };
      this.#extender(tipo, p);
    }
    this.#avisar();
  }

  #extender(tipo, p) {
    const ultF = this.filas - 1, ultC = this.cols - 1;
    if (tipo === "col" || tipo === "todo") this.ancla = { r: 0, c: this.ancla.c };
    if (tipo === "fila" || tipo === "todo") this.ancla = { r: this.ancla.r, c: 0 };
    this.punta = {
      celda: { r: p.r, c: p.c },
      col: { r: ultF, c: p.c },
      fila: { r: p.r, c: ultC },
      todo: { r: ultF, c: ultC },
    }[tipo];
  }

  #mover(e) {
    if (!this.info) return;
    const p = this.#punto(e);
    const a = this.arrastre;
    if (!a) {
      this.scroll.style.cursor = this.#bordeEn(p) >= 0 ? "col-resize" : "default";
    } else if (a.tipo === "ancho") {
      this.anchos[a.c] = limitar(a.w + p.gx - a.x, 24, 1200);
      this.#acumular();
      this.#medir();
    } else {
      const antes = this.punta;
      this.#extender(a.tipo, p);
      if (antes.r === this.punta.r && antes.c === this.punta.c) return;
      if (a.tipo === "celda") this.#asegurarVisible(this.punta);
      this.#avisar();
    }
  }

  #tecla(e) {
    if (!this.info || e.altKey) return;
    const pagina = Math.max(1, Math.floor((this.vistaH - CAB_ALTO) / ALTO) - 1);
    const ctrl = e.ctrlKey;
    const ultF = Math.max(0, this.info.filas - 1), ultC = Math.max(0, this.info.cols - 1);
    if (ctrl && e.key.toLowerCase() === "a") {
      e.preventDefault();
      this.ancla = { r: 0, c: 0 };
      this.punta = { r: ultF, c: ultC };
      this.#avisar();
      return;
    }
    if (ctrl && e.key.startsWith("Page")) return; // cambia de hoja
    let { r, c } = this.punta;
    const u = this.#unionDe(r, c) ?? [r, c, r, c];
    let extiende = e.shiftKey;
    switch (e.key) {
      case "ArrowUp": r = ctrl ? 0 : u[0] - 1; break;
      case "ArrowDown": r = ctrl ? ultF : u[2] + 1; break;
      case "ArrowLeft": c = ctrl ? 0 : u[1] - 1; break;
      case "ArrowRight": c = ctrl ? ultC : u[3] + 1; break;
      case "PageUp": r -= pagina; break;
      case "PageDown": r += pagina; break;
      case "Home": c = 0; if (ctrl) r = 0; break;
      case "End": c = ultC; if (ctrl) r = ultF; break;
      case "Enter": r = e.shiftKey ? u[0] - 1 : u[2] + 1; extiende = false; break;
      default: return;
    }
    e.preventDefault();
    const destino = { r: limitar(r, 0, this.filas - 1), c: limitar(c, 0, this.cols - 1) };
    this.punta = extiende ? destino : this.#origen(destino.r, destino.c);
    if (!extiende) this.ancla = this.punta;
    this.#asegurarVisible(this.punta);
    this.#avisar();
  }

  #avisar() {
    this.redibujar();
    this.alSeleccionar(this.zona, this.ancla);
  }
}
