# Vodka 6GB · DEV

![Vodka 6GB, desarrollo](mi-pc/imagenes/dev.png)

Versión **personal y no oficial** de Vodka, preparada para un PC con RTX 2060 de 6 GB, Ryzen 5 3600X y 32 GB de RAM. No incluye el juego ni ninguno de sus archivos.

Estás en la rama **`dev`**, la de pruebas. Para jugar, usa [`produccion`](../../tree/produccion).

## Las dos versiones

| | Producción | DEV |
|---|---|---|
| **Rama** | [`produccion`](../../tree/produccion) | [`dev`](../../tree/dev) |
| **Para qué** | Jugar la historia | Probar lo nuevo |
| **Base** | Vodka 0.9.2 con 20 arreglos | Vodka Continued 1.1.5 |
| **Partida** | La principal | Una copia aparte |
| **Estado** | Recomendada | En pruebas: falta una partida real larga |

### Producción

Vodka 0.9.2, la última del proyecto original, con 20 arreglos de memoria, carga y tirones que vienen casi todos de Vodka Continued. Lista completa: `git log v0.9.2..52860acf`.

### DEV

Vodka Continued 1.1.5 entera, con el renderizador Legacy. Ya incluye esos 20 arreglos y añade, entre otras cosas:

- Prioridad en la gráfica para los datos que el juego usa en cada fotograma.
- Más de 80 ahorros pequeños de procesador y memoria.
- DLSS más estable y sombras de farolas más suaves.
- Un arreglo para explosiones que podían bloquear la gráfica.
- Trazado de rayos que lee los triángulos de las estructuras de NVIDIA y no reserva una copia de 512 MB (`LARP_RT_NVAPI_NATIVE=0` lo apaga).
- Informes de cierres que señalan mejor dónde falló el juego.

### De DEV a producción

Un cambio pasa a producción cuando rinde igual o mejor en la ruta de pruebas, no se cierra en ninguna pasada y aguanta una partida real larga. La 1.1.5 rinde igual y no se ha cerrado en 7 pasadas completas; **le falta la partida larga**.

## Resultados

FPS reales en carretera / centro de Vice City, sobre una ruta fija, con la gráfica llena a propósito y XeSS 2x. Media de 2 pasadas de cada una, el 31-12-2026.

| | Producción | DEV 1.1.5 | DEV 1.1.5 sin el ahorro de memoria |
|---|---|---|---|
| FPS reales | 21,2 / 20,3 | 21,0 / 20,2 | 21,1 / 20,0 |
| Tirones por pasada | 8 | 8 | 8 |
| VRAM máxima | 5251 MB | 5174 MB | 5223 MB |

El ahorro funciona en la RTX 2060, pero aquí baja el máximo solo unos 50 MB y no quita tirones. Con los ajustes de juego solo hay una pasada de cada una: 35,5 / 30,7 en producción y 33,7 / 30,0 en DEV, insuficiente para concluir nada. El resto está en [mi-pc/LEEME.md](mi-pc/LEEME.md).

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
