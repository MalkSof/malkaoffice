//! Lectura de libros: abre el archivo, carga cada hoja cuando se la pide y
//! responde consultas por bloques para que la interfaz no reciba todo junto.

use crate::numfmt::{self, Fecha};
use calamine::{
    Data, HorizontalAlignment, Ods, Range, Reader, SheetType, SheetVisible, Sheets, Style,
    StyleRange, Xls, XlsError, Xlsb, Xlsx, XlsxError,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::Path,
    sync::Arc,
};

type Bytes = Cursor<Arc<[u8]>>;
/// Rectángulo de celdas, extremos incluidos: [fila, col, fila final, col final].
pub type Zona = [u32; 4];

pub const EXTENSIONES: &[&str] = &["xlsx", "xlsm", "xlsb", "xls", "ods", "csv", "tsv", "txt"];
/// Tope de celdas que se copian de una vez.
const MAX_COPIA: u64 = 2_000_000;
/// Tope de celdas por bloque pedido desde la interfaz.
const MAX_BLOQUE: u64 = 100_000;
const FILAS_PARA_ANCHO: u32 = 500;

pub struct Book {
    pub nombre: String,
    origen: Origen,
    hojas: Vec<String>,
    cache: HashMap<usize, Hoja>,
}

enum Origen {
    Libro(Box<Sheets<Bytes>>),
    /// El CSV se carga entero al abrir.
    Csv,
}

struct Hoja {
    valores: Range<Data>,
    formulas: Range<String>,
    estilos: StyleRange,
    uniones: Vec<Zona>,
    /// En los CSV los números quedan como texto; esto indica si usan coma decimal.
    csv_coma: Option<bool>,
}

#[derive(Serialize, Clone)]
pub struct InfoHoja {
    filas: u32,
    cols: u32,
    /// Ancho sugerido de cada columna, en caracteres.
    anchos: Vec<u16>,
    uniones: Vec<Zona>,
}

#[derive(Serialize, Default)]
pub struct Celda {
    r: u32,
    c: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    t: String,
    /// Alineación: l, c, r.
    a: char,
    /// Es un número o fecha: si no entra se muestra ####.
    #[serde(skip_serializing_if = "es_falso")]
    n: bool,
    #[serde(skip_serializing_if = "es_falso")]
    b: bool,
    #[serde(skip_serializing_if = "es_falso")]
    i: bool,
    #[serde(skip_serializing_if = "es_falso")]
    u: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    fg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bg: Option<String>,
    /// Bordes visibles: 1 izquierda, 2 arriba, 4 derecha, 8 abajo.
    bd: u8,
}

fn es_falso(b: &bool) -> bool {
    !*b
}

#[derive(Serialize, Default)]
pub struct Resumen {
    cuenta: u64,
    numeros: u64,
    suma: String,
    promedio: String,
}

impl Book {
    pub fn abrir(ruta: &Path) -> Result<Book, String> {
        let nombre =
            ruta.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let ext = ruta.extension().map_or_else(String::new, |e| e.to_string_lossy().to_lowercase());
        if !EXTENSIONES.contains(&ext.as_str()) {
            return Err(format!("MalkaOffice todavía no abre este tipo de archivo: {nombre}"));
        }
        // Se lee entero a memoria para no dejar el archivo tomado.
        let datos = std::fs::read(ruta).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;

        if matches!(ext.as_str(), "csv" | "tsv" | "txt") {
            let hoja = leer_csv(&datos)?;
            return Ok(Book {
                hojas: vec![nombre.clone()],
                nombre,
                origen: Origen::Csv,
                cache: HashMap::from([(0, hoja)]),
            });
        }

        let libro = abrir_libro(datos)?;
        let hojas: Vec<String> = libro
            .sheets_metadata()
            .iter()
            .filter(|s| s.typ == SheetType::WorkSheet && s.visible == SheetVisible::Visible)
            .map(|s| s.name.clone())
            .collect();
        if hojas.is_empty() {
            return Err("El archivo no tiene hojas para mostrar".into());
        }
        Ok(Book { nombre, hojas, origen: Origen::Libro(Box::new(libro)), cache: HashMap::new() })
    }

