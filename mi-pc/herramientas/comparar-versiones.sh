# Produccion, DEV (1.1.2 beta 2) y Continued oficial con PGO, alternadas. Una sola pasada por llamada: la grafica no admite dos a la vez.
# Uso: bash tanda-112.sh calentar|normal|llena prod|dev|ofi NUMERO
cd "$(dirname "$0")"
case "$2" in
 prod) V=(vodka-6gb);;
 dev) V=(vodka-6gb-dev);;
 ofi) V=(vodka-continued-112b2-prueba EXE=vodka-continued.exe);;
 *) echo "version desconocida"; exit 2;;
esac
case "$1" in
 calentar|normal) A=("draw_scale=80%" "texture_detail=1 level down" RESERVA=3000);;
 llena) A=("draw_scale=80%" "texture_detail=default" upscaler_mode=quality RESERVA=6000 LARP_RESOLUTION=2560x1440 LARP_FRAME_GENERATION=2x LARP_FRAME_GENERATOR=xess LARP_XESS_FG=2);;
 *) echo "prueba desconocida"; exit 2;;
esac
rm -f virage/mods/virage.dll
python -I banco2.py "112-$1-$2-$3" "${V[@]}" "${A[@]}"; r=$?
rm -f virage/mods/virage.dll
exit $r
