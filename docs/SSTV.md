# Rosavia SDR · SSTV

## Prueba sin radio

Abre Rosavia. Pulsa **TX** y selecciona **SSTV · Imagen** en Modulación. Elige **Barras de color** o **Elegir imagen** y pulsa **Probar sin emitir**. No hace falta introducir una frecuencia. Rosavia genera la señal en memoria y reconstruye la imagen con su propio receptor. Esta prueba no abre el micrófono ni TX1.

En iPhone y iPad, permite el acceso a la red local para conectar con el Pluto+. Usa **Modo RX → SSTV · Auto** si no ves el acceso directo en la barra. Puedes abrir imágenes con el selector de Archivos. Para conservar una recepción, toca **Guardar o compartir PNG** y elige **Guardar en Archivos**. Si la imagen que quieres enviar está en Fotos, puedes guardarla primero en Archivos desde el menú Compartir de Fotos.

## Recepción automática

1. Conecta el Pluto+ por red y selecciona la frecuencia que quieres recibir. El intervalo de Rosavia sigue siendo de 70 a 6000 MHz y depende del equipo. No se ha añadido recepción directa de HF.
2. Pulsa **SSTV** en la barra superior o selecciona **Modo RX → SSTV · Auto**. Deja **Ancho de canal** en **Auto** para empezar. Pulsa **Escuchar** antes de la cabecera de la imagen.
3. El programa busca FM, AM, USB y LSB en la frecuencia sintonizada. **Auto** general también detecta SSTV. En AM y FM estrecha fijas solo se analiza la modulación seleccionada. La detección funciona incluso al silenciar el altavoz.
4. La imagen aparece por líneas. **Ampliar** muestra una captura del momento. **Guardar PNG** permite conservarla incluso incompleta. Guarda antes de la próxima cabecera o de cerrar la aplicación. La imagen más reciente se conserva en memoria.

La detección automática identifica el formato por su cabecera. No recorre frecuencias. Si sintonizas tarde, espera el inicio de la imagen siguiente. Ruido, pérdida de muestras, errores de sintonía y diferencias de reloj pueden distorsionar los colores o la inclinación. AVT carece de sincronismos por línea y es especialmente sensible a la deriva.

## Envío por el Pluto+

1. Abre **TX → Modulación → SSTV · Imagen**. Al entrar, Rosavia detiene la recepción.
2. Elige la portadora que espera el receptor. Se ofrecen FM de 12,5 o 25 kHz, AM, USB y LSB. Elige también el formato de imagen. El cuadro muestra la duración con la cabecera.
3. Carga una imagen JPG, PNG, WebP o BMP. Se ajusta al cuadro sin recortarla. Comprueba el resultado mediante **Probar sin emitir**.
4. Para transmitir, introduce una frecuencia autorizada, revisa la atenuación y comprueba la salida TX1. Para pruebas usa una carga artificial adecuada. Respeta el ciclo de trabajo de tu equipo.
5. Pulsa **Habilitar PTT**, confirma los datos y **mantén pulsado para enviar**. Suelta para interrumpir. El envío termina tras una imagen y vuelve a bloquearse. La pérdida de foco o de actividad de la interfaz también interrumpe el envío. No hay repetición automática.

## Catálogo de recepción y transmisión

Hay 79 entradas de SSTV analógica y sus variantes, incluida FAX480. Algunas variantes son históricas o experimentales. Los tiempos y resoluciones pueden variar entre programas.

| Familia | Formatos |
| --- | --- |
| Robot | 12, 24, 36, 72 y blanco y negro 8, 12, 24, 36 |
| Martin | M1, M2, M3, M4 |
| Scottie | S1, S2, DX, S3, S4 |
| PD | 50, 90, 120, 160, 180, 240, 290, 120W |
| Pasokon | P3, P5, P7 |
| Wraase SC1 | 24, 48, 48Q, 96 |
| Wraase SC2 | 30, 60, 120, 180 |
| MP | 73, 115, 140, 175 |
| MR | 73, 90, 115, 140, 175 |
| ML | 180, 240, 280, 320 |
| Banda estrecha | MP73-N, MP110-N, MP140-N, MC110-N, MC140-N, MC180-N |
| AVT | 24, 90, 94, 188 y 125 B/N. Cada uno admite normal, N, QRM y N+QRM |
| Otros | MSCAN TV-1, MSCAN TV-2, JB60 y FAX480 |

No se incluyen todos los formatos experimentales o propietarios, por ejemplo Martin HQ y Kenwood FAST FM. Tampoco se incluye SSTV digital por DRM. El código VIS 76 se distingue entre Scottie DX y AVT 188 por el inicio del contador AVT. Se emplea la escala de vídeo de rango limitado para YCrCb. Los emisores que usan rango completo pueden mostrar diferencias de contraste.

## Voz FM de Rosavia

En **TX → FM estrecha → Probar micrófono**, observa la barra y la desviación de pico en Hz mientras hablas. Se calcula con el audio filtrado que utilizaría el modulador. Es una estimación digital y no mide la salida de radio. Si marca cero al hablar, comprueba el dispositivo de entrada predeterminado de Windows. La prueba no abre TX1.

Rosavia configura el generador DDS antes de abrir el flujo de datos I/Q. Se evita así que una escritura posterior al arranque seleccione ceros en el conversor del Pluto+. El PTT de voz conserva el límite de 30 segundos. Estos cambios son de la aplicación y no alteran el firmware ni el micrófono integrado de un radio portátil.

## Referencias técnicas

Los tiempos base se contrastaron con la [propuesta de JL Barber](https://www.classicsstv.com/downloads/daytonpaper.pdf). El [manual de SSTV de OK2MNM](https://www.sstv-handbook.com/download/sstv-handbook.pdf) describe las familias históricas y la identificación de banda estrecha. El [catálogo de QSSTV Experimental](https://jbdubbs.github.io/QSSTV-Experimental/pages/sstv-modes.html) documenta las variantes adicionales. El orden de configuración de TX tiene en cuenta el [controlador cf_axi_dds de Analog Devices](https://github.com/analogdevicesinc/linux/blob/main/drivers/iio/frequency/cf_axi_dds.c).