    pub fn hojas(&self) -> &[String] {
        &self.hojas
    }

    pub fn info(&mut self, n: usize) -> Result<InfoHoja, String> {
        let h = self.hoja(n)?;
        let (filas, cols) = h.tamanio();
        let mut anchos = vec![0u16; cols as usize];
        // Un título combinado sobre varias columnas no debe ensanchar la primera.
        let combinadas: HashSet<(u32, u32)> =
            h.uniones.iter().filter(|u| u[3] > u[1]).map(|u| (u[0], u[1])).collect();
        let r0 = h.valores.start().map_or(0, |s| s.0);
        for (r, c) in h.recorrer([r0, 0, r0.saturating_add(FILAS_PARA_ANCHO), u32::MAX]) {
            if combinadas.contains(&(r, c)) {
                continue;
            }
            let texto = h.texto(r, c).0;
            let largo = texto.lines().map(|l| l.chars().count()).max().unwrap_or(0);
            let a = &mut anchos[c as usize];
            *a = (*a).max(largo.min(1000) as u16);
        }
        Ok(InfoHoja { filas, cols, anchos, uniones: h.uniones.clone() })
    }

    pub fn bloque(&mut self, n: usize, z: Zona) -> Result<Vec<Celda>, String> {
        if area(z) > MAX_BLOQUE {
            return Err("Bloque demasiado grande".into());
        }
        let h = self.hoja(n)?;
        Ok((z[0]..=z[2])
            .flat_map(|r| (z[1]..=z[3]).map(move |c| (r, c)))
            .filter_map(|(r, c)| h.celda(r, c))
            .collect())
    }

    /// Lo que va en la barra de fórmulas.
    pub fn detalle(&mut self, n: usize, r: u32, c: u32) -> Result<String, String> {
        let h = self.hoja(n)?;
        if let Some(f) = h.formulas.get_value((r, c)).filter(|f| !f.is_empty()) {
            return Ok(format!("={}", f.trim_start_matches('=')));
        }
        Ok(match h.valores.get_value((r, c)) {
            Some(Data::Float(v)) => numfmt::completo(*v),
            Some(Data::String(s)) => s.clone(),
            _ => h.texto(r, c).0,
        })
    }

    pub fn resumen(&mut self, n: usize, z: Zona) -> Result<Resumen, String> {
        let h = self.hoja(n)?;
        let mut out = Resumen::default();
        let mut suma = 0.0;
        for pos in h.recorrer(z) {
            let Some(v) = h.valores.get_value(pos).filter(|v| **v != Data::Empty) else {
                continue;
            };
            out.cuenta += 1;
            if let Some(x) = h.como_numero(v) {
                out.numeros += 1;
                suma += x;
            }
        }
        if out.numeros > 0 {
            out.suma = numfmt::numero(suma, "#,##0.00").0;
            out.promedio = numfmt::numero(suma / out.numeros as f64, "#,##0.00").0;
        }
        Ok(out)
    }

    /// Texto separado por tabuladores, que Excel y otros programas saben pegar.
    pub fn copiar(&mut self, n: usize, z: Zona) -> Result<String, String> {
        let h = self.hoja(n)?;
        let (filas, cols) = h.tamanio();
        let z = [z[0], z[1], z[2].min(filas.saturating_sub(1)), z[3].min(cols.saturating_sub(1))];
        if area(z) > MAX_COPIA {
            return Err("La selección es demasiado grande para copiarla".into());
        }
        let mut out = String::new();
        for r in z[0]..=z[2] {
            for c in z[1]..=z[3] {
                if c > z[1] {
                    out.push('\t');
                }
                let t = h.texto(r, c).0;
                if t.contains(['\t', '\n', '\r', '"']) {
                    out.push_str(&format!("\"{}\"", t.replace('"', "\"\"")));
                } else {
                    out.push_str(&t);
                }
            }
            if r < z[2] {
                out.push_str("\r\n");
            }
        }
        Ok(out)
    }

