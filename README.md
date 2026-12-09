# MalkaOffice

Visor de planillas para Windows, liviano y sin conexión. Abre Excel (`xlsx`, `xlsm`, `xlsb`, `xls`), OpenDocument (`ods`) y `csv`.

Por ahora es de **solo lectura**: no modifica ni guarda archivos.

## Qué hace

- Abre archivos con el botón, arrastrándolos a la ventana o con doble clic desde el Explorador.
- Muestra todas las hojas visibles, con celdas combinadas y, en `xlsx`/`xlsm`, colores, negritas, bordes y formatos de número.
- Muestra la fórmula de cada celda, y suma, promedio y cuenta de lo seleccionado.
- Busca en la hoja y copia celdas para pegarlas en otro programa.

| Atajo | Acción |
| --- | --- |
| `Ctrl+O` | Abrir |
| `Ctrl+F` | Buscar (`Enter` siguiente, `Shift+Enter` anterior) |
| `Ctrl+C` | Copiar la selección |
| `Ctrl+AvPág` / `Ctrl+RePág` | Cambiar de hoja |
| `Ctrl+rueda`, `Ctrl +`, `Ctrl -`, `Ctrl 0` | Zoom |

## Limitaciones

- Las fórmulas no se recalculan: se ve el último resultado guardado en el archivo.
- No muestra gráficos, imágenes ni formato condicional, y no respeta el ancho de columnas ni el alto de filas originales (el ancho se ajusta al contenido).
- No abre archivos con contraseña.

## Desarrollo

Hecho con [Tauri 2](https://tauri.app) y [calamine](https://github.com/tafia/calamine). Hace falta Rust y `cargo install tauri-cli --version "^2"`. La interfaz es HTML y JavaScript sin paso de compilación.

```sh
cd src-tauri
cargo tauri dev      # ejecutar
cargo test           # tests
cargo tauri build    # instalador en target/release/bundle/nsis
```

- `src-tauri/src/book.rs`: lectura de archivos y consultas.
- `src-tauri/src/numfmt.rs`: formatos de número y fecha de Excel.
- `ui/grilla.js`: grilla en canvas.
- `ui/app.js`: ventana, hojas, búsqueda y atajos.
