# Vodka 6GB

Versión personal y no oficial de Vodka 0.9.2 (de skuza y colaboradores) para una RTX 2060 de 6 GB, con un Ryzen 5 3600X y 32 GB de RAM.
Mantiene la licencia GPL-3.0 del original (`LICENSE`) y la autoría de cada arreglo.

## Qué cambia

- **Código:** 20 arreglos sobre la 0.9.2, casi todos de Vodka Continued y pensados para memoria y tirones. Lista: `git log v0.9.2..52860acf`.
- **Ajustes:** `ajustes/settings.ini` son los actuales y `ajustes/settings-version-inicial.ini` los primeros.
- **Launcher:** `ajustes/launcher-vodka-6gb.json` son las opciones de la entrada en Americas Launcher.

## Medidas del 25-12-2026

Ruta fija de VIrage, sin generación de fotogramas. FPS en carretera / centro de Vice City.

| Prueba | FPS | Decisión |
|---|---|---|
| Vodka 0.9.2 | 39,7 / 32,9 | referencia |
| Vodka 6GB, ajustes iniciales | 39,0 / 31,6 | empata con la 0.9.2 |
| Distancia 80 % + texturas un nivel mejores | 36,0 / 30,6 | **aplicado**: mejor imagen |
| DLSS INT8 | 37,4 / 32,1 | quitado |
| DLSS Equilibrado | 37,3 / 30,5 | descartado: apenas se nota |
| `LARP_COPY_SLAB_BUDGET` | 39,5 / 33,0 | sin efecto |

- PGO: la compilación se atascó al enlazar. Descartado.
- XeSS 2x mantuvo unos 30 FPS reales y 60 en pantalla. FSR no llegó a generar fotogramas, así que no se pudo comparar.
- Sin comprobar: si los 20 arreglos reducen los tirones con la memoria de vídeo llena.

## Partidas reales

Rutas distintas en cada una, así que la comparación es orientativa.

| Partida | Juego | FPS reales | Tirones por hora |
|---|---|---|---|
| 25-12, tarde: ajustes iniciales + DLSS INT8 | 48 min | 25,3 | 1499 |
| 25-12, noche: ajustes actuales | 34 min | 26,3 | 582 |
| 25/26-12, madrugada: ajustes actuales y PC sin programas de fondo | 91 min | 25,3 | 374 |

En la última, los primeros 80 minutos de sesión tuvieron unos 2 tirones por minuto y el resto unos 13. Al final, la memoria de vídeo va al límite del presupuesto que da Windows (unos 5,05 GB).

## Americas Launcher

`launcher/enlazar-launcher.ps1` enlaza una entrada propia llamada «Vodka 6GB» con este repositorio y le pone las órdenes de compilación correctas. Guarda una copia de lo que cambia y no toca partidas ni ajustes. Con el juego y el launcher cerrados:

```powershell
pwsh -File enlazar-launcher.ps1 -Launcher "carpeta de AmericasLauncher.exe"
```

## Herramientas

- `grabar-sesion.ps1`: espera a que se abra el juego y graba los datos de la sesión.
- `analizar.py REGISTRO`: resume FPS, tirones y memoria de una sesión.
- `banco2.py ETIQUETA PORT [ajuste=valor]`: prueba automática. Necesita VIrage 0.7.3 en `virage/` junto al script y la variable `VODKA_JUEGO` con la ruta del ejecutable del juego.
- `resultados.py [etiquetas]`: tabla con los resultados de las pruebas.
- `instalar-version.ps1`: instala una compilación propia sin tocar la 0.9.2.

## Qué no se guarda aquí

Partidas, archivos del juego, registros de sesiones, compilaciones ni VIrage.