    /// Próxima celda que contiene `q`, dando la vuelta al llegar al final.
    pub fn buscar(
        &mut self,
        n: usize,
        q: &str,
        desde: (u32, u32),
        atras: bool,
    ) -> Result<Option<(u32, u32)>, String> {
        let h = self.hoja(n)?;
        let q = q.to_lowercase();
        let (filas, cols) = h.tamanio();
        if q.is_empty() || filas == 0 || cols == 0 {
            return Ok(None);
        }
        let total = filas as u64 * cols as u64;
        let actual = (desde.0 as u64 * cols as u64 + desde.1.min(cols - 1) as u64) % total;
        for k in 1..=total {
            let p = if atras { (actual + total - k) % total } else { (actual + k) % total };
            let (r, c) = ((p / cols as u64) as u32, (p % cols as u64) as u32);
            if h.texto(r, c).0.to_lowercase().contains(&q) {
                return Ok(Some((r, c)));
            }
        }
        Ok(None)
    }

    fn hoja(&mut self, n: usize) -> Result<&Hoja, String> {
        if !self.cache.contains_key(&n) {
            let nombre = self.hojas.get(n).ok_or("Esa hoja no existe")?;
            let Origen::Libro(libro) = &mut self.origen else {
                return Err("Esa hoja no existe".into());
            };
            let hoja = leer_hoja(libro, nombre)?;
            self.cache.insert(n, hoja);
        }
        Ok(&self.cache[&n])
    }
}

impl Hoja {
    /// Filas y columnas contando desde A1 hasta la última celda con datos.
    fn tamanio(&self) -> (u32, u32) {
        self.valores.end().map_or((0, 0), |e| (e.0 + 1, e.1 + 1))
    }

    /// Posiciones de `z` que caen dentro de los datos.
    fn recorrer(&self, z: Zona) -> impl Iterator<Item = (u32, u32)> {
        let (filas, cols) = self.tamanio();
        let (fin_r, fin_c) = (z[2].saturating_add(1).min(filas), z[3].saturating_add(1).min(cols));
        (z[0]..fin_r).flat_map(move |r| (z[1]..fin_c).map(move |c| (r, c)))
    }

    fn como_numero(&self, v: &Data) -> Option<f64> {
        match v {
            Data::Int(i) => Some(*i as f64),
            Data::Float(f) => Some(*f),
            Data::String(s) => self.csv_coma.and_then(|coma| numero_csv(s, coma)),
            _ => None,
        }
    }

    /// Texto tal como se ve en la celda, y el color si lo impone el formato.
    fn texto(&self, r: u32, c: u32) -> (String, Option<&'static str>) {
        let Some(v) = self.valores.get_value((r, c)) else {
            return Default::default();
        };
        let fmt = || self.estilos.get((r, c)).and_then(|s| s.number_format.as_ref());
        let num = |x: f64| match fmt() {
            Some(f) if !f.format_code.is_empty() => numfmt::numero(x, &f.format_code),
            _ => (numfmt::general(x), None),
        };
        let simple = |s: String| (s, None);
        match v {
            Data::Empty => Default::default(),
            Data::Int(i) => num(*i as f64),
            Data::Float(x) => num(*x),
            Data::String(s) => simple(match fmt() {
                Some(f) if f.format_code.contains('@') => numfmt::texto(s, &f.format_code),
                _ => s.clone(),
            }),
            Data::Bool(b) => simple(if *b { "VERDADERO" } else { "FALSO" }.into()),
            Data::Error(e) => simple(e.to_string()),
            Data::DateTimeIso(s) | Data::DurationIso(s) => simple(s.clone()),
            Data::DateTime(d) => {
                let (anio, mes, dia, hora, min, seg, _) = d.to_ymd_hms_milli();
                let f = Fecha { anio, mes, dia, hora, min, seg, serial: d.as_f64() };
                simple(match fmt() {
                    // 14 y 22 son "fecha corta" del sistema, no el orden de EE.UU.
                    Some(x) if x.format_id == Some(14) => numfmt::fecha(f, "dd/mm/yyyy"),
                    Some(x) if x.format_id == Some(22) => numfmt::fecha(f, "dd/mm/yyyy hh:mm"),
                    Some(x) => numfmt::fecha(f, &x.format_code),
                    None if d.is_duration() => numfmt::fecha(f, "[h]:mm:ss"),
                    None => numfmt::fecha_default(f),
                })
            }
        }
    }

