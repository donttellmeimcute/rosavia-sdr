import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show AppExitResponse, FontFeature;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel, PlatformException;
import 'package:shared_preferences/shared_preferences.dart';
import 'radio.dart';
import 'scope.dart';
import 'spectrum.dart';
import 'waterfall.dart';
import 'memories.dart';
import 'gain.dart';
import 'transmit.dart';
import 'sstv.dart';
import 'satellites.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final prefs = await SharedPreferences.getInstance();
  if (Platform.isWindows && !prefs.containsKey('ip')) {
    final local = File.fromUri(
      File(
        Platform.resolvedExecutable,
      ).parent.uri.resolve('receptor.local.json'),
    );
    if (local.existsSync()) {
      try {
        final config = jsonDecode(await local.readAsString());
        if (addressOf(config['ip']) != null && hzOf(config['mhz']) != null) {
          await prefs.setString('ip', config['ip']);
          await prefs.setInt('hz', hzOf(config['mhz'])!);
        }
      } catch (_) {}
    }
  }
  runApp(Rosavia(PlutoRadio(), prefs));
}

class Rosavia extends StatelessWidget {
  final Receiver radio;
  final SharedPreferences prefs;
  const Rosavia(this.radio, this.prefs, {super.key});
  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Rosavia SDR',
    debugShowCheckedModeBanner: false,
    theme: ThemeData(
      useMaterial3: true,
      brightness: Brightness.light,
      colorScheme: ColorScheme.fromSeed(
        seedColor: rose,
        primary: rose,
        onSurface: ink,
        surface: Colors.white,
      ),
      scaffoldBackgroundColor: const Color(0xfffff5f9),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: const Color(0xfffff8fb),
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(14),
          borderSide: const BorderSide(color: edge),
        ),
      ),
      sliderTheme: const SliderThemeData(
        trackHeight: 5,
        thumbShape: RoundSliderThumbShape(enabledThumbRadius: 8),
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          backgroundColor: rose,
          foregroundColor: Colors.white,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(16),
          ),
          minimumSize: const Size(44, 50),
        ),
      ),
    ),
    home: Console(radio, prefs),
  );
}

class Console extends StatefulWidget {
  final Receiver radio;
  final SharedPreferences prefs;
  const Console(this.radio, this.prefs, {super.key});
  @override
  State<Console> createState() => _ConsoleState();
}

