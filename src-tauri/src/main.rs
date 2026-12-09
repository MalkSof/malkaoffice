#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod book;
mod numfmt;

use book::{Book, Celda, InfoHoja, Resumen, Zona};
use serde::Serialize;
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

/// Libro abierto y su número de apertura. Cada pedido de la interfaz trae ese
/// número, así uno viejo no lee el libro nuevo.
#[derive(Default)]
struct Abierto {
    id: u32,
    libro: Option<Book>,
}

#[derive(Default)]
struct Estado(Mutex<Abierto>);

impl Estado {
    fn tomar(&self) -> MutexGuard<'_, Abierto> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn con_libro<T>(
        &self,
        id: u32,
        f: impl FnOnce(&mut Book) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut abierto = self.tomar();
        if abierto.id != id {
            return Err("El libro ya no está abierto".into());
        }
        let libro = abierto.libro.as_mut().ok_or("No hay ningún libro abierto")?;
        protegido(|| f(libro))
    }
}

#[derive(Serialize, Clone)]
struct LibroAbierto {
    id: u32,
    nombre: String,
    hojas: Vec<String>,
}

/// Un archivo malformado puede hacer fallar al lector: se informa y se sigue.
fn protegido<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("El archivo tiene un contenido que no se pudo interpretar".into()))
}

/// Abre en otro hilo y avisa a la interfaz con los eventos abriendo/abierto/fallo.
fn abrir(app: &AppHandle, ruta: PathBuf) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = app.emit("abriendo", ());
        let libro = match protegido(|| Book::abrir(&ruta)) {
            Ok(l) => l,
            Err(e) => {
                let _ = app.emit("fallo", e);
                return;
            }
        };
        let (nombre, hojas) = (libro.nombre.clone(), libro.hojas().to_vec());
        let estado = app.state::<Estado>();
        let id = {
            let mut abierto = estado.tomar();
            abierto.id += 1;
            abierto.libro = Some(libro);
            abierto.id
        };
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_title(&format!("{nombre} - MalkaOffice"));
        }
        let _ = app.emit("abierto", LibroAbierto { id, nombre, hojas });
    });
}

/// La interfaz ya escucha eventos: abre el archivo con el que se lanzó el programa.
#[tauri::command]
fn lista(app: AppHandle) {
    if let Some(ruta) = std::env::args_os().nth(1) {
        abrir(&app, ruta.into());
    }
}

#[tauri::command]
fn elegir_archivo(app: AppHandle) {
    let mut dialogo = app
        .dialog()
        .file()
        .set_title("Abrir planilla")
        .add_filter("Planillas", book::EXTENSIONES);
    if let Some(w) = app.get_webview_window("main") {
        dialogo = dialogo.set_parent(&w);
    }
    dialogo.pick_file(move |archivo| {
        if let Some(ruta) = archivo.and_then(|a| a.into_path().ok()) {
            abrir(&app, ruta);
        }
    });
}

#[tauri::command(async)]
fn info_hoja(estado: State<Estado>, id: u32, hoja: usize) -> Result<InfoHoja, String> {
    estado.con_libro(id, |b| b.info(hoja))
}

#[tauri::command(async)]
fn bloque(estado: State<Estado>, id: u32, hoja: usize, zona: Zona) -> Result<Vec<Celda>, String> {
    estado.con_libro(id, |b| b.bloque(hoja, zona))
}

#[tauri::command(async)]
fn detalle(estado: State<Estado>, id: u32, hoja: usize, r: u32, c: u32) -> Result<String, String> {
    estado.con_libro(id, |b| b.detalle(hoja, r, c))
}

#[tauri::command(async)]
fn resumen(estado: State<Estado>, id: u32, hoja: usize, zona: Zona) -> Result<Resumen, String> {
    estado.con_libro(id, |b| b.resumen(hoja, zona))
}

#[tauri::command(async)]
fn copiar(estado: State<Estado>, id: u32, hoja: usize, zona: Zona) -> Result<String, String> {
    estado.con_libro(id, |b| b.copiar(hoja, zona))
}

#[tauri::command(async)]
fn buscar(
    estado: State<Estado>,
    id: u32,
    hoja: usize,
    texto: String,
    desde: (u32, u32),
    atras: bool,
) -> Result<Option<(u32, u32)>, String> {
    estado.con_libro(id, |b| b.buscar(hoja, &texto, desde, atras))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Estado::default())
        .on_window_event(|w, ev| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = ev {
                if let Some(ruta) = paths.first() {
                    abrir(w.app_handle(), ruta.clone());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            lista,
            elegir_archivo,
            info_hoja,
            bloque,
            detalle,
            resumen,
            copiar,
            buscar
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo iniciar MalkaOffice");
}
