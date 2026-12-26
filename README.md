# Vodka 6GB · DEV

![Vodka 6GB, desarrollo](mi-pc/imagenes/dev.png)

Versión **personal y no oficial** de Vodka, preparada para un PC con RTX 2060 de 6 GB, Ryzen 5 3600X y 32 GB de RAM. No incluye el juego ni ninguno de sus archivos.

Estás en la rama **`dev`**, la de pruebas. Para jugar, usa [`produccion`](../../tree/produccion).

## Las dos versiones

| | Producción | DEV |
|---|---|---|
| **Rama** | [`produccion`](../../tree/produccion) | [`dev`](../../tree/dev) |
| **Para qué** | Jugar la historia | Probar lo nuevo |
| **Base** | Vodka 0.9.2 con 20 arreglos | Vodka Continued 1.1.2 Beta 2 |
| **Partida** | La principal | Una copia aparte |
| **Estado** | Recomendada | En pruebas: falta una partida real larga |

### Producción

Vodka 0.9.2, la última del proyecto original, con 20 arreglos de memoria, carga y tirones que vienen casi todos de Vodka Continued. Lista completa: `git log v0.9.2..52860acf`.

### DEV

Vodka Continued 1.1.2 Beta 2 entera, que ya incluye esos 20 arreglos y añade, entre otras cosas:

- Prioridad en la gráfica para los datos que el juego usa en cada fotograma.
- Más de 80 ahorros pequeños de procesador y memoria.
- DLSS más estable y sombras de farolas más suaves.
- Un arreglo para explosiones que podían bloquear la gráfica.
- Informes de cierres que señalan mejor dónde falló el juego.

### De DEV a producción

Un cambio pasa a producción cuando rinde igual o mejor en la ruta de pruebas, no se cierra en ninguna pasada y aguanta una partida real larga. La 1.1.2 Beta 2 rinde igual y no se ha cerrado en 7 pasadas; **le falta la partida larga**. La 1.1.0, la anterior de DEV, se cerró en 1 de 11.

## Resultados

FPS en carretera / centro de Vice City, sobre una ruta fija. Media de las pasadas del 26-12-2026 por la tarde: 3 con los ajustes de juego y 2 con la gráfica llena.

| Prueba | Producción | DEV | Continued oficial 1.1.2 Beta 2 |
|---|---|---|---|
| Ajustes de juego, sin generar fotogramas | 35,9 / 30,7 | 35,7 / 30,7 | 35,7 / 31,4 |
| Gráfica llena a propósito, FPS reales con XeSS 2x | 21,2 / 20,3 | 21,0 / 19,8 | 20,9 / 20,1 |
| Cierres inesperados | 0 de 34 pasadas (con las de la 0.9.2) | 0 de 7 | 0 de 7 |

La oficial se compila con PGO, que aquí solo da un 2 % en el centro: en este PC limita la gráfica. Con la gráfica llena, las tres tienen los mismos tirones, 7 u 8 por pasada. El detalle y las partidas reales están en [mi-pc/LEEME.md](mi-pc/LEEME.md).

## Instalar

Hace falta Windows, Rust, las herramientas de C++ de Visual Studio y una instalación de Vodka 0.9.2 en `%LOCALAPPDATA%\vodka`, de la que se copian los componentes.

```powershell
# DEV, a partir de una producción ya instalada
pwsh -File mi-pc/herramientas/instalar-version.ps1 -Nombre vodka-6gb-dev -Codigo . -Base "$env:LOCALAPPDATA\vodka-6gb" -ShadersDelCodigo
```

Se compila para procesadores Ryzen 3000 o posteriores (`znver2`). En otros, cambia `target-cpu` en ese script.

## Licencia y créditos

GPL-3.0-or-later, como el original: [LICENSE](LICENSE). El mérito es de **skuza** y de quienes hicieron Vodka, de **ClemEsBot1** y quienes hacen [Vodka Continued](https://git.gtahub.st/ClemEsBot1/vodka-continued), y de los autores de cada arreglo, que constan en el historial. Su documentación y sus créditos completos están en [README-original.md](README-original.md).

Las imágenes de portada están dibujadas para este proyecto con [`dibujar.py`](mi-pc/imagenes/dibujar.py).
