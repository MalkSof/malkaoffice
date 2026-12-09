"""Genera la planilla de prueba (datos inventados): python generar_datos.py"""
from datetime import date
from pathlib import Path

from openpyxl import Workbook
from openpyxl.styles import Alignment, Border, Font, PatternFill, Side

wb = Workbook()
ws = wb.active
ws.title = "Ventas"
ws["A1"] = "Ventas de diciembre"
ws["A1"].font = Font(bold=True)
ws["A1"].alignment = Alignment(horizontal="center")
ws.merge_cells("A1:F1")

ws.append(["Fecha", "Producto", "Cantidad", "Importe", "IVA", "CUIT"])
for c in ws[2]:
    c.font = Font(bold=True, color="FFFFFFFF")
    c.fill = PatternFill("solid", fgColor="FF1F6F5C")

filas = [("Teclado", 2, 1250.5), ('Monitor 24"', 5, 310000), ("Mouse", 10, -850), ("Cable", 3, 99.999)]
for i, (producto, cantidad, importe) in enumerate(filas):
    ws.append([date(2026, 12, 3 + i), producto, cantidad, importe, 0.21, 20123456789])
    f = ws.max_row
    ws.cell(f, 1).number_format = "dd/mm/yyyy"
    ws.cell(f, 4).number_format = '"$"\\ #,##0.00;[Red]\\-"$"\\ #,##0.00'
    ws.cell(f, 5).number_format = "0%"
    ws.cell(f, 6).number_format = "00-00000000-0"

ws["B7"] = "Total"
ws["D7"] = "=SUM(D3:D6)"
for c in ws[7]:
    c.border = Border(top=Side(style="thin"))

grande = wb.create_sheet("Grande")
for r in range(1, 5001):
    grande.append([r, f"Fila {r}", r * 1.5] + [r * c for c in range(1, 40)])

wb.create_sheet("Oculta").sheet_state = "hidden"

destino = Path(__file__).parent / "datos"
destino.mkdir(exist_ok=True)
wb.save(destino / "ventas.xlsx")
