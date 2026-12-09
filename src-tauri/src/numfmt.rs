//! Formatos de número de Excel ("#,##0.00", "0%", "dd/mm/yyyy"...) mostrados
//! con convención argentina: punto para miles, coma para decimales.

const MILES: char = '.';
const DECIMAL: char = ',';

const MESES: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre",
    "octubre", "noviembre", "diciembre",
];
const DIAS: [&str; 7] = [
    "domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado",
];

#[derive(Debug, Clone, Copy)]
pub struct Fecha {
    pub anio: u16,
    pub mes: u8,
    pub dia: u8,
    pub hora: u8,
    pub min: u8,
    pub seg: u8,
    /// Valor serial de Excel, para duraciones como [h]:mm.
    pub serial: f64,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Lit(String),
    /// Marcador de dígito: '0', '#' o '?'.
    Dig(char),
    Punto,
    Coma,
    Porciento,
    /// "E+00": cantidad mínima de dígitos del exponente y si muestra el "+".
    Exp(usize, bool),
    /// Letras de fecha repetidas: ('y', 4).
    Fecha(char, usize),
    /// Tiempo acumulado: [h], [m], [s].
    Acum(char, usize),
    AmPm,
    Texto,
    General,
}

struct Seccion {
    toks: Vec<Tok>,
    color: Option<&'static str>,
}

/// Formatea un número. Devuelve el texto y el color si el formato lo pide ([Red]).
pub fn numero(v: f64, codigo: &str) -> (String, Option<&'static str>) {
    let secs = secciones(codigo);
    let idx = match secs.len() {
        0 | 1 => 0,
        _ if v < 0.0 => 1,
        2 => 0,
        _ if v == 0.0 => 2,
        _ => 0,
    };
    let sec = tokenizar(&secs[idx]);
    // La sección de negativos ya trae su propio signo.
    let v = if idx == 1 { v.abs() } else { v };
    (seccion_numero(v, &sec.toks), sec.color)
}

/// Aplica la sección de texto del formato (la cuarta, o la única si tiene '@').
pub fn texto(s: &str, codigo: &str) -> String {
    let secs = secciones(codigo);
    let src = match secs.len() {
        1 => &secs[0],
        4 => &secs[3],
        _ => return s.to_string(),
    };
    let toks = tokenizar(src).toks;
    if secs.len() == 1 && !toks.contains(&Tok::Texto) {
        return s.to_string();
    }
    toks.iter()
        .map(|t| match t {
            Tok::Texto | Tok::General => s,
            Tok::Lit(l) => l,
            _ => "",
        })
        .collect()
}

pub fn fecha(f: Fecha, codigo: &str) -> String {
    let toks = tokenizar(&secciones(codigo)[0]).toks;
    if !toks.iter().any(|t| matches!(t, Tok::Fecha(..) | Tok::Acum(..))) {
        return fecha_default(f);
    }
    let doce = toks.contains(&Tok::AmPm);
    let total_seg = (f.serial * 86400.0).round();
    let mut out = String::new();
    if total_seg < 0.0 && toks.iter().any(|t| matches!(t, Tok::Acum(..))) {
        out.push('-');
    }
    let total_seg = total_seg.abs() as u64;

    // 'm' es minutos si viene justo después de horas o justo antes de segundos.
    let partes: Vec<(usize, char)> = toks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| match t {
            Tok::Fecha(c, _) | Tok::Acum(c, _) => Some((i, *c)),
            _ => None,
        })
        .collect();
    let es_minuto = |i: usize| {
        let p = partes.iter().position(|x| x.0 == i).unwrap_or(0);
        (p > 0 && partes[p - 1].1 == 'h') || partes.get(p + 1).is_some_and(|x| x.1 == 's')
    };

    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Lit(l) => out.push_str(l),
            Tok::Punto => out.push('.'),
            Tok::Coma => out.push(','),
            Tok::AmPm => out.push_str(if f.hora < 12 { "a. m." } else { "p. m." }),
            Tok::Acum(c, n) => {
                let v = match c {
                    'h' => total_seg / 3600,
                    'm' => total_seg / 60,
                    _ => total_seg,
                };
                out.push_str(&format!("{v:0n$}", n = *n));
            }
            Tok::Fecha('m', n) if es_minuto(i) => out.push_str(&pad(f.min, *n)),
            Tok::Fecha('y', n) if *n <= 2 => out.push_str(&format!("{:02}", f.anio % 100)),
            Tok::Fecha('y', _) => out.push_str(&format!("{:04}", f.anio)),
            Tok::Fecha('m', n) => {
                let nombre = MESES[(f.mes.clamp(1, 12) - 1) as usize];
                match n {
                    1 | 2 => out.push_str(&pad(f.mes, *n)),
                    3 => out.push_str(&nombre[..3]),
                    5 => out.push_str(&nombre[..1].to_uppercase()),
                    _ => out.push_str(nombre),
                }
            }
            Tok::Fecha('d', n) => match n {
                1 | 2 => out.push_str(&pad(f.dia, *n)),
                3 => out.extend(DIAS[dia_semana(f)].chars().take(3)),
                _ => out.push_str(DIAS[dia_semana(f)]),
            },
            Tok::Fecha('h', n) => {
                let h = match (doce, f.hora % 12) {
                    (false, _) => f.hora,
                    (true, 0) => 12,
                    (true, h) => h,
                };
                out.push_str(&pad(h, *n));
            }
            Tok::Fecha('s', n) => out.push_str(&pad(f.seg, *n)),
            _ => {}
        }
    }
    out
}

