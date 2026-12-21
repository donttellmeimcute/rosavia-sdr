# Rosavia SDR

Receptor de radio en español para **Windows, Android, iPhone y iPad**. Un núcleo en Rust recibe I/Q directamente de un Pluto+ o ADALM-Pluto compatible por red local. Flutter dibuja el espectro, la cascada y el panel de sintonía en rosa claro. Solo recepción. Sin SDR Console, servidor en el PC, cable de audio virtual ni grabaciones.

**[Descargar Rosavia SDR para Windows, Android, iPhone o iPad](https://github.com/donttellmeimcute/rosavia-sdr/releases)**

![Panel del receptor con las marcas de control y de voz](docs/panel.png)

Vista de demostración con señales simuladas. [Ver el panel de móvil](docs/movil.png).

## Escuchar

1. Conecta el dispositivo a la misma red de confianza que el receptor. Detén cualquier otra aplicación que controle el Pluto. La versión actual necesita IIOD clásico por TCP 30431, RX1 I/Q de 12 bits y **6 MS/s**, unos 192 Mbit/s de datos útiles. Conviene Ethernet gigabit o una buena conexión wifi. Conserva la ganancia y la entrada de antena seleccionadas en el equipo.
2. Pulsa **Pluto+**, escribe la IPv4 del receptor y guarda. En iOS permite el acceso a la red local. Toca la frecuencia para introducir MHz con punto o coma. Usa solo señales que tengas autorización para recibir.
3. Pulsa **Escuchar**. Se reconoce automáticamente AM, FM estrecha, FM comercial mono entre 87 y 108 MHz o P25 fase 1. El receptor se inicia sin emitir tonos. **Probar sonido** envía un tono breve a la salida actual del sistema.
4. Para P25 troncalizado, sintoniza un canal de control y deja activado **Seguir llamadas P25**. La aplicación aprende el plan de frecuencias de la señalización válida y usa la separación anunciada entre el canal de control y la voz. El indicador verde sigue la llamada. El marcador rosa conserva la sintonía de partida.
5. Toca el espectro para cambiar la frecuencia inicial con el paso seleccionado. **Detener** cierra el flujo e intenta restaurar los ajustes de recepción anteriores. Si se pierde la conexión o se cierra el proceso de forma abrupta, verifica los ajustes del Pluto antes de reutilizarlo.

El contador **Control** indica bloques de señalización P25 con CRC válido. **Saltos** cuenta las asignaciones seguidas y **Voz** los bloques de audio de 20 ms. Que haya señalización sin audio es normal. Se guardan en el dispositivo únicamente la dirección, la sintonía inicial, el volumen y la preferencia de seguimiento.

## Alcance de la primera versión

- P25 fase 1 FDMA con voz IMBE y seguimiento de una llamada de grupo a la vez. Se descartan anuncios de datos y canales vecinos. La reproducción digital espera confirmación de voz en claro. No se descifran llamadas.
- Cuando ambas portadoras caben en la ventana útil de 5,1 MHz se demodulan en paralelo. Si no caben, el oscilador de recepción cambia de frecuencia y regresa al terminar o al agotarse el tiempo de espera. En ese intervalo pueden perderse otras asignaciones. Se ignoran saltos mayores de 50 MHz y canales sin plan identificado.
- No hay voz P25 fase 2, seguimiento de llamadas privadas, búsqueda de todas las bandas ni decodificación de otros protocolos digitales en esta versión. La clasificación analógica es heurística. Con señal débil o un formato no reconocido puede haber ruido o silencio. La reproducción es mono a 8 kHz, optimizada para voz.
- En móvil se detiene al pasar a segundo plano. La aplicación requiere una radio externa. La frecuencia que admite cada equipo depende de su configuración.

## Compilar

Usa Flutter 3.44.1, Rust 1.100.1 y las herramientas nativas de cada plataforma. La versión de Rust se elige por comando. El núcleo y las dependencias se compilan desde el código fuente.

Para Windows x64, abre PowerShell con Visual Studio Build Tools 2022 y el SDK de Windows instalados.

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

El ejemplo `check_iq` acepta rutas a vectores CU8 de 48 kHz y cuenta las muestras sin reproducir audio. El ejemplo `receiver` recibe IPv4, frecuencia en Hz y duración en segundos. Este último sí controla la radio y solo activa la salida de audio al añadir `--audio`.

## Componentes

La demodulación y el seguimiento están en `core/src`. Se utilizan [sdr-p25](https://crates.io/crates/sdr-p25) para las tramas y el códec, [RustFFT](https://crates.io/crates/rustfft) para el espectro, [CPAL](https://crates.io/crates/cpal) para el audio y [Flutter](https://flutter.dev/) para la interfaz. Las dependencias conservan sus licencias respectivas.
