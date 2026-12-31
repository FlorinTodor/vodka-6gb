# Ajustes, herramientas y medidas

## Ajustes que se usan

Los mismos en producción y en DEV. Están en `ajustes/`: `settings.ini` va en la carpeta de datos del juego y `launcher-vodka-6gb.json` son las opciones de Americas Launcher.

| Ajuste | Valor |
|---|---|
| Resolución | 1920x1080 |
| DLSS | Rendimiento |
| Generación de fotogramas | XeSS 2x |
| Límite | 30 FPS reales |
| Distancia de dibujado | 80 % |
| Texturas | Un nivel por debajo del máximo |
| Reserva de memoria del juego | 3000 MB; en la primera partida no evitó los tirones |

## Partidas reales

Cada una por zonas distintas, así que la comparación es orientativa. Todas con producción; las tres primeras con 3400 MB de reserva y la última con 3000.

| Partida | Juego | FPS reales | Tirones por hora |
|---|---|---|---|
| 25-12, tarde: primeros ajustes | 48 min | 25,3 | 1499 |
| 25-12, noche: ajustes actuales | 34 min | 26,3 | 582 |
| 26-12, madrugada: ajustes actuales, sin programas de fondo | 91 min | 25,3 | 374 |
| 26-12, tarde: reserva de 3000 MB | 52 min | 25,1 | 650 |

## Qué se sabe de los tirones

Las rachas coinciden con que el juego pida más memoria gráfica de la que Windows le deja, unos 5,05 GB de los 6. En las partidas largas pasa al cabo de un rato: en la de madrugada, 2 por minuto durante 80 minutos y 13 después. En la de 3000 MB, 174 tirones en los primeros 50 minutos y 389 en los 10 últimos. Llenando la gráfica a propósito salen igual en producción, en DEV 1.1.5 y en la Continued oficial 1.1.2 Beta 2.

## Descartado, para no repetirlo

- **DLSS INT8:** de 2 a 6 % más lento.
- **DLSS Equilibrado:** 6 % más lento y apenas se nota.
- **PGO:** la compilación propia se atasca al enlazar. La oficial, que sí lo lleva, da un 2 % más en el centro y nada en carretera.
- **`LARP_COPY_SLAB_BUDGET`:** sin efecto.
- **Ahorro de memoria en trazado de rayos (`LARP_RT_NVAPI_NATIVE`, 1.1.5):** funciona, pero con la gráfica llena deja los mismos FPS y tirones.
- **Cerrar programas de fondo:** no da más FPS en este PC.

## Herramientas

| Archivo | Para qué |
|---|---|
| `herramientas/instalar-version.ps1` | Compila e instala una versión sin tocar las demás |
| `herramientas/grabar-sesion.ps1` | Espera al juego y graba los datos de la partida |
| `herramientas/analizar.py` | Resume FPS, tirones y memoria de una grabación |
| `herramientas/banco2.py` | Prueba automática en una ruta fija, sin usar partidas |
| `herramientas/resultados.py` | Tabla con los resultados de esas pruebas |
| `herramientas/comparar-versiones.sh` | Una pasada de producción, DEV o la oficial, normal o con la gráfica llena |
| `launcher/enlazar-launcher.ps1` | Enlaza la entrada de Americas Launcher con este repositorio |
| `launcher/anadir-desarrollo.ps1` | Añade la entrada «Vodka 6GB DEV» |

`banco2.py` necesita VIrage 0.7.3 en una carpeta `virage` junto al script y la variable `VODKA_JUEGO` con la ruta del ejecutable del juego. Los scripts del launcher se usan con el juego y el launcher cerrados, y guardan una copia de lo que cambian.

## Qué no se guarda aquí

Partidas, archivos del juego, grabaciones, programas compilados ni VIrage.