/// Fecha sin formato conocido (xls, ods): dd/mm/aaaa y la hora solo si tiene.
pub fn fecha_default(f: Fecha) -> String {
    let hora = format!("{:02}:{:02}:{:02}", f.hora, f.min, f.seg);
    if (0.0..1.0).contains(&f.serial) {
        return hora;
    }
    let dia = format!("{:02}/{:02}/{:04}", f.dia, f.mes, f.anio);
    if (f.hora, f.min, f.seg) == (0, 0, 0) {
        dia
    } else {
        format!("{dia} {hora}")
    }
}

/// Formato "General": sin separador de miles y hasta 10 cifras significativas.
pub fn general(v: f64) -> String {
    significativas(v, 10)
}

/// Valor completo (15 cifras, la precisión de Excel) para la barra de fórmulas.
pub fn completo(v: f64) -> String {
    significativas(v, 15)
}

fn significativas(v: f64, cifras: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let exp = v.abs().log10().floor() as i32;
    if !(-9..15).contains(&exp) {
        return cientifico(v, 5, 0, 2, true);
    }
    let dec = (cifras - 1 - exp).max(0) as usize;
    let (ent, frac) = redondear(v.abs(), dec);
    let frac = frac.trim_end_matches('0');
    let mut s = String::new();
    if v < 0.0 {
        s.push('-');
    }
    s.push_str(if ent.is_empty() { "0" } else { &ent });
    if !frac.is_empty() {
        s.push(DECIMAL);
        s.push_str(frac);
    }
    s
}

