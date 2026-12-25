# Rosavia SDR

Transceptor de radio en español para **Windows, Android, iPhone y iPad**. Un núcleo en Rust recibe I/Q directamente de un Pluto+ o ADALM-Pluto compatible por red local. Flutter dibuja el espectro, la cascada y el panel de sintonía en rosa claro. La recepción es independiente de SDR Console. La transmisión de voz es experimental y arranca bloqueada.

**[Descargar Rosavia SDR para Windows, Android, iPhone o iPad](https://github.com/donttellmeimcute/rosavia-sdr/releases)**

![Panel del receptor con las marcas de control y de voz](docs/panel.png)

Vista de demostración con señales simuladas. [Ver el panel de móvil](docs/movil.png).

## Escuchar

1. Conecta el dispositivo a la misma red de confianza que el receptor. Detén cualquier otra aplicación que controle el Pluto. La versión actual necesita IIOD clásico por TCP 30431, RX1 I/Q de 12 bits y **6 MS/s**, unos 192 Mbit/s de datos útiles. Conviene Ethernet gigabit o una buena conexión wifi. Rosavia inicia la sesión con la ganancia y la entrada de antena seleccionadas en el equipo.
2. Pulsa **Pluto+**, escribe la IPv4 del receptor y guarda. En iOS permite el acceso a la red local. Toca la frecuencia para introducir MHz con punto o coma. Usa solo señales que tengas autorización para recibir.
3. Pulsa **Escuchar**. Se reconoce automáticamente AM, FM estrecha, FM comercial mono entre 87 y 108 MHz, P25 fase 1, M17, DMR directo, NXDN, YSF, TETRA TMO, TETRA DMO o TETRAPOL UHF. El receptor se inicia sin emitir tonos. **Probar sonido** envía un tono breve a la salida actual del sistema.
4. Para P25 troncalizado, sintoniza un canal de control y deja activado **Seguir llamadas P25**. La aplicación aprende el plan de frecuencias de la señalización válida y usa la separación anunciada entre el canal de control y la voz. El indicador verde sigue la llamada. El marcador rosa conserva la sintonía de partida.
5. Toca el espectro para cambiar la frecuencia inicial con el paso seleccionado. **Detener** cierra el flujo e intenta restaurar los ajustes de recepción anteriores. Si se pierde la conexión o se cierra el proceso de forma abrupta, verifica los ajustes del Pluto antes de reutilizarlo.

El contador **Control** indica bloques de señalización P25 con CRC válido. **Saltos** cuenta las asignaciones seguidas y **Voz** los bloques de audio de 20 ms. Que haya señalización sin audio es normal. La dirección del receptor, la sintonía, el paso, el volumen, el umbral, las memorias y las preferencias de seguimiento y visualización se conservan localmente. La cascada solo permanece en memoria durante la sesión.

## Modo y ancho del canal

En **Modo RX** elige **Auto** o fija la modulación. **Ancho de canal** controla el ancho total del filtro digital, centrado en la sintonía. El cambio se aplica durante la escucha, incluso al seguir una llamada P25. El panel recuerda un valor por modo y marca el ancho en el espectro. El zoom y el paso de sintonía se ajustan por separado.

- **Auto**, AM, FM estrecha y modos digitales admiten **4 a 30 kHz**, con pasos predefinidos que incluyen 6,25, 8 y 12,5 kHz. Un filtro demasiado estrecho puede impedir la sincronización.
- Para FM comercial selecciona ese modo y elige **60 a 200 kHz**. Si quieres que Auto reconozca también FM comercial, deja el ancho en Auto.
- Con **Ancho de canal → Auto** el marcador muestra el canal nominal. Los filtros internos dependen de la etapa de demodulación. La captura del Pluto continúa a 6 MS/s.

## TETRA y TETRAPOL

**TETRA TMO** recibe la bajada y selecciona una ranura de voz tras validar dos tramas consecutivas del mismo canal. Muestra la ranura activa. En modo Auto el receptor también analiza una rama de 25 kHz para TETRA. Si fijas el ancho manualmente, prueba primero con 25 kHz. El indicador de sincronización puede aparecer mientras solo hay señalización.

**TETRAPOL UHF** recibe la bajada. Detecta la polaridad y el código de canal SCR, valida las tramas y distingue el reposo de la señalización. Exige un inicio de llamada que indique voz en claro antes de entregar audio RP-CELP. Si entras con la llamada empezada, espera el siguiente inicio. Prueba primero con ancho Auto. No incluye la variante VHF.

**TETRA DMO** permite recibir y generar voz de grupo directa en claro en el canal A, con ancho nominal de 25 kHz. En TX selecciona TETRA DMO y escribe tu ISSI, GSSI, MCC y MNC. El programa no toma estos datos de la recepción. Es un perfil experimental de banco para carga artificial o conexión conducida con atenuación adecuada. Genera el establecimiento, las tramas de voz y la señalización de ocupación. No comprueba si el canal está libre, no negocia el acceso al medio ni mantiene la reserva de llamada al soltar el botón. El corte del PTT tiene prioridad sobre el envío de una trama de fin. No incluye canal B, repetidores ni pasarelas. TMO y TETRAPOL solo reciben. El seguimiento automático de asignaciones sigue limitado a P25 fase 1.

## Imágenes SSTV

En Windows, pulsa **SSTV** o selecciona **Modo RX → SSTV · Auto** y después **Escuchar**. El modo general **Auto** también detecta imágenes. Empieza antes de la cabecera. Al recibir una imagen puedes ampliarla y guardarla en PNG.

En **TX → Modulación → SSTV · Imagen**, elige la modulación de radio, el formato de imagen y una foto. **Barras de color → Probar sin emitir** permite probar la codificación y recepción sin conectar una radio. Para enviar una sola imagen, configura la frecuencia TX, habilita el PTT y mantén pulsado hasta que termine. El límite de 30 s se mantiene para voz. [Formatos, controles y límites de SSTV](docs/SSTV.md).

## Micrófono y PTT experimental

![Panel de transmisión bloqueado](docs/tx.png)

1. Pulsa **TX**. Rosavia detiene RX mientras el panel está abierto. Al volver intenta reanudar la escucha si estaba activa.
2. **Probar micrófono** mide la entrada predeterminada y permite comprobar el nivel sin abrir TX1. En móvil concede permiso al micrófono. La aplicación no guarda el audio.
3. Para emitir, escribe por separado una frecuencia que tengas autorización para usar. Elige la modulación, tus identificadores y la atenuación. El valor inicial es 60 dB. Un valor mayor reduce el nivel de salida. No es una medida de potencia radiada.
4. Verifica la salida física TX1 y utiliza una carga artificial adecuada para las pruebas. Pulsa **Habilitar PTT**, comprueba la frecuencia y confirma. Mantén pulsado para hablar. Espera a que aparezca **Transmitiendo**. Suelta para parar. El primer audio puede tardar mientras se prepara el flujo.
5. El PTT se interrumpe al soltar, sacar el dedo del botón, perder el foco o interrumpirse la señal de actividad de la interfaz durante 400 ms. La voz se corta a los 30 s y SSTV al completar una imagen. Al cortar se descarta el audio pendiente y la última trama digital puede quedar incompleta. La frecuencia, la habilitación y los identificadores de TX no se guardan.

**No hay transmisión automática.** El panel nunca importa frecuencias, grupos ni identificadores del canal de control o de una llamada recibida. El PTT funciona en modo directo y no se registra en redes troncalizadas.

| Modulación | Recepción y transmisión de voz |
| --- | --- |
| AM | Audio de hasta unos 3,1 kHz, modulación máxima del 80 % |
| FM estrecha | Canales de 12,5 o 25 kHz, desviación máxima de ±2,5 o ±5 kHz |
| P25 fase 1 | TX convencional C4FM, grupo, ID y NAC hexadecimal. Seguimiento troncalizado solo en RX |
| TETRA DMO | Canal A, llamada de grupo en claro, sin infraestructura |
| M17 | Voz Codec2 a 3200 bit/s, indicativo, CAN y destino general |
| DMR simplex | Grupo, ID y código de color. Una ranura activa, sin repetidor |
| NXDN 4800 y 9600 | Llamada de grupo, ID y RAN. EHR a 4800 y EFR a 9600 |
| Yaesu System Fusion | YSF V/D 1, V/D 2 y FR, indicativo y grupo CQ directo |

Los modos digitales son experimentales y solo admiten voz en claro. Algunas variantes necesitan recibir la cabecera completa desde el principio y una señal limpia. FM comercial solo se recibe.

Se necesita IIOD clásico con ad9361-phy y cf-ad9361-dds-core-lpc compatibles. Rosavia envía I/Q a 2,4 MS/s en bloques de 10 ms sin repetición cíclica. Al cerrar intenta apagar el oscilador TX, llevar la atenuación a 89,75 dB y restaurar frecuencia, muestreo y ancho de RF. **Deja TX apagado y el generador DDS desactivado**. Comprueba los ajustes antes de volver a usar otra aplicación. Si se pierde la red, el proceso termina de forma abrupta o el firmware rechaza un ajuste, el programa no puede garantizar el apagado físico. Verifica el equipo.

## Ganancia RX

Pulsa **Escuchar** para consultar los controles de RX1 del Pluto+. El panel **Ganancia RX** aparece debajo de la sintonía. El valor en dB indica la ganancia de la entrada de radio. El volumen del altavoz y el contraste de la cascada tienen controles independientes.

- En **Manual**, mueve el deslizador y suéltalo para aplicar el valor o pulsa **−** y **+** para avanzar un paso. Rosavia consulta los límites del receptor cuando cambia la frecuencia del oscilador y comprueba la lectura después de cada cambio.
- En **AGC lento**, **AGC rápido** o **AGC híbrido**, el receptor ajusta la ganancia. El panel muestra el valor actualizado durante la escucha. Solo se ofrecen los modos que anuncia el equipo.
- Pulsa el icono de **Restaurar ganancia inicial** para deshacer el cambio. El ajuste se aplica a la sesión actual. Al pulsar **Detener**, Rosavia intenta recuperar la configuración inicial si todavía controla la ganancia. Si otro programa cambió el ajuste, Rosavia conserva el cambio que detecta.
- En equipos sin los atributos compatibles de IIOD el panel indica que el control no está disponible. La recepción puede continuar.

## Espectro y cascada

El espectro superior muestra los niveles más recientes y la cascada guarda hasta 30 segundos de actividad. La señal más nueva aparece arriba. Las etiquetas de tiempo se refieren a la duración del flujo recibido. Los niveles son digitales en dBFS y dependen de la ganancia del receptor. No equivalen a una lectura calibrada en dBm.

| Control | Uso |
| --- | --- |
| **+** y **−** del espectro | Amplía desde 1× hasta 16×, de 6 MHz a 375 kHz. También puedes girar la rueda sobre una señal. |
| **Centrar sintonía** | Vuelve a la frecuencia activa después de arrastrar la vista horizontalmente. Desplazar y ampliar mantienen la frecuencia de recepción. |
| Cursor o pulsación larga | Muestra la frecuencia bajo el cursor, su nivel y la antigüedad de la fila. Un toque breve cambia la sintonía según el paso elegido. |
| **Pausar cascada** | Congela la imagen mientras continúan el audio, el seguimiento y la recepción. Al reanudar aparece el historial más reciente. |
| **Ajustar cascada** | Elige Aurora, Océano, Rosa claro o Ámbar. Cambia el historial entre 6, 15 y 30 s. Activa el suavizado o conserva los máximos en una línea ámbar. |
| **Ampliar espectro** | Dedica la pantalla a la gráfica. El mismo botón permite volver al panel. |

Si una señal débil apenas se distingue, aumenta la sensibilidad o reduce el rango de contraste. Para comparar varias señales con la misma escala, desactiva **Nivel de fondo automático** y fija el mínimo. **Restablecer** recupera los ajustes iniciales de la gráfica.

El motor calcula una FFT de 16.384 puntos con ventana Hann cada 20 ms. En cada fila promedia hasta cinco estimaciones de potencia y conserva el máximo de cada grupo de cuatro bins. El resultado contiene 4.096 columnas, unos 1,46 kHz por columna en 6 MHz. Al cambiar de frecuencia central, la aplicación inicia un historial nuevo para mantener alineadas las señales.

## Memorias y audio

- Abre el icono **Memorias** en la parte superior para guardar la frecuencia inicial con un nombre. Durante una llamada P25 se guarda el canal de control. Toca una memoria para volver a ella.
- **Silenciamiento AM / FM** mantiene el audio analógico cerrado cuando el nivel cae por debajo del umbral. El extremo izquierdo lo desactiva. El seguimiento P25 funciona independientemente de este ajuste.
- Los botones **+** y **−** junto a la frecuencia ajustan la sintonía. Los del espectro solo cambian el zoom.

## Alcance

- P25 fase 1 FDMA con voz IMBE y seguimiento de una llamada de grupo a la vez. Se descartan anuncios de datos y canales vecinos. La reproducción digital espera confirmación de voz en claro. No se descifran llamadas.
- Cuando ambas portadoras caben en la ventana útil de 5,1 MHz se demodulan en paralelo. Si no caben, el oscilador de recepción cambia de frecuencia y regresa al terminar o al agotarse el tiempo de espera. En ese intervalo pueden perderse otras asignaciones. Se ignoran saltos mayores de 50 MHz y canales sin plan identificado.
- Quedan fuera P25 fase 2, D-STAR, dPMR, ProVoice y X2-TDMA. Tampoco se siguen llamadas privadas ni se exploran todas las bandas. La clasificación analógica es heurística. Con señal débil o un formato no reconocido puede haber ruido o silencio. La reproducción es mono a 8 kHz, optimizada para voz.
- En iPhone y iPad, pulsa **Escuchar** antes de cambiar de app o bloquear la pantalla. La recepción continúa mientras haya conexión al Pluto. Vuelve a Rosavia y pulsa **Detener** para terminar. En Android la recepción se detiene al pasar a segundo plano. La transmisión se corta al perder el foco. La aplicación requiere una radio externa. La frecuencia que admite cada equipo depende de su configuración.

## Compilar

Usa Flutter 3.44.1, Rust 1.100.1 y las herramientas nativas de cada plataforma. La versión de Rust se elige por comando. El núcleo y las dependencias se compilan desde el código fuente.

Se necesitan Python 3 y curl. La primera compilación obtiene el código de referencia de voz [ETSI EN 300 395-2](https://www.etsi.org/deliver/etsi_en/300300_300399/30039502/01.03.01_60/en_30039502v010301p0.zip) y verifica su SHA-256. Para prepararlo sin conexión ejecuta `python tool/codec.py ruta/al/archivo.zip` desde la raíz del repositorio. Los archivos generados en `core/native/etsi` quedan fuera de Git.

Para Windows x64, abre PowerShell con Visual Studio Build Tools 2022, el SDK de Windows y clang-cl. Se busca clang-cl en el NDK 28.2.13676358, en PATH o en la ruta indicada por ROSAVIA_CLANG_CL.

```powershell
rustup toolchain install 1.100.1 --profile minimal
.\tool\build.ps1 windows
```

Distribuye juntos todos los archivos de `build/windows/x64/runner/Release`. Para Android ARM64 se requiere Android 9 o posterior, SDK de Android y NDK 28.2.13676358. El APK de prueba utiliza la clave de depuración local y no está preparado para Google Play.

```powershell
rustup target add --toolchain 1.100.1 aarch64-linux-android
.\tool\build.ps1 android
```

En macOS con Xcode y Flutter para iOS, genera una aplicación universal sin firma. Para instalarla en un dispositivo hace falta firmarla con un equipo de desarrollo propio desde Xcode. El flujo [iPhone y iPad](../../actions/workflows/ios.yml) también comprueba la compilación y los símbolos de Rust. No requiere certificados para compilar.

```sh
rustup toolchain install 1.100.1 --profile minimal --target aarch64-apple-ios
bash tool/build_ios.sh
```

## Pruebas

```sh
flutter pub get
flutter analyze
flutter test
cargo +1.100.1 test --manifest-path core/Cargo.toml --lib --release --locked
```

Las pruebas de Rust generan señales digitales sintéticas y comprueban la recuperación de voz en Auto a 6 MS/s. Un servidor IIOD simulado verifica el orden de las órdenes y el corte del PTT. Las pruebas de Flutter sustituyen la radio y el micrófono. Falta validar TX en banco, medir la señal de RF y comprobar la interoperabilidad con otras radios.

El ejemplo `check_iq` acepta rutas a vectores CU8 de 48 kHz y cuenta las muestras sin reproducir audio. El ejemplo `receiver` recibe IPv4, frecuencia en Hz y duración en segundos. Este último sí controla la radio y solo activa la salida de audio al añadir `--audio`.

## Componentes

La demodulación y el seguimiento están en `core/src`. Se utilizan [sdr-p25](https://crates.io/crates/sdr-p25) para las tramas y el códec, [RustFFT](https://crates.io/crates/rustfft) para el espectro, [CPAL](https://crates.io/crates/cpal) para el audio y [Flutter](https://flutter.dev/) para la interfaz. Las dependencias conservan sus licencias respectivas.


La voz digital utiliza [Codec2](https://crates.io/crates/codec2/0.3.1), [m17core](https://crates.io/crates/m17core/0.1.0) y [blip25-vocoder](https://crates.io/crates/blip25-vocoder/1.3.0). El autor de este último declara su uso para investigación y enseñanza. Consulta su [aviso de patentes](notices/blip25-PATENT_NOTICE.md) y los [avisos de terceros](notices/Rust.txt) antes de distribuir o utilizar el códec. Los paquetes incluyen estos archivos en los recursos de Flutter.

Las referencias técnicas incluyen [ETSI TS 102 361-1](https://www.etsi.org/deliver/etsi_ts/102300_102399/10236101/02.07.01_60/ts_10236101v020701p.pdf), [NXDN TS 1-A](https://www.qsl.net/kb9mwr/projects/dv/nxdn/NXDN-TS-1-A_v0103.pdf) y [Yaesu Amateur Radio Digital Standards](https://www.yaesu.com/Files/DFDF4D53-1B78-7375-E6C7A6E4B192BE13/Yaesu_Amateur%20Radio%20Digital%20Specs_1V02_EN-GB.pdf).


### Dependencias de TETRA y TETRAPOL

El núcleo Rust usa adaptadores nativos en `core/native`. Incluyen partes de [osmo-tetra](https://github.com/osmocom/osmo-tetra/tree/e0f1dc95be43e7531f029a636d76e7e6eabca4fc) para las ráfagas y los códigos de canal, [tetrapol-kit](https://github.com/TenGbps/tetrapol-kit/tree/8378fec8d0e8555c8604714e78f177e2e728db99) para las tramas UHF y [tetrapol-rpcelp](https://github.com/Parnoud/tetrapol-rpcelp/tree/143617d17e70c36b03ba996e2a544db87f3bff30) para la síntesis. Las licencias y los avisos se incluyen en [notices](notices). Los ajustes de portabilidad, los límites de acceso y la separación del estado de los códecs están en los fuentes y en `tool/codec.py`.

La implementación directa se basa en [ETSI EN 300 396-2](https://www.etsi.org/deliver/etsi_en/300300_300399/30039602/01.04.01_60/en_30039602v010401p.pdf) y [ETSI EN 300 396-3](https://www.etsi.org/deliver/etsi_en/300300_300399/30039603/01.04.01_60/en_30039603v010401p.pdf). Las pruebas de bucle interno no certifican conformidad ni compatibilidad con un terminal comercial.

## Satélites en iPhone y iPad

En **Satélites y pases**, elige un satélite o busca por NORAD. Toca **Mi ubicación** o introduce latitud y longitud en grados decimales (oeste y sur negativos). La posición se calcula localmente. Se actualiza al desplazarte con la app abierta y en segundo plano se usa la última lectura. Los pases son geométricos, en hora local y sobre el horizonte ideal. El terreno y los datos antiguos pueden reducir la precisión.

Elige una bajada o sintoniza manualmente en el receptor. Activa **Corregir Doppler en RX** para ajustar el mezclador digital una vez por segundo. Vuelve al panel, selecciona el modo y pulsa **Escuchar**. Desactiva la corrección cuando termines. No se modifica la transmisión.

El motor SGP4 de Rosa Orbit usa satellite.js 6.0.1 (MIT, ver notices/SatelliteLicense.txt). Las órbitas se consultan por número NORAD en [CelesTrak](https://celestrak.org/) sin enviar coordenadas. La selección de frecuencias de [SatNOGS DB](https://db.satnogs.org/about/) y sus colaboradores se distribuye bajo [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Se filtraron las bajadas de radioaficionado y se conservaron identificador, descripción y frecuencia inferior.