    /// `None` si no hay nada para dibujar.
    fn celda(&self, r: u32, c: u32) -> Option<Celda> {
        let valor = self.valores.get_value((r, c));
        let (t, color) = self.texto(r, c);
        let n = match valor {
            Some(Data::DateTime(_)) => true,
            Some(v) => self.como_numero(v).is_some(),
            None => false,
        };
        let a = match valor {
            _ if n => 'r',
            Some(Data::Bool(_) | Data::Error(_)) => 'c',
            _ => 'l',
        };
        let mut out = Celda { r, c, t, a, n, ..Default::default() };
        if let Some(s) = self.estilos.get((r, c)) {
            aplicar_estilo(&mut out, s);
        }
        if let Some(color) = color {
            out.fg = Some(color.into());
        }
        (!out.t.is_empty() || out.bg.is_some() || out.bd != 0).then_some(out)
    }
}

fn aplicar_estilo(out: &mut Celda, s: &Style) {
    let hex = |c: calamine::Color| format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue);
    if let Some(f) = &s.font {
        out.b = f.is_bold();
        out.i = f.is_italic();
        out.u = f.has_underline();
        out.fg = f.color.filter(|c| !c.is_black()).map(hex);
    }
    if let Some(f) = s.fill.as_ref().filter(|f| f.is_visible()) {
        out.bg = f.get_color().map(hex);
    }
    if let Some(b) = &s.borders {
        for (bit, borde) in [(1, &b.left), (2, &b.top), (4, &b.right), (8, &b.bottom)] {
            if borde.is_visible() {
                out.bd |= bit;
            }
        }
    }
    match s.alignment.as_ref().map(|x| x.horizontal) {
        Some(HorizontalAlignment::Left) => out.a = 'l',
        Some(HorizontalAlignment::Center | HorizontalAlignment::CenterContinuous) => out.a = 'c',
        Some(HorizontalAlignment::Right) => out.a = 'r',
        _ => {}
    }
}

fn area(z: Zona) -> u64 {
    let lado = |a: u32, b: u32| if b < a { 0 } else { (b - a) as u64 + 1 };
    lado(z[0], z[2]) * lado(z[1], z[3])
}

/// Se decide por el contenido: hay muchos .xls que en realidad son .xlsx.
fn abrir_libro(datos: Vec<u8>) -> Result<Sheets<Bytes>, String> {
    const CLAVE: &str = "El archivo está protegido con contraseña y todavía no se puede abrir";
    let es_ole = datos.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]);
    let rs = Cursor::new(Arc::<[u8]>::from(datos));

    let error = if es_ole {
        // Un .xlsx con contraseña viene envuelto en este mismo contenedor.
        if let Err(XlsxError::Password) = Xlsx::new(rs.clone()) {
            return Err(CLAVE.into());
        }
        match Xls::new(rs) {
            Ok(x) => return Ok(Sheets::Xls(x)),
            Err(XlsError::Password) => return Err(CLAVE.into()),
            Err(e) => e.to_string(),
        }
    } else {
        let error = match Xlsx::new(rs.clone()) {
            Ok(x) => return Ok(Sheets::Xlsx(x)),
            Err(e) => e.to_string(),
        };
        if let Ok(x) = Xlsb::new(rs.clone()) {
            return Ok(Sheets::Xlsb(x));
        }
        if let Ok(x) = Ods::new(rs) {
            return Ok(Sheets::Ods(x));
        }
        error
    };
    Err(format!("El archivo está dañado o no es una planilla ({error})"))
}

fn leer_hoja(libro: &mut Sheets<Bytes>, nombre: &str) -> Result<Hoja, String> {
    let valores = libro
        .worksheet_range(nombre)
        .map_err(|e| format!("No se pudo leer la hoja \"{nombre}\": {e}"))?;
    // Lo que sigue es accesorio: si falla, la hoja se muestra igual.
    let formulas = libro.worksheet_formula(nombre).unwrap_or_else(|_| Range::empty());
    let estilos = libro.worksheet_style(nombre).unwrap_or_else(|_| StyleRange::empty());
    let uniones = match libro {
        Sheets::Xlsx(x) => x.merge_cells_by_sheet_name(nombre).unwrap_or_default(),
        Sheets::Xls(x) => x.merge_cells_by_sheet_name(nombre).unwrap_or_default(),
        Sheets::Xlsb(x) => x.merge_cells_by_sheet_name(nombre).unwrap_or_default(),
        Sheets::Ods(_) => Vec::new(),
    };
    let uniones = uniones.iter().map(|d| [d.start.0, d.start.1, d.end.0, d.end.1]).collect();
    Ok(Hoja { valores, formulas, estilos, uniones, csv_coma: None })
}