fn cientifico(v: f64, dec_max: usize, dec_min: usize, exp_dig: usize, mas: bool) -> String {
    let s = format!("{v:.dec_max$e}");
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let (ent, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let mut frac = frac.to_string();
    while frac.len() > dec_min && frac.ends_with('0') {
        frac.pop();
    }
    let exp: i32 = exp.parse().unwrap_or(0);
    let signo = if exp < 0 {
        "-"
    } else if mas {
        "+"
    } else {
        ""
    };
    let coma = if frac.is_empty() { String::new() } else { DECIMAL.to_string() };
    format!("{ent}{coma}{frac}E{signo}{:0exp_dig$}", exp.abs())
}

/// Redondea como Excel: sobre 15 cifras decimales y la mitad hacia arriba
/// (2,675 -> 2,68). Devuelve dígitos enteros (sin ceros a la izquierda) y decimales.
fn redondear(v: f64, dec: usize) -> (String, String) {
    let s = format!("{v:.14e}");
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digitos: Vec<u8> = mant.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();

    // Dígito en la posición 10^p.
    let dig = |p: i32| -> u8 {
        usize::try_from(exp - p).ok().and_then(|i| digitos.get(i).copied()).unwrap_or(0)
    };
    let dec_i = dec as i32;
    let mut out: Vec<u8> = (-dec_i..=exp.max(0)).rev().map(dig).collect();
    if dig(-dec_i - 1) >= 5 {
        let mut i = out.len();
        loop {
            if i == 0 {
                out.insert(0, 1);
                break;
            }
            i -= 1;
            if out[i] == 9 {
                out[i] = 0;
            } else {
                out[i] += 1;
                break;
            }
        }
    }
    let txt: String = out.iter().map(|d| (d + b'0') as char).collect();
    let (ent, frac) = txt.split_at(txt.len() - dec);
    (ent.trim_start_matches('0').to_string(), frac.to_string())
}

fn seccion_numero(v: f64, toks: &[Tok]) -> String {
    let literal = |t: &Tok| match t {
        Tok::Lit(l) => l.clone(),
        Tok::Porciento => "%".into(),
        _ => String::new(),
    };
    let signo = if v < 0.0 { "-" } else { "" };
    if toks.iter().any(|t| matches!(t, Tok::General | Tok::Texto)) {
        let cuerpo: String = toks
            .iter()
            .map(|t| match t {
                Tok::General | Tok::Texto => general(v.abs()),
                t => literal(t),
            })
            .collect();
        return format!("{signo}{cuerpo}");
    }
    let Some(primero) = toks.iter().position(|t| matches!(t, Tok::Dig(_))) else {
        // Sección sin dígitos, por ejemplo "-" para el cero.
        return toks.iter().map(literal).collect();
    };
    let ultimo = toks.iter().rposition(|t| matches!(t, Tok::Dig(_))).unwrap_or(primero);
    // Fracciones ("# ?/?"): se muestran como decimal.
    if toks[primero..=ultimo].iter().any(|t| matches!(t, Tok::Lit(l) if l == "/")) {
        return general(v);
    }

    let punto = toks.iter().position(|t| *t == Tok::Punto);
    let fin_ent = punto.unwrap_or(ultimo + 1);
    let decs: Vec<char> = toks[fin_ent..]
        .iter()
        .filter_map(|t| if let Tok::Dig(c) = t { Some(*c) } else { None })
        .collect();

    if let Some((exp_dig, mas)) =
        toks.iter().find_map(|t| if let Tok::Exp(n, m) = t { Some((*n, *m)) } else { None })
    {
        let min = decs.iter().filter(|c| **c == '0').count();
        return cientifico(v, decs.len(), min, exp_dig, mas);
    }

    // Comas entre dígitos = separador de miles; después del último = dividir por mil.
    let ult_ent = toks[..fin_ent].iter().rposition(|t| matches!(t, Tok::Dig(_)));
    let miles = ult_ent.is_some_and(|u| u > primero && toks[primero..u].contains(&Tok::Coma));
    let escala = toks
        .iter()
        .enumerate()
        .filter(|(i, t)| {
            **t == Tok::Coma && (*i > ultimo || (*i < fin_ent && ult_ent.is_some_and(|u| *i > u)))
        })
        .count();
    let pct = toks.iter().filter(|t| **t == Tok::Porciento).count();
    let x = v.abs() * 100f64.powi(pct as i32) / 1000f64.powi(escala as i32);
    let (ent, frac) = redondear(x, decs.len());
    let es_cero = ent.is_empty() && frac.bytes().all(|b| b == b'0');

    // Parte entera, de derecha a izquierda para soportar máscaras (00-00000000-0).
    let mut pendientes: Vec<char> = ent.chars().collect();
    let mut inv: Vec<char> = Vec::new();
    let mut puestos = 0;
    let mut poner = |inv: &mut Vec<char>, c: char| {
        if miles && puestos > 0 && puestos % 3 == 0 {
            inv.push(MILES);
        }
        inv.push(c);
        puestos += 1;
    };
    for (i, t) in toks[..fin_ent].iter().enumerate().rev() {
        match t {
            Tok::Dig(c) => {
                match (pendientes.pop(), c) {
                    (Some(d), _) => poner(&mut inv, d),
                    (None, '0') => poner(&mut inv, '0'),
                    (None, '?') => inv.push(' '),
                    _ => {}
                }
                if i == primero {
                    while let Some(d) = pendientes.pop() {
                        poner(&mut inv, d);
                    }
                }
            }
            t => inv.extend(literal(t).chars().rev()),
        }
    }
    // Formatos sin dígitos enteros (".00"): no perder la parte entera.
    while let Some(d) = pendientes.pop() {
        poner(&mut inv, d);
    }
    let mut out: String = inv.into_iter().rev().collect();

    if let Some(p) = punto {
        let frac: Vec<char> = frac.chars().collect();
        // Los '#' finales no muestran ceros de relleno.
        let mut visibles = frac.len();
        while visibles > 0 && decs[visibles - 1] != '0' && frac[visibles - 1] == '0' {
            visibles -= 1;
        }
        out.push(DECIMAL);
        let mut k = 0;
        for t in &toks[p + 1..] {
            if let Tok::Dig(c) = t {
                if k < visibles {
                    out.push(frac[k]);
                } else if *c == '?' {
                    out.push(' ');
                }
                k += 1;
            } else {
                out.push_str(&literal(t));
            }
        }
    } else {
        out.extend(toks[fin_ent..].iter().map(literal));
    }
    if es_cero {
        out
    } else {
        format!("{signo}{out}")
    }
}

/// Separa por ';' respetando comillas, escapes y corchetes. Siempre hay al menos una.
fn secciones(codigo: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut actual = String::new();
    let (mut comillas, mut corchete, mut escape) = (false, false, false);
    for c in codigo.chars() {
        if escape {
            escape = false;
        } else {
            match c {
                '"' => comillas = !comillas,
                _ if comillas => {}
                '\\' | '_' | '*' => escape = true,
                '[' => corchete = true,
                ']' => corchete = false,
                ';' if !corchete => {
                    out.push(std::mem::take(&mut actual));
                    continue;
                }
                _ => {}
            }
        }
        actual.push(c);
    }
    out.push(actual);
    out
}

fn tokenizar(src: &str) -> Seccion {
    let cs: Vec<char> = src.chars().collect();
    let mut toks: Vec<Tok> = Vec::new();
    let mut color = None;
    let mut i = 0;
    let empieza = |i: usize, pat: &str| {
        pat.chars()
            .enumerate()
            .all(|(k, p)| cs.get(i + k).is_some_and(|c| c.eq_ignore_ascii_case(&p)))
    };
    while i < cs.len() {
        let c = cs[i];
        match c {
            '"' => {
                let fin =
                    cs[i + 1..].iter().position(|x| *x == '"').map_or(cs.len(), |p| i + 1 + p);
                toks.push(Tok::Lit(cs[i + 1..fin].iter().collect()));
                i = fin;
            }
            '\\' => {
                i += 1;
                if let Some(x) = cs.get(i) {
                    toks.push(Tok::Lit(x.to_string()));
                }
            }
            // "_x" deja el ancho de x: alcanza con un espacio.
            '_' => {
                i += 1;
                toks.push(Tok::Lit(" ".into()));
            }
            // "*x" rellena la celda con x: se ignora.
            '*' => i += 1,
            '[' => {
                let fin = cs[i..].iter().position(|x| *x == ']').map_or(cs.len(), |p| i + p);
                let dentro: String = cs[i + 1..fin].iter().collect();
                let min = dentro.to_lowercase();
                if let Some(moneda) = dentro.strip_prefix('$') {
                    let simbolo = moneda.split('-').next().unwrap_or("");
                    if !simbolo.is_empty() {
                        toks.push(Tok::Lit(simbolo.into()));
                    }
                } else if let Some(x) = min
                    .chars()
                    .next()
                    .filter(|x| "hms".contains(*x) && min.chars().all(|y| y == *x))
                {
                    toks.push(Tok::Acum(x, min.len()));
                } else {
                    color = match min.as_str() {
                        "red" => Some("#ff0000"),
                        "blue" => Some("#0000ff"),
                        "green" => Some("#00a000"),
                        "magenta" => Some("#ff00ff"),
                        "cyan" => Some("#00a0a0"),
                        "yellow" => Some("#c0a000"),
                        "white" => Some("#ffffff"),
                        _ => color,
                    };
                }
                i = fin;
            }
            '0' | '#' | '?' => toks.push(Tok::Dig(c)),
            '.' => toks.push(Tok::Punto),
            ',' => toks.push(Tok::Coma),
            '%' => toks.push(Tok::Porciento),
            '@' => toks.push(Tok::Texto),
            'E' | 'e' if matches!(cs.get(i + 1), Some('+' | '-')) => {
                let n = cs[i + 2..].iter().take_while(|x| matches!(x, '0' | '#' | '?')).count();
                toks.push(Tok::Exp(n, cs[i + 1] == '+'));
                i += 1 + n;
            }
            _ if empieza(i, "general") => {
                toks.push(Tok::General);
                i += 6;
            }
            _ if empieza(i, "am/pm") => {
                toks.push(Tok::AmPm);
                i += 4;
            }
            _ if "ymdhs".contains(c.to_ascii_lowercase()) => {
                let n = cs[i..].iter().take_while(|x| x.eq_ignore_ascii_case(&c)).count();
                toks.push(Tok::Fecha(c.to_ascii_lowercase(), n));
                i += n - 1;
            }
            _ => toks.push(Tok::Lit(c.to_string())),
        }
        i += 1;
    }
    Seccion { toks, color }
}

fn pad(v: u8, n: usize) -> String {
    if n >= 2 {
        format!("{v:02}")
    } else {
        v.to_string()
    }
}

/// 0 = domingo (algoritmo de Sakamoto).
fn dia_semana(f: Fecha) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = f.mes.clamp(1, 12);
    let a = f.anio as i32 - i32::from(m < 3);
    ((a + a / 4 - a / 100 + a / 400 + T[(m - 1) as usize] + f.dia as i32) % 7) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: f64, f: &str) -> String {
        numero(v, f).0
    }

    #[test]
    fn numeros() {
        assert_eq!(n(1234567.891, "#,##0.00"), "1.234.567,89");
        assert_eq!(n(-1234.5, "#,##0.00"), "-1.234,50");
        assert_eq!(n(0.215, "0.0%"), "21,5%");
        assert_eq!(n(0.21, "0%"), "21%");
        assert_eq!(n(2.675, "0.00"), "2,68");
        assert_eq!(n(999.995, "#,##0.00"), "1.000,00");
        assert_eq!(n(0.0, "0.00"), "0,00");
        assert_eq!(n(-0.001, "0.00"), "0,00");
        assert_eq!(n(0.5, "#.##"), ",5");
        assert_eq!(n(12.5, ".00"), "12,50");
        assert_eq!(n(7.0, "000"), "007");
        assert_eq!(n(7.0, "0,000"), "0.007");
        assert_eq!(n(1500000.0, "#,##0.0,,"), "1,5");
        assert_eq!(n(12345.0, "0.00E+00"), "1,23E+04");
    }

    #[test]
    fn literales_y_secciones() {
        assert_eq!(n(1500.0, "\"$\"\\ #,##0.00"), "$ 1.500,00");
        assert_eq!(n(1500.0, "[$€-40A]#,##0"), "€1.500");
        assert_eq!(n(20123456789.0, "00-00000000-0"), "20-12345678-9");
        assert_eq!(numero(-5.0, "0;[Red](0)"), ("(5)".into(), Some("#ff0000")));
        assert_eq!(n(0.0, "0;-0;\"-\""), "-");
        assert_eq!(n(3.0, "0\" u.\""), "3 u.");
        assert_eq!(n(3.0, ""), "");
        assert_eq!(texto("hola", "@"), "hola");
        assert_eq!(texto("hola", "0;0;0;\"> \"@"), "> hola");
    }

    #[test]
    fn generales() {
        assert_eq!(general(0.1 + 0.2), "0,3");
        assert_eq!(general(20123456789.0), "20123456789");
        assert_eq!(general(7791234567890.0), "7791234567890");
        assert_eq!(general(-12.5), "-12,5");
        assert_eq!(general(1e20), "1E+20");
        assert_eq!(n(5.0, "General"), "5");
        assert_eq!(completo(1.0 / 3.0), "0,333333333333333");
    }

    #[test]
    fn fechas() {
        let f = Fecha { anio: 2026, mes: 12, dia: 8, hora: 15, min: 4, seg: 9, serial: 46364.627 };
        assert_eq!(fecha(f, "dd/mm/yyyy"), "08/12/2026");
        assert_eq!(fecha(f, "d-mmm-yy"), "8-dic-26");
        assert_eq!(fecha(f, "dddd d \"de\" mmmm"), "martes 8 de diciembre");
        assert_eq!(fecha(f, "hh:mm:ss"), "15:04:09");
        assert_eq!(fecha(f, "h:mm AM/PM"), "3:04 p. m.");
        assert_eq!(fecha(f, "mm:ss"), "04:09");
        assert_eq!(fecha(Fecha { serial: 1.5, ..f }, "[h]:mm"), "36:04");
        assert_eq!(fecha_default(f), "08/12/2026 15:04:09");
    }
}
