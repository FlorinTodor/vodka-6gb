# Vodka 6GB · DEV

![Vodka 6GB, desarrollo](mi-pc/imagenes/dev.png)

Versión **personal y no oficial** de Vodka, preparada para un PC con RTX 2060 de 6 GB, Ryzen 5 3600X y 32 GB de RAM. No incluye el juego ni ninguno de sus archivos.

Estás en la rama **`dev`**, la de pruebas. Para jugar, usa [`produccion`](../../tree/produccion).

## Las dos versiones

| | Producción | DEV |
|---|---|---|
| **Rama** | [`produccion`](../../tree/produccion) | [`dev`](../../tree/dev) |
| **Para qué** | Jugar la historia | Probar lo nuevo |
| **Base** | Vodka 0.9.2 con 20 arreglos | Vodka Continued 1.1.0 |
| **Partida** | La principal | Una copia aparte |
| **Estado** | Recomendada | En pruebas: un cierre inesperado en 11 pasadas |

### Producción

Vodka 0.9.2, la última del proyecto original, con 20 arreglos de memoria, carga y tirones que vienen casi todos de Vodka Continued. Lista completa: `git log v0.9.2..52860acf`.

### DEV

Vodka Continued 1.1.0 entera, que ya incluye esos 20 arreglos y añade, entre otras cosas:

- Prioridad en la gráfica para los datos que el juego usa en cada fotograma.
- Casi 50 ahorros pequeños de procesador.
- DLSS más estable y sombras de farolas más suaves.
- Un arreglo para explosiones que podían bloquear la gráfica.

### De DEV a producción

Un cambio pasa a producción cuando rinde igual o mejor en la ruta de pruebas, no se cierra en ninguna pasada y aguanta una partida real larga. Ahora mismo la 1.1.0 **no lo cumple**: rinde igual, pero se cerró una vez.

## Resultados

FPS en carretera / centro de Vice City, sobre una ruta fija. Media de las pasadas válidas del 26-12-2026.

| Prueba | Producción | DEV |
|---|---|---|
| Ajustes de juego, sin generar fotogramas | 35,7 / 30,6 | 35,6 / 30,4 |
| Gráfica llena a propósito, FPS reales con XeSS 2x | 21,0 / 19,9 | 20,8 / 20,0 |
| Cierres inesperados | 0 de 28 pasadas (con las de la 0.9.2) | 1 de 11 |

Con la gráfica llena, las dos tienen tirones parecidos. El detalle y las partidas reales están en [mi-pc/LEEME.md](mi-pc/LEEME.md).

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