class _ConsoleState extends State<Console> {
  late final AppLifecycleListener lifecycle;
  late String ip = widget.prefs.getString('ip') ?? '192.168.2.1';
  late int hz = widget.prefs.getInt('hz') ?? 100000000;
  late int threshold = (widget.prefs.getInt('sql') ?? -120).clamp(-120, -10);
  late int volume = widget.prefs.getInt('volume') ?? 35;
  late bool follow = widget.prefs.getBool('follow') ?? true;
  bool mute = false, busy = false, stopping = false;
  static const steps = [
    100,
    500,
    1000,
    2500,
    5000,
    6250,
    10000,
    12500,
    25000,
    50000,
    100000,
    1000000,
  ];
  late int step = steps.contains(widget.prefs.getInt('step'))
      ? widget.prefs.getInt('step')!
      : 12500;
  static const rxModes = [
    'Auto',
    'AM',
    'FM estrecha',
    'FM comercial',
    'P25',
    'M17',
    'DMR',
    'NXDN 4800',
    'NXDN 9600',
    'YSF',
    'TETRA TMO',
    'TETRAPOL UHF',
    'TETRA DMO',
    'SSTV · Auto',
  ];
  static const narrow = [
    0,
    4000,
    5000,
    6000,
    6250,
    7500,
    8000,
    9000,
    10000,
    12000,
    12500,
    15000,
    16000,
    20000,
    25000,
    30000,
  ];
  static const broad = [
    0,
    60000,
    80000,
    100000,
    120000,
    150000,
    180000,
    200000,
  ];
  late int rxMode = (widget.prefs.getInt('rxMode') ?? 0).clamp(
    0,
    rxModes.length - 1,
  );
  List<int> get widths => rxMode == 3 ? broad : narrow;
  int get viewWidth => width > 0
      ? width
      : rxMode == 3
      ? 200000
      : rxMode == 7
      ? 6250
      : rxMode == 10 || rxMode == 12
      ? 25000
      : 12500;
  int savedWidth() => widths.contains(widget.prefs.getInt('bw.$rxMode'))
      ? widget.prefs.getInt('bw.$rxMode')!
      : 0;
  late int width = savedWidth();
  bool txPage = false;
  bool expanded = false;
  late final satellite = SatelliteTracker(widget.prefs, (offset) {
    final radio = widget.radio;
    if (radio is PlutoRadio) radio.doppler(offset);
  });
  Timer? timer;
  Map<String, dynamic> report = {};
  SstvFrame? picture;
  Widget sstv() => card(
    SstvReception(
      frame: picture,
      live: busy && mode == 'SSTV · Recibiendo imagen' && picture?.hz == hz,
    ),
  );
  late final scope = Spectrum(ScopeSettings.load(widget.prefs));
  int get tuned => report['hz'] ?? hz;
  int get center =>
      report['center'] ?? (hz + 1200000).clamp(70000000, 6000000000);
  String get mode => report['mode'] ?? 'Listo para conectar';
  String get detail {
    if (report['audioError'] is String) return report['audioError'] as String;
    if (stopping) return 'Liberando el receptor…';
    if (report['error'] == true) {
      return 'Comprueba la conexión y vuelve a intentarlo.';
    }
    if (!busy) {
      return 'Conecta el Pluto+ a tu red y elige la frecuencia de inicio.';
    }
    if (mode.startsWith('SSTV')) {
      return mode.contains('Esperando')
          ? 'Detección automática en la frecuencia sintonizada.'
          : 'La imagen se actualiza línea a línea.';
    }
    if (mode.contains('protegida')) {
      return 'El audio protegido permanece en silencio.';
    }
    if (mode.startsWith('TETRAPOL') && (report['scr'] ?? -1) >= 0) {
      return "UHF · SCR ${report['scr']}. ${mode.contains('sin confirmar') ? 'Se espera el inicio de una llamada en claro.' : 'Recepción de bajada.'}";
    }
    if (mode.startsWith('TETRA TMO') && (report['slot'] ?? 0) > 0) {
      return "Ranura ${report['slot']} · Selección automática de voz TMO.";
    }
    if (mode.startsWith('TETRA DMO')) {
      return 'Canal A · Comunicación directa de grupo.';
    }
    if (mode.contains('TDMA')) {
      return 'Se detectó fase 2. Esta versión reproduce P25 fase 1.';
    }
    if (tuned != hz) {
      return 'Control en ${mhz(hz)} MHz. Vuelta automática al terminar.';
    }
    if (mode.contains('control')) {
      return follow
          ? 'Esperando una asignación de voz en claro.'
          : 'Seguimiento pausado. Solo se recibe el canal de control.';
    }
    if (report['squelched'] == true) {
      return 'Señal por debajo del umbral de $threshold dBFS.';
    }
    if (mode.contains('Buscando')) {
      return 'Se abrirá el audio cuando se reconozca una señal.';
    }
    return 'Recepción directa desde el Pluto+ por red local.';
  }

  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onPause: () {
        if (defaultTargetPlatform == TargetPlatform.iOS) {
          // Rust mantiene el audio. Solo detenemos el refresco del espectro.
          if (!stopping) timer?.cancel();
        } else if (!Platform.isWindows) {
          stop();
        }
      },
      onResume: () {
        if (defaultTargetPlatform == TargetPlatform.iOS && busy) {
          refresh();
          if (busy) startRefresh();
        }
      },
      onExitRequested: () async {
        if (txPage) {
          widget.radio.ptt(false);
          for (
            int i = 0;
            i < 50 && widget.radio.read()['running'] == true;
            i++
          ) {
            await Future.delayed(const Duration(milliseconds: 100));
          }
        }
        stop();
        for (int i = 0; i < 60 && busy; i++) {
          await Future.delayed(const Duration(milliseconds: 100));
        }
        return AppExitResponse.exit;
      },
    );
  }

  @override
  void dispose() {
    timer?.cancel();
    lifecycle.dispose();
    if (Platform.isIOS) satellite.dispose();
    widget.radio.dispose();
    super.dispose();
  }

  void apply() {
    widget.radio.filter(rxMode, width);
    widget.radio.squelch(threshold);
    widget.radio.set(hz, mute ? 0 : volume, follow);
  }

  void tune(int next) {
    if (next < 70000000 || next > 6000000000) return;
    if (Platform.isIOS) satellite.setFrequency(next);
    setState(() {
      hz = next;
      scope.reset();
      report = {if (busy) 'mode': 'Sintonizando…'};
    });
    widget.prefs.setInt('hz', hz);
    apply();
  }

  void startRefresh() {
    if (timer?.isActive == true) return;
    timer = Timer.periodic(const Duration(milliseconds: 60), (_) => refresh());
  }

  void refresh() {
    final data = widget.radio.read();
    if (!mounted || data.isEmpty) return;
    if (data['running'] == true && data['base'] != null && data['base'] != hz) {
      return;
    }
    if (data['seq'] != null &&
        data['seq'] == report['seq'] &&
        data['running'] == true) {
      return;
    }
    setState(() {
      picture = widget.radio.image(picture?.seq ?? 0) ?? picture;
      busy = data['running'] == true;
      if (!busy) {
        stopping = false;
        timer?.cancel();
        scope.reset();
      }
      scope.channelWidth = data['width'] ?? viewWidth;
      final b = data['bins'];
      if (b is List && b.isNotEmpty) {
        scope.push(
          b,
          data['seq'] ?? scope.sequence + 1,
          data['center'] ?? center,
          data['hz'] ?? hz,
        );
      }
      report = data;
    });
  }

  bool preparingAudio = false;

  Future<void> start() async {
    if (preparingAudio || busy || txPage) return;
    if (addressOf(ip) == null) {
      edit(address: true);
      return;
    }
    if (defaultTargetPlatform == TargetPlatform.iOS) {
      preparingAudio = true;
      try {
        await const MethodChannel(
          'rosavia/audio',
        ).invokeMethod<void>('playback');
      } on PlatformException catch (e) {
        if (!mounted) return;
        setState(() {
          report = {
            'error': true,
            'mode': 'No se pudo activar el audio',
            'audioError': e.message ?? 'Revisa la salida de audio de iOS.',
          };
        });
        return;
      } finally {
        preparingAudio = false;
      }
      if (!mounted ||
          txPage ||
          WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed) {
        return;
      }
    }
    apply();
    if (!widget.radio.start(addressOf(ip)!, hz)) {
      setState(() {
        report = {'mode': 'El receptor está ocupado', 'error': true};
      });
      return;
    }
    startRefresh();
    setState(() {
      busy = true;
      scope.reset();
      report = {'mode': 'Conectando…'};
    });
  }

  void stop() {
    if (!busy || stopping) return;
    widget.radio.stop();
    setState(() {
      stopping = true;
    });
  }

  Future<void> edit({bool address = false}) async {
    final key = GlobalKey<FormState>();
    String value = address ? ip : mhz(hz);
    final result = await showDialog<String>(
      context: context,
      builder: (ctx) {
        void save() {
          if (key.currentState!.validate()) {
            Navigator.pop(ctx, value.trim());
          }
        }

        return AlertDialog(
          title: Text(address ? 'Conectar al Pluto+' : 'Frecuencia inicial'),
          content: Form(
            key: key,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                TextFormField(
                  autofocus: true,
                  initialValue: value,
                  onChanged: (v) => value = v,
                  selectAllOnFocus: true,
                  keyboardType: address
                      ? TextInputType.text
                      : const TextInputType.numberWithOptions(decimal: true),
                  onFieldSubmitted: (_) => save(),
                  decoration: InputDecoration(
                    labelText: address ? 'Dirección IPv4' : 'Frecuencia en MHz',
                  ),
                  validator: (v) => address
                      ? (addressOf(v!) == null
                            ? 'Escribe una IPv4 válida'
                            : null)
                      : (hzOf(v!) == null
                            ? 'Usa un valor de 70 a 6000 MHz'
                            : null),
                ),
                const SizedBox(height: 14),
                Text(
                  address
                      ? 'Red local · IIOD 30431. Detén cualquier otro programa que use la radio.'
                      : 'Para seguir P25, introduce la frecuencia del canal de control.',
                  style: small,
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('Cancelar'),
            ),
            FilledButton(
              onPressed: save,
              child: Text(address ? 'Guardar' : 'Sintonizar'),
            ),
          ],
        );
      },
    );
    if (!mounted || result == null) return;
    if (address) {
      setState(() {
        ip = result;
        report = {};
      });
      widget.prefs.setString('ip', ip);
    } else {
      tune(hzOf(result)!);
    }
  }

  static const small = TextStyle(fontSize: 13, height: 1.4, color: dim);
  static const heading = TextStyle(
    fontSize: 17,
    fontWeight: FontWeight.w700,
    color: ink,
  );
  Widget card(Widget child) => Container(
    width: double.infinity,
    padding: const EdgeInsets.all(16),
    decoration: BoxDecoration(
      color: Colors.white,
      border: Border.all(color: edge),
      borderRadius: BorderRadius.circular(24),
      boxShadow: const [
        BoxShadow(
          blurRadius: 20,
          offset: Offset(0, 6),
          color: Color(0x07ad5078),
        ),
      ],
    ),
    child: child,
  );
  Widget headingRow(String title, IconData icon, {Widget? action}) => Row(
    children: [
      Icon(icon, color: rose, size: 20),
      const SizedBox(width: 8),
      Expanded(child: Text(title, style: heading)),
      ?action,
    ],
  );
  Widget chip(String label, Color color) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
    decoration: BoxDecoration(
      borderRadius: BorderRadius.circular(20),
      color: color.withValues(alpha: .08),
    ),
    child: Text(
      label,
      style: TextStyle(color: color, fontSize: 12, fontWeight: FontWeight.w600),
    ),
  );
  Future<void> openTx() async {
    if (txPage || stopping || preparingAudio) return;
    final address = addressOf(ip);
    if (address == null) {
      await edit(address: true);
      return;
    }
    final resume = busy;
    setState(() => txPage = true);
    if (busy) stop();
    while (mounted && busy) {
      await Future.delayed(const Duration(milliseconds: 70));
    }
    if (!mounted) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) =>
            TransmitPage(radio: widget.radio, address: address, ip: ip),
      ),
    );
    if (!mounted) return;
    setState(() => txPage = false);
    if (resume &&
        WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
      start();
    }
  }

  void selectRx(int next) {
    setState(() {
      rxMode = next;
      width = savedWidth();
      scope.channelWidth = viewWidth;
    });
    widget.prefs.setInt('rxMode', next);
  }

  Widget header() => Row(
    children: [
      ClipRRect(
        borderRadius: BorderRadius.circular(14),
        child: CustomPaint(size: const Size.square(44), painter: Mark()),
      ),
      const SizedBox(width: 11),
      const Expanded(
        child: FittedBox(
          fit: BoxFit.scaleDown,
          alignment: Alignment.centerLeft,
          child: Text(
            'Rosavia SDR',
            style: TextStyle(
              fontWeight: FontWeight.w800,
              fontSize: 23,
              letterSpacing: -.9,
            ),
          ),
        ),
      ),
      if (MediaQuery.sizeOf(context).width >= 610) ...[
        TextButton.icon(
          onPressed: stopping || txPage
              ? null
              : () {
                  selectRx(rxMode == 13 ? 0 : 13);
                  widget.radio.filter(rxMode, width);
                },
          icon: Icon(
            rxMode == 13
                ? Icons.check_circle_rounded
                : Icons.satellite_alt_rounded,
            size: 18,
          ),
          label: const Text(
            'SSTV',
            style: TextStyle(fontWeight: FontWeight.bold),
          ),
          style: TextButton.styleFrom(
            backgroundColor: rxMode == 13 ? rose : null,
            foregroundColor: rxMode == 13 ? Colors.white : rose,
          ),
        ),
        const SizedBox(width: 8),
      ],
      TextButton(
        onPressed: stopping || txPage ? null : openTx,
        style: TextButton.styleFrom(
          minimumSize: const Size(40, 40),
          backgroundColor: const Color(0xffffe5ef),
        ),
        child: const Text('TX', style: TextStyle(fontWeight: FontWeight.w800)),
      ),
      IconButton(
        tooltip: 'Memorias',
        icon: const Icon(Icons.bookmarks_outlined, color: rose),
        onPressed: () async {
          final next = await memories(context, widget.prefs, hz);
          if (mounted && next != null) tune(next);
        },
      ),
      TextButton.icon(
        style: TextButton.styleFrom(disabledForegroundColor: mint),
        onPressed: busy ? null : () => edit(address: true),
        icon: Icon(
          busy ? Icons.wifi_rounded : Icons.settings_input_antenna_rounded,
          size: 18,
        ),
        label: Text(
          MediaQuery.sizeOf(context).width < 370
              ? ''
              : busy
              ? 'En línea'
              : 'Pluto+',
          style: const TextStyle(fontWeight: FontWeight.w700),
        ),
      ),
    ],
  );
  String stepLabel(int v) => v < 1000
      ? 'Paso  $v Hz'
      : 'Paso  ${(v / 1000).toString().replaceAll(RegExp(r'\.0$'), '')} kHz';
  Widget filters() {
    Widget menu(
      String label,
      List<int> items,
      int value,
      String Function(int) format,
      ValueChanged<int> change,
    ) {
      return Expanded(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(label, style: small),
            const SizedBox(height: 3),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 8),
              decoration: BoxDecoration(
                color: const Color(0xfffff3f8),
                borderRadius: BorderRadius.circular(11),
              ),
              child: DropdownButtonHideUnderline(
                child: DropdownButton<int>(
                  key: ValueKey(label),
                  isExpanded: true,
                  value: value,
                  icon: const Icon(
                    Icons.expand_more_rounded,
                    color: rose,
                    size: 18,
                  ),
                  items: [
                    for (final v in items)
                      DropdownMenuItem(
                        value: v,
                        child: FittedBox(
                          fit: BoxFit.scaleDown,
                          child: Text(
                            format(v),
                            style: const TextStyle(
                              fontSize: 14,
                              color: ink,
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                        ),
                      ),
                  ],
                  onChanged: (v) {
                    if (v != null) {
                      change(v);
                      widget.radio.filter(rxMode, width);
                    }
                  },
                ),
              ),
            ),
          ],
        ),
      );
    }

    return Row(
      children: [
        menu(
          'Modo RX',
          List.generate(rxModes.length, (i) => i),
          rxMode,
          (i) => rxModes[i],
          selectRx,
        ),
        const SizedBox(width: 10),
        menu(
          'Ancho de canal',
          widths,
          width,
          (v) => v == 0 ? 'Auto' : stepLabel(v).replaceFirst('Paso  ', ''),
          (v) {
            setState(() {
              width = v;
              scope.channelWidth = viewWidth;
            });
            widget.prefs.setInt('bw.$rxMode', v);
          },
        ),
      ],
    );
  }

  Widget tuning() => card(
    Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: FittedBox(
                fit: BoxFit.scaleDown,
                alignment: Alignment.centerLeft,
                child: Text(
                  tuned != hz ? 'CANAL DE VOZ' : 'FRECUENCIA',
                  style: small.copyWith(
                    fontWeight: FontWeight.w700,
                    letterSpacing: 1.2,
                    fontSize: 11,
                  ),
                ),
              ),
            ),
            chip(rxMode == 0 || rxMode == 13 ? 'Automático' : 'RX fijo', rose),
          ],
        ),
        const SizedBox(height: 10),
        InkWell(
          onTap: edit,
          borderRadius: BorderRadius.circular(10),
          child: Row(
            children: [
              Flexible(
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    mhz(tuned),
                    style: const TextStyle(
                      fontSize: 44,
                      letterSpacing: -1.5,
                      fontWeight: FontWeight.w700,
                      fontFeatures: [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 7),
              const Text('MHz', style: small),
              const SizedBox(width: 8),
              const Icon(Icons.edit_outlined, size: 17, color: dim),
            ],
          ),
        ),
        const SizedBox(height: 12),
        Row(
          children: [
            IconButton.filledTonal(
              tooltip: 'Bajar frecuencia',
              onPressed: () => tune(hz - step),
              icon: const Icon(Icons.remove),
            ),
            Expanded(
              child: Center(
                child: DropdownButtonHideUnderline(
                  child: DropdownButton<int>(
                    isExpanded: true,
                    selectedItemBuilder: (context) => steps
                        .map(
                          (v) => Center(
                            child: FittedBox(
                              fit: BoxFit.scaleDown,
                              child: Text(
                                stepLabel(v),
                                style: const TextStyle(
                                  color: ink,
                                  fontSize: 14,
                                ),
                              ),
                            ),
                          ),
                        )
                        .toList(),
                    value: step,
                    alignment: Alignment.center,
                    items: steps
                        .map(
                          (v) => DropdownMenuItem(
                            value: v,
                            child: Text(
                              stepLabel(v),
                              style: const TextStyle(color: ink, fontSize: 14),
                            ),
                          ),
                        )
                        .toList(),
                    onChanged: (v) => setState(() {
                      step = v!;
                      widget.prefs.setInt('step', step);
                    }),
                  ),
                ),
              ),
            ),
            IconButton.filledTonal(
              tooltip: 'Subir frecuencia',
              onPressed: () => tune(hz + step),
              icon: const Icon(Icons.add),
            ),
          ],
        ),
        const SizedBox(height: 7),
        filters(),
        if (Platform.isIOS)
          ListenableBuilder(
            listenable: satellite,
            builder: (_, _) => TextButton.icon(
              onPressed: () async {
                satellite.setFrequency(hz);
                await Navigator.of(context).push(
                  MaterialPageRoute<void>(
                    builder: (_) => SatellitePage(satellite, tune),
                  ),
                );
                satellite.closePage();
              },
              icon: const Icon(Icons.satellite_alt),
              label: Text(
                satellite.tracking
                    ? 'Doppler · ${satellite.signedOffset} Hz'
                    : 'Satélites y pases',
              ),
            ),
          ),
        const SizedBox(height: 15),
        SizedBox(
          width: double.infinity,
          child: FilledButton.icon(
            onPressed: stopping || txPage
                ? null
                : busy
                ? stop
                : start,
            icon: Icon(busy ? Icons.stop_rounded : Icons.play_arrow_rounded),
            label: Text(
              stopping
                  ? 'Deteniendo…'
                  : busy
                  ? 'Detener'
                  : 'Escuchar',
              style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w700),
            ),
          ),
        ),
        const SizedBox(height: 6),
        Align(
          alignment: Alignment.center,
          child: TextButton.icon(
            onPressed: busy ? null : () => edit(address: true),
            icon: const Icon(Icons.router_outlined, size: 17),
            label: Text('Pluto+   ·   $ip', style: small),
          ),
        ),
        const Divider(color: edge, height: 18),
        GainControl(
          info: stopping ? null : report['gain'],
          unavailable: stopping
              ? 'Restaurando ajustes…'
              : !busy
              ? 'Pulsa Escuchar para leer la ganancia del Pluto+.'
              : report['seq'] == null
              ? 'Consultando al receptor…'
              : 'Este equipo no anuncia controles de ganancia compatibles.',
          send: widget.radio.gain,
        ),
      ],
    ),
  );
  Widget controls() => card(
    Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        headingRow(
          'Audio',
          Icons.headphones_outlined,
          action: TextButton(
            onPressed: busy && !mute && volume > 0 ? widget.radio.tone : null,
            child: const Text('Probar sonido'),
          ),
        ),
        Row(
          children: [
            IconButton(
              tooltip: mute ? 'Activar audio' : 'Silenciar',
              onPressed: () {
                setState(() {
                  mute = !mute;
                });
                apply();
              },
              icon: Icon(
                mute || volume == 0
                    ? Icons.volume_off_outlined
                    : Icons.volume_up_rounded,
                color: rose,
              ),
            ),
            Expanded(
              child: Slider(
                value: volume.toDouble(),
                max: 100,
                onChanged: (v) {
                  setState(() {
                    volume = v.round();
                    mute = false;
                  });
                  apply();
                },
                onChangeEnd: (_) => widget.prefs.setInt('volume', volume),
              ),
            ),
            Text(mute ? '0 %' : '$volume %', style: small),
          ],
        ),
        const Divider(color: edge, height: 22),
        Row(
          children: [
            const Expanded(
              child: Text(
                'Silenciamiento AM / FM',
                style: TextStyle(fontWeight: FontWeight.w600, fontSize: 14),
              ),
            ),
            Text(
              threshold == -120 ? 'Desactivado' : '$threshold dBFS',
              style: small,
            ),
          ],
        ),
        Row(
          children: [
            IconButton(
              tooltip: 'Desactivar silenciamiento',
              icon: const Icon(Icons.noise_control_off_rounded, color: rose),
              onPressed: () {
                setState(() => threshold = -120);
                widget.prefs.setInt('sql', threshold);
                widget.radio.squelch(threshold);
              },
            ),
            Expanded(
              child: Slider(
                min: -120,
                max: -10,
                divisions: 110,
                value: threshold.toDouble(),
                label: threshold == -120 ? 'Desactivado' : '$threshold dBFS',
                onChanged: (v) {
                  setState(() => threshold = v.round());
                  widget.radio.squelch(threshold);
                },
                onChangeEnd: (_) => widget.prefs.setInt('sql', threshold),
              ),
            ),
          ],
        ),
        const Divider(color: edge, height: 20),
        Row(
          children: [
            const Expanded(
              child: Text(
                'Seguir llamadas P25',
                style: TextStyle(fontWeight: FontWeight.w600, fontSize: 15),
              ),
            ),
            Switch(
              value: follow,
              onChanged: (v) {
                setState(() {
                  follow = v;
                });
                widget.prefs.setBool('follow', v);
                apply();
              },
            ),
          ],
        ),
        const Text(
          'Voz en claro de grupos de fase 1. Regresa al control al terminar.',
          style: small,
        ),
      ],
    ),
  );
  Widget status() => card(
    Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        headingRow(
          'Recepción',
          Icons.graphic_eq_rounded,
          action: chip(
            report['db'] == null ? 'Sin nivel' : '${report['db']} dBFS',
            busy ? const Color(0xff087769) : dim,
          ),
        ),
        const SizedBox(height: 13),
        Text(
          mode,
          style: TextStyle(
            fontSize: report['error'] == true ? 16 : 21,
            fontWeight: FontWeight.w700,
            color: report['error'] == true ? rose : ink,
          ),
        ),
        const SizedBox(height: 4),
        Text(detail, style: small),
        const SizedBox(height: 17),
        Row(
          children: [
            for (final (key, label) in [
              ('control', 'Control'),
              ('grants', 'Saltos'),
              ('voice', 'Voz · 20 ms'),
            ])
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      (report[key] ?? 0).toString(),
                      style: const TextStyle(
                        color: rose,
                        fontSize: 22,
                        fontWeight: FontWeight.w700,
                        fontFeatures: [FontFeature.tabularFigures()],
                      ),
                    ),
                    Text(label, style: small),
                  ],
                ),
              ),
          ],
        ),
      ],
    ),
  );
  Widget spectrum(double height) => Waterfall(
    data: scope,
    base: hz,
    tuned: tuned,
    center: center,
    step: step,
    busy: busy,
    expanded: expanded,
    height: height,
    tune: tune,
    expand: () => setState(() => expanded = !expanded),
    prefs: widget.prefs,
  );

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !expanded,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && expanded) setState(() => expanded = false);
    },
    child: Scaffold(
      body: SafeArea(
        child: LayoutBuilder(
          builder: (context, constraints) {
            if (expanded) {
              return SingleChildScrollView(
                padding: const EdgeInsets.all(10),
                child: spectrum(constraints.maxHeight - 20),
              );
            }
            final wide = constraints.maxWidth >= 790;
            final showImage =
                rxMode == 13 || (rxMode <= 2 && picture?.hz == hz);
            final viewHeight = wide
                ? (constraints.maxHeight - 421).clamp(320.0, 820.0)
                : 310.0;
            const gap = SizedBox(height: 14);
            return SingleChildScrollView(
              padding: EdgeInsets.fromLTRB(
                wide ? 22 : 12,
                14,
                wide ? 22 : 12,
                18,
              ),
              child: Center(
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 1850),
                  child: Column(
                    children: [
                      header(),
                      const SizedBox(height: 16),
                      if (wide)
                        Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            SizedBox(
                              width: (constraints.maxWidth * .3).clamp(
                                302.0,
                                385.0,
                              ),
                              child: Column(
                                children: [tuning(), gap, controls()],
                              ),
                            ),
                            const SizedBox(width: 16),
                            Expanded(
                              child: Column(
                                children: [
                                  if (showImage) ...[sstv(), gap],
                                  card(spectrum(viewHeight)),
                                  gap,
                                  status(),
                                ],
                              ),
                            ),
                          ],
                        )
                      else ...[
                        tuning(),
                        gap,
                        if (showImage) ...[sstv(), gap],
                        card(spectrum(viewHeight)),
                        gap,
                        status(),
                        gap,
                        controls(),
                      ],
                    ],
                  ),
                ),
              ),
            );
          },
        ),
      ),
    ),
  );
}