fn leer_csv(datos: &[u8]) -> Result<Hoja, String> {
    // Respeta el BOM; si no hay y no es UTF-8 válido, es el ANSI de Windows.
    let texto = match encoding_rs::Encoding::for_bom(datos) {
        Some((enc, _)) => enc.decode(datos).0,
        None => match std::str::from_utf8(datos) {
            Ok(s) => s.into(),
            Err(_) => encoding_rs::WINDOWS_1252.decode(datos).0,
        },
    };
    let mut texto: &str = &texto;
    let mut sep = None;
    // Excel permite declarar el separador en la primera línea: "sep=;"
    if let Some(resto) = texto.strip_prefix("sep=") {
        let (linea, cuerpo) = resto.split_once('\n').unwrap_or((resto, ""));
        sep = linea.bytes().next();
        texto = cuerpo;
    }
    let sep = sep.unwrap_or_else(|| detectar_separador(texto));

    let mut lector = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(sep)
        .from_reader(texto.as_bytes());
    let mut celdas = Vec::new();
    for (r, fila) in lector.records().enumerate() {
        let fila = fila.map_err(|e| format!("No se pudo leer el CSV: {e}"))?;
        for (c, v) in fila.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            celdas.push(calamine::Cell::new((r as u32, c as u32), Data::String(v.to_string())));
        }
    }
    let valores = Range::from_sparse(celdas).map_err(|_| "El CSV es demasiado grande")?;
    Ok(Hoja {
        valores,
        formulas: Range::empty(),
        estilos: StyleRange::empty(),
        uniones: Vec::new(),
        csv_coma: Some(sep != b','),
    })
}

/// El separador que más aparece en la primera línea, fuera de comillas.
fn detectar_separador(texto: &str) -> u8 {
    let mut cuenta = [(b'|', 0), (b'\t', 0), (b',', 0), (b';', 0)];
    let mut comillas = false;
    for b in texto.bytes() {
        match b {
            b'"' => comillas = !comillas,
            b'\n' if !comillas => break,
            _ if comillas => {}
            _ => cuenta.iter_mut().filter(|x| x.0 == b).for_each(|x| x.1 += 1),
        }
    }
    // Ante un empate, max_by_key se queda con el último de la lista.
    cuenta.iter().max_by_key(|x| x.1).filter(|x| x.1 > 0).map_or(b',', |x| x.0)
}

