import { Grilla, letraCol } from "./grilla.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let libro = null; // { id, nombre, hojas }
let hoja = -1;
let vistas = []; // scroll, selección y anchos de cada hoja ya visitada
let espera = 0;

const pedir = (comando, args = {}) => invoke(comando, { id: libro.id, hoja, ...args });

const grilla = new Grilla({
  scroll: $("scroll"),
  relleno: $("relleno"),
  lienzo: $("lienzo"),
  pedirBloque: (zona) => pedir("bloque", { zona }),
  alSeleccionar: mostrarSeleccion,
  alZoom: (z) => ($("zoom").textContent = `${Math.round(z * 100)}%`),
});

function avisar(texto) {
  $("aviso-texto").textContent = texto;
  $("aviso").hidden = !texto;
}

// --- Abrir ---

const elegir = () => invoke("elegir_archivo");

function alAbrir(nuevo) {
  document.body.classList.remove("abriendo");
  avisar("");
  libro = nuevo;
  hoja = -1;
  vistas = [];
  $("nombre").textContent = nuevo.nombre;
  $("inicio").hidden = true;
  $("libro").hidden = false;
  $("buscador").hidden = false;
  $("hojas").replaceChildren(...nuevo.hojas.map((nombre, i) => {
    const b = document.createElement("button");
    b.textContent = b.title = nombre;
    b.role = "tab";
    b.onclick = () => verHoja(i);
    return b;
  }));
  verHoja(0);
}

async function verHoja(i) {
  if (i === hoja || i < 0 || i >= libro.hojas.length) return;
  const { id } = libro;
  const vigente = () => libro.id === id && hoja === i;
  if (hoja >= 0 && grilla.info) vistas[hoja] = { ...grilla.guardarVista(), info: grilla.info };
  hoja = i;
  // Hasta que llegue la hoja nueva no se dibuja ni se pide nada de la anterior.
  grilla.info = null;
  [...$("hojas").children].forEach((b, n) => b.setAttribute("aria-selected", n === i));
  $("hojas").children[i].scrollIntoView({ block: "nearest", inline: "nearest" });
  document.body.classList.add("abriendo");
  try {
    const info = vistas[i]?.info ?? await pedir("info_hoja");
    if (!vigente()) return;
    grilla.mostrar(info, vistas[i]);
    $("scroll").focus();
  } catch (e) {
    if (!vigente()) return;
    grilla.mostrar({ filas: 0, cols: 0, anchos: [], uniones: [] });
    avisar(String(e));
  } finally {
    if (vigente()) document.body.classList.remove("abriendo");
  }
}

// --- Selección ---

function mostrarSeleccion(zona, activa) {
  const [r0, c0, r1, c1] = zona;
  const desde = `${letraCol(c0)}${r0 + 1}`;
  const varias = r0 !== r1 || c0 !== c1;
  $("posicion").textContent = varias ? `${desde}:${letraCol(c1)}${r1 + 1}` : desde;
  clearTimeout(espera);
  espera = setTimeout(async () => {
    const turno = espera;
    const [texto, res] = await Promise.all([
      pedir("detalle", activa),
      varias ? pedir("resumen", { zona }) : null,
    ]).catch(() => ["", null]);
    if (turno !== espera) return;
    $("contenido").value = texto;
    const datos = [];
    if (res?.cuenta) datos.push(`Cuenta: ${res.cuenta.toLocaleString("es-AR")}`);
    if (res?.numeros) datos.push(`Promedio: ${res.promedio}`, `Suma: ${res.suma}`);
    $("resumen").replaceChildren(...datos.map((d) => {
      const s = document.createElement("span");
      s.textContent = d;
      return s;
    }));
  }, 40);
}

async function copiar() {
  try {
    await navigator.clipboard.writeText(await pedir("copiar", { zona: grilla.zona }));
  } catch (e) {
    avisar(`No se pudo copiar: ${e.message ?? e}`);
  }
}

// --- Buscar ---

async function buscar(atras) {
  const campo = $("texto-buscar");
  const texto = campo.value;
  if (!texto || !grilla.info) return;
  const { id } = libro, en = hoja;
  const { r, c } = grilla.ancla;
  try {
    const pos = await pedir("buscar", { texto, desde: [r, c], atras });
    if (libro.id !== id || hoja !== en) return;
    campo.classList.toggle("sin-resultados", !pos);
    campo.title = pos ? "Ctrl+F" : "Sin resultados en esta hoja";
    if (pos) grilla.ir(...pos);
  } catch (e) {
    avisar(String(e));
  }
}

// --- Eventos ---

$("abrir").onclick = $("abrir-inicio").onclick = elegir;
$("aviso-cerrar").onclick = () => avisar("");
$("acercar").onclick = () => grilla.fijarZoom(grilla.zoom + 0.1);
$("alejar").onclick = () => grilla.fijarZoom(grilla.zoom - 0.1);
$("zoom").onclick = () => grilla.fijarZoom(1);
$("anterior").onclick = () => buscar(true);
$("buscador").onsubmit = (e) => { e.preventDefault(); buscar(false); };
$("texto-buscar").oninput = (e) => e.target.classList.remove("sin-resultados");
$("texto-buscar").onkeydown = (e) => {
  if (e.key === "Escape") $("scroll").focus();
  if (e.key === "Enter" && e.shiftKey) { e.preventDefault(); buscar(true); }
};

window.addEventListener("keydown", (e) => {
  // Recargar la página perdería el libro abierto.
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) return e.preventDefault();
  if (!e.ctrlKey || e.altKey) return;
  const enCampo = e.target instanceof HTMLInputElement;
  const acciones = {
    o: elegir,
    f: () => libro && ($("texto-buscar").focus(), $("texto-buscar").select()),
    c: enCampo || !grilla.info ? null : copiar,
    "+": () => grilla.fijarZoom(grilla.zoom + 0.1),
    "=": () => grilla.fijarZoom(grilla.zoom + 0.1),
    "-": () => grilla.fijarZoom(grilla.zoom - 0.1),
    0: () => grilla.fijarZoom(1),
    pagedown: () => libro && verHoja(hoja + 1),
    pageup: () => libro && verHoja(hoja - 1),
  };
  const accion = acciones[e.key.toLowerCase()];
  if (!accion) return;
  e.preventDefault();
  accion();
});
window.addEventListener("contextmenu", (e) => {
  if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
});

await listen("abriendo", () => document.body.classList.add("abriendo"));
await listen("abierto", (e) => alAbrir(e.payload));
await listen("fallo", (e) => {
  document.body.classList.remove("abriendo");
  avisar(e.payload);
});
invoke("lista");