/// Interpreta un número de CSV. Con `coma`, "1.234,56" vale 1234.56.
/// Los códigos con ceros adelante ("00123") se dejan como texto.
fn numero_csv(s: &str, coma: bool) -> Option<f64> {
    let s = s.trim();
    let cuerpo = s.strip_prefix('-').unwrap_or(s);
    let (miles, dec) = if coma { ('.', ',') } else { (',', '.') };
    let (ent, frac) = cuerpo.split_once(dec).unwrap_or((cuerpo, ""));
    let grupos: Vec<&str> = ent.split(miles).collect();
    let agrupado = grupos[0].len() <= 3 && grupos[1..].iter().all(|g| g.len() == 3);
    let norm = if grupos.len() == 1 || agrupado {
        format!("{}.{}", grupos.concat(), frac)
    } else if coma && grupos.len() == 2 && frac.is_empty() {
        // Separado por ';' o tabulador pero con punto decimal: "12.5"
        cuerpo.to_string()
    } else {
        return None;
    };
    let valido = norm.starts_with(|c: char| c.is_ascii_digit())
        && norm.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if !valido || (norm.starts_with('0') && !norm.starts_with("0.")) {
        return None;
    }
    norm.parse::<f64>().ok().map(|v| if s.starts_with('-') { -v } else { v })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ventas() -> Book {
        Book::abrir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/datos/ventas.xlsx")).unwrap()
    }

    fn texto(b: &mut Book, r: u32, c: u32) -> String {
        b.hoja(0).unwrap().texto(r, c).0
    }

    #[test]
    fn xlsx_con_formatos() {
        let mut b = ventas();
        // La hoja oculta no se lista.
        assert_eq!(b.hojas(), ["Ventas", "Grande"]);
        let info = b.info(0).unwrap();
        assert_eq!((info.filas, info.cols), (7, 6));
        assert_eq!(info.uniones, [[0, 0, 0, 5]]);
        assert_eq!(texto(&mut b, 2, 0), "03/12/2026");
        assert_eq!(texto(&mut b, 2, 3), "$ 1.250,50");
        assert_eq!(texto(&mut b, 4, 3), "-$ 850,00");
        assert_eq!(texto(&mut b, 2, 4), "21%");
        assert_eq!(texto(&mut b, 2, 5), "20-12345678-9");
        assert_eq!(b.detalle(0, 6, 3).unwrap(), "=SUM(D3:D6)");
        assert_eq!(b.detalle(0, 2, 3).unwrap(), "1250,5");

        let cs = b.bloque(0, [1, 0, 1, 0]).unwrap();
        assert!(cs[0].b);
        assert_eq!(cs[0].bg.as_deref(), Some("#1f6f5c"));
        assert_eq!(cs[0].fg.as_deref(), Some("#ffffff"));
    }

    #[test]
    fn resumen_copia_y_busqueda() {
        let mut b = ventas();
        let r = b.resumen(0, [2, 2, 5, 2]).unwrap();
        assert_eq!((r.cuenta, r.numeros, r.suma.as_str()), (4, 4, "20,00"));
        assert_eq!(b.copiar(0, [2, 1, 3, 2]).unwrap(), "Teclado\t2\r\n\"Monitor 24\"\"\"\t5");
        assert_eq!(b.buscar(0, "MONITOR", (0, 0), false).unwrap(), Some((3, 1)));
        assert_eq!(b.buscar(0, "monitor", (3, 1), false).unwrap(), Some((3, 1)));
        assert_eq!(b.buscar(0, "teclado", (3, 1), true).unwrap(), Some((2, 1)));
        assert_eq!(b.buscar(0, "no está", (0, 0), false).unwrap(), None);
        // Seleccionar la hoja entera no recorre filas vacías.
        let todo = b.resumen(0, [0, 0, u32::MAX, u32::MAX]).unwrap();
        assert!(todo.numeros >= 16);
    }

    #[test]
    fn csv_argentino() {
        let hoja = leer_csv(b"Producto;Precio\nCa\xf1o;1.234,56\nX;10\n").unwrap();
        assert_eq!(hoja.texto(1, 0).0, "Caño");
        assert_eq!(hoja.como_numero(&Data::String("1.234,56".into())), Some(1234.56));
        assert_eq!(detectar_separador("a,b,c\n1;2"), b',');
        assert_eq!(detectar_separador("\"a,b\";c"), b';');
        assert!(leer_csv(b"").is_ok());
    }

    #[test]
    fn numeros_csv() {
        assert_eq!(numero_csv("1,234.5", false), Some(1234.5));
        assert_eq!(numero_csv("-3,5", true), Some(-3.5));
        assert_eq!(numero_csv("12.5", true), Some(12.5));
        assert_eq!(numero_csv("0.5", false), Some(0.5));
        assert_eq!(numero_csv("0", true), Some(0.0));
        assert_eq!(numero_csv("00123", true), None);
        assert_eq!(numero_csv("08/12/2026", true), None);
        assert_eq!(numero_csv("11-4444", true), None);
        assert_eq!(numero_csv("", true), None);
        assert_eq!(numero_csv("ñ", true), None);
    }

    #[test]
    fn errores_claros() {
        assert!(abrir_libro(b"esto no es un excel".to_vec()).is_err());
        assert!(Book::abrir(Path::new("foto.png")).err().unwrap().contains("foto.png"));
    }
}
