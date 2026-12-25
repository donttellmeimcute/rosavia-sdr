import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'radio.dart';
import 'scope.dart';
import 'sstv.dart';

class TransmitPage extends StatefulWidget {
  final Receiver radio;
  final int address;
  final String ip;
  const TransmitPage({
    super.key,
    required this.radio,
    required this.address,
    required this.ip,
  });
  @override
  State<TransmitPage> createState() => _TransmitPageState();
}

class _TransmitPageState extends State<TransmitPage> {
  static const names = {
    'FM': 'FM estrecha',
    'SSTV': 'SSTV · Imagen',
    'AM': 'AM',
    'P25': 'P25 fase 1',
    'M17': 'M17',
    'DMR': 'DMR simplex',
    'DMO': 'TETRA DMO',
    'NX48': 'NXDN 4800',
    'NX96': 'NXDN 9600',
    'YSF1': 'YSF V/D 1',
    'YSF2': 'YSF V/D 2',
    'YSFFR': 'YSF FR',
  };
  static const label = TextStyle(color: dim, fontSize: 13, height: 1.4);
  static const heading = TextStyle(
    fontSize: 17,
    fontWeight: FontWeight.w700,
    color: ink,
  );
  final form = GlobalKey<FormState>();
  final pad = GlobalKey();
  final fields = {
    'hz': '',
    'call': '',
    'id': '',
    'group': '',
    'color': '1',
    'nac': '293',
    'can': '0',
    'ran': '1',
    'mcc': '',
    'mnc': '',
  };
  String mode = 'FM', note = '';
  bool get sstv => mode == 'SSTV';
  late SstvMode format = widget.radio.sstvModes.first;
  String carrier = 'FM';
  ui.Image? original;
  Uint8List? pixels;
  double progress = 0;
  bool rendering = false;
  Future<void> simulate() async {
    if (locked || pixels == null) return;
    setState(() {
      rendering = true;
      note = 'Simulando la recepción…';
    });
    try {
      final decoded = await widget.radio.simulate(format.id, carrier, pixels!);
      if (!mounted) return;
      if (decoded == null) throw const FormatException();
      setState(() {
        rendering = false;
        note = 'Prueba terminada sin emitir por radio.';
      });
      await showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text('Recepción simulada · ${format.name}'),
          content: SingleChildScrollView(
            child: SizedBox(
              width: 500,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  SstvPreview(format, decoded, maxHeight: 370),
                  const SizedBox(height: 12),
                  Text(
                    '${format.size} · ${sstvCarriers[carrier]}\nRosavia codificó y decodificó la imagen en memoria sin abrir TX1.',
                    style: label,
                  ),
                ],
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('Cerrar'),
            ),
          ],
        ),
      );
    } catch (_) {
      if (mounted) {
        setState(() => note = 'La prueba local no pudo reconstruir la imagen.');
      }
    } finally {
      if (mounted) setState(() => rendering = false);
    }
  }

  String get description => sstv
      ? '${format.name} · ${sstvCarriers[carrier]} · ${format.duration}'
      : names[mode]!;
  Future<void> selectImage({bool pattern = false, SstvMode? change}) async {
    if (locked) return;
    setState(() {
      rendering = true;
      note = '';
    });
    ui.Image? source;
    try {
      if (change == null && !pattern) {
        final file = await choosePicture();
        if (file == null || !mounted) return;
        source = await openPicture(file);
      }
      if (!mounted) return;
      final next = change ?? format;
      final current = change == null ? source : original;
      final data = change != null && pixels == null
          ? null
          : await prepareSstv(next, current);
      if (!mounted) return;
      setState(() {
        if (change == null) {
          original?.dispose();
          original = source;
          source = null;
        }
        pixels = data;
        format = next;
        progress = 0;
      });
    } catch (e) {
      if (mounted) {
        setState(
          () => note = e is FormatException
              ? e.message
              : 'No se pudo leer la imagen. Prueba con un archivo JPG o PNG.',
        );
      }
    } finally {
      source?.dispose();
      if (mounted) setState(() => rendering = false);
    }
  }

  bool wide = false,
      armed = false,
      pending = false,
      busy = false,
      test = false,
      down = false;
  int attenuation = 60, elapsed = 0, peak = 0, deviation = 0;
  double mic = 1;
  Timer? timer;
  late final AppLifecycleListener lifecycle;
  bool get locked => armed || busy || pending || rendering;
  bool get nxdn => mode == 'NX48' || mode == 'NX96';
  bool get identified =>
      mode == 'P25' || mode == 'DMR' || mode == 'DMO' || nxdn;
  String get width => mode == 'DMO'
      ? '25 kHz'
      : mode == 'AM'
      ? '6,2 kHz'
      : mode == 'FM' && wide
      ? '25 kHz'
      : mode == 'NX48'
      ? '6,25 kHz'
      : '12,5 kHz';
  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onStateChange: (state) {
        if (state != AppLifecycleState.resumed && mounted) {
          release(disarm: true);
        }
      },
    );
  }

  @override
  void dispose() {
    original?.dispose();
    timer?.cancel();
    lifecycle.dispose();
    widget.radio.ptt(false);
    super.dispose();
  }

  Map<String, dynamic> config(bool live) => {
    'live': live,
    'mode': mode,
    if (sstv) ...{'format': format.id, 'carrier': carrier, 'rgba': pixels},
    'hz': hzOf(fields['hz']!),
    'attenuation': attenuation,
    'mic': mic,
    'wide': wide,
    'call': fields['call']!.trim().toUpperCase(),
    for (final k in ['id', 'group', 'color', 'can', 'nac', 'ran', 'mcc', 'mnc'])
      k: int.tryParse(fields[k]!, radix: k == 'nac' ? 16 : 10),
  };
  void release({bool disarm = false}) {
    widget.radio.ptt(false);
    setState(() {
      down = false;
      if (disarm) armed = false;
    });
  }

  void poll() {
    if (!mounted) return;
    if (down) widget.radio.ptt(true);
    final s = widget.radio.read();
    if (s.isEmpty) return;
    setState(() {
      note = s['mode'] ?? '';
      peak = s['peak'] ?? 0;
      deviation = s['deviation'] ?? 0;
      elapsed = s['elapsed'] ?? 0;
      if (s['progress'] is num) {
        progress = (s['progress'] as num).toDouble().clamp(0, 1);
      }
      if (note == 'Envío SSTV completo') progress = 1;
      if (s['running'] != true) {
        timer?.cancel();
        if (sstv || down || s['error'] == true) armed = false;
        busy = test = down = false;
      }
    });
  }

  void begin(bool live) {
    if (busy ||
        WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed ||
        (live && !armed) ||
        ModalRoute.of(context)?.isCurrent != true) {
      return;
    }
    if (sstv && (pixels == null || !live)) return;
    final accepted = widget.radio.transmit(widget.address, config(live));
    setState(() {
      if (!accepted) {
        note = 'Receptor ocupado. Espera a que termine el cierre.';
        armed = false;
        return;
      }
      busy = down = true;
      test = !live;
      elapsed = peak = deviation = 0;
      progress = 0;
      note = sstv ? 'Preparando imagen SSTV…' : 'Preparando micrófono…';
      timer = Timer.periodic(const Duration(milliseconds: 75), (_) => poll());
    });
  }

  Future<void> prepare(bool live) async {
    if (locked) return;
    if (live && !form.currentState!.validate()) return;
    if (sstv && pixels == null) {
      setState(() => note = 'Elige una imagen para transmitir.');
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      pending = true;
      note = '';
    });
    try {
      if (!sstv && (Platform.isAndroid || Platform.isIOS)) {
        final allowed = await const MethodChannel(
          'rosavia/mic',
        ).invokeMethod<bool>('allow');
        if (allowed != true) throw Exception('Permiso de micrófono denegado');
      }
      if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
      if (!live) {
        begin(false);
        return;
      }
      final accept = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('Habilitar PTT'),
          content: Text(
            '${mhz(hzOf(fields['hz']!)!)} MHz · $description\nAtenuación TX  $attenuation dB\n\nConfirma que estás autorizado a transmitir en esta frecuencia y que la salida TX1 está preparada. Para pruebas utiliza una carga artificial adecuada.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx, false),
              child: const Text('Cancelar'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(ctx, true),
              child: const Text('Habilitar'),
            ),
          ],
        ),
      );
      if (mounted &&
          accept == true &&
          WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
        setState(() => armed = true);
      }
    } catch (e) {
      if (mounted) {
        setState(
          () => note =
              'No se pudo acceder al micrófono. Revisa el permiso de la aplicación.',
        );
      }
    } finally {
      if (mounted) setState(() => pending = false);
    }
  }

  Widget input(String name, String title, {int min = 0, int max = 15}) =>
      TextFormField(
        key: ValueKey('$mode-$name'),
        initialValue: fields[name],
        enabled: !locked,
        autocorrect: false,
        enableSuggestions: false,
        keyboardType: name == 'hz'
            ? const TextInputType.numberWithOptions(decimal: true)
            : name == 'call' || name == 'nac'
            ? TextInputType.text
            : TextInputType.number,
        decoration: InputDecoration(labelText: title, errorMaxLines: 2),
        onChanged: (s) => fields[name] = s.trim(),
        validator: (s) {
          final v = (s ?? '').trim();
          if (name == 'hz') {
            return hzOf(v) == null
                ? 'Escribe una frecuencia de 70 a 6000 MHz'
                : null;
          }
          if (name == 'call') {
            return RegExp(r'^[A-Za-z0-9/]+$').hasMatch(v) &&
                    v.length <= (mode == 'M17' ? 9 : 10)
                ? null
                : 'Revisa tu indicativo';
          }
          final n = int.tryParse(v, radix: name == 'nac' ? 16 : 10);
          return n == null || n < min || n > max
              ? (name == 'nac' ? '000 a FFF' : '$min a $max')
              : null;
        },
      );
  Widget box(List<Widget> children) => Container(
    padding: const EdgeInsets.all(18),
    decoration: BoxDecoration(
      color: Colors.white,
      borderRadius: BorderRadius.circular(20),
      border: Border.all(color: edge),
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: children,
    ),
  );
  Widget control(
    String title,
    String value,
    double v,
    double min,
    double max,
    int steps,
    ValueChanged<double> onChanged,
  ) => Column(
    children: [
      Row(
        children: [
          Expanded(
            child: Text(
              title,
              style: const TextStyle(fontWeight: FontWeight.w600),
            ),
          ),
          Text(value, style: label),
        ],
      ),
      Slider(
        value: v,
        min: min,
        max: max,
        divisions: steps,
        label: value,
        onChanged: locked ? null : onChanged,
      ),
    ],
  );
  Widget settings() => box([
    const Text('Canal de transmisión', style: heading),
    const SizedBox(height: 7),
    Text('Pluto+ · ${widget.ip} · TX1', style: label),
    const SizedBox(height: 18),
    input('hz', 'Frecuencia TX en MHz'),
    const SizedBox(height: 14),
    DropdownButtonFormField<String>(
      key: const ValueKey("tx-mode"),
      isExpanded: true,
      initialValue: mode,
      decoration: const InputDecoration(labelText: 'Modulación'),
      items: [
        for (final e in names.entries)
          DropdownMenuItem(value: e.key, child: Text(e.value)),
      ],
      onChanged: locked
          ? null
          : (v) => setState(() {
              mode = v!;
              note = '';
            }),
    ),
    const SizedBox(height: 10),
    if (sstv) ...[
      DropdownButtonFormField<String>(
        key: const ValueKey('sstv-carrier'),
        isExpanded: true,
        initialValue: carrier,
        decoration: const InputDecoration(labelText: 'Portadora SSTV'),
        items: [
          for (final c in sstvCarriers.entries)
            DropdownMenuItem(value: c.key, child: Text(c.value)),
        ],
        onChanged: locked
            ? null
            : (v) => setState(() {
                carrier = v!;
                note = '';
                progress = 0;
              }),
      ),
      const SizedBox(height: 14),
      DropdownButtonFormField<int>(
        key: const ValueKey('sstv-format'),
        initialValue: format.id,
        isExpanded: true,
        decoration: const InputDecoration(labelText: 'Formato SSTV'),
        menuMaxHeight: 370,
        items: [
          for (final m in widget.radio.sstvModes)
            DropdownMenuItem(
              value: m.id,
              child: Text(m.name, overflow: TextOverflow.ellipsis),
            ),
        ],
        onChanged: locked
            ? null
            : (v) => selectImage(
                change: widget.radio.sstvModes.firstWhere((m) => m.id == v),
              ),
      ),
      const SizedBox(height: 9),
      Text('${format.size} · ${format.duration} con cabecera', style: label),
    ] else if (mode == 'FM')
      SegmentedButton<bool>(
        showSelectedIcon: false,
        segments: const [
          ButtonSegment(value: false, label: Text('12,5 kHz')),
          ButtonSegment(value: true, label: Text('25 kHz')),
        ],
        selected: {wide},
        onSelectionChanged: locked
            ? null
            : (s) => setState(() => wide = s.first),
      )
    else
      Text(
        '$width · ${mode == 'AM' ? 'Voz analógica' : 'Voz digital en claro · Experimental'}',
        style: label,
      ),
    if (identified) ...[
      const SizedBox(height: 14),
      input(
        'id',
        mode == 'DMO' ? 'ISSI de tu radio' : 'ID de tu radio',
        min: 1,
        max: nxdn ? 65535 : 16777215,
      ),
      const SizedBox(height: 14),
      input(
        'group',
        mode == 'DMO' ? 'GSSI del grupo' : 'Grupo de voz',
        min: 1,
        max: mode == 'DMR' || mode == 'DMO' ? 16777215 : 65535,
      ),
      const SizedBox(height: 14),
      if (mode == 'P25')
        input('nac', 'NAC hexadecimal', max: 4095)
      else if (mode == 'DMO') ...[
        input('mcc', 'MCC', max: 1023),
        const SizedBox(height: 14),
        input('mnc', 'MNC', max: 16383),
        const SizedBox(height: 10),
        const Text(
          'Grupo directo · Canal A. Perfil de banco sin detección de canal ocupado. Utiliza una carga artificial en TX1.',
          style: label,
        ),
      ] else if (nxdn)
        input('ran', 'RAN', max: 63)
      else
        input('color', 'Código de color'),
    ],
    if (mode.startsWith('YSF')) ...[
      const SizedBox(height: 14),
      input('call', 'Tu indicativo'),
      const SizedBox(height: 8),
      const Text('Grupo CQ · Directo', style: label),
    ],
    if (mode == 'M17') ...[
      const SizedBox(height: 14),
      input('call', 'Tu indicativo'),
      const SizedBox(height: 14),
      input('can', 'CAN'),
      const SizedBox(height: 8),
      const Text('Destino general · Codec2 3200', style: label),
    ],
    const Divider(color: edge, height: 32),
    control(
      'Atenuación TX',
      '$attenuation dB',
      attenuation.toDouble(),
      10,
      80,
      70,
      (v) => setState(() => attenuation = v.round()),
    ),
    const Text(
      'Más atenuación reduce el nivel de salida. El valor inicial es 60 dB.',
      style: label,
    ),
  ]);
  Widget sourcePanel() => box([
    if (sstv) ...[
      const Row(
        children: [
          Icon(Icons.image_outlined, color: rose),
          SizedBox(width: 8),
          Expanded(child: Text('Imagen SSTV', style: heading)),
        ],
      ),
      const SizedBox(height: 14),
      if (pixels != null)
        SstvPreview(format, pixels!, maxHeight: 205)
      else
        Container(
          height: 125,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: const Color(0xfffff5f9),
            borderRadius: BorderRadius.circular(12),
          ),
          child: const Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(Icons.add_photo_alternate_outlined, color: rose, size: 34),
              SizedBox(height: 7),
              Text('JPG, PNG, WebP o BMP', style: label),
            ],
          ),
        ),
      const SizedBox(height: 12),
      Wrap(
        spacing: 8,
        runSpacing: 6,
        children: [
          OutlinedButton.icon(
            onPressed: locked ? null : () => selectImage(),
            icon: const Icon(Icons.folder_open_rounded),
            label: Text(pixels == null ? 'Elegir imagen' : 'Cambiar imagen'),
          ),
          TextButton(
            onPressed: locked ? null : () => selectImage(pattern: true),
            child: const Text('Barras de color'),
          ),
          if (pixels != null && !armed)
            TextButton.icon(
              onPressed: locked ? null : simulate,
              icon: const Icon(Icons.sync_rounded),
              label: const Text('Probar sin emitir'),
            ),
        ],
      ),
      if (rendering || progress > 0 || busy || armed) ...[
        const SizedBox(height: 10),
        LinearProgressIndicator(
          value: rendering ? null : progress,
          color: rose,
          minHeight: 7,
          backgroundColor: const Color(0xfff4e5ed),
          borderRadius: BorderRadius.circular(4),
        ),
      ],
    ] else ...[
      Row(
        children: [
          const Icon(Icons.mic_none_rounded, color: rose),
          const SizedBox(width: 6),
          const Expanded(child: Text('Micrófono', style: heading)),
          Text('$peak %', style: label),
        ],
      ),
      const SizedBox(height: 14),
      LinearProgressIndicator(
        value: (peak / 100).clamp(0, 1),
        minHeight: 9,
        borderRadius: BorderRadius.circular(6),
        color: peak > 95 ? Colors.red : mint,
        backgroundColor: const Color(0xfff4e5ed),
      ),
      const SizedBox(height: 18),
      control(
        'Nivel de entrada',
        '${mic.toStringAsFixed(1)}×',
        mic,
        .1,
        4,
        39,
        (v) => setState(() => mic = v),
      ),
      OutlinedButton.icon(
        onPressed: test
            ? () => release()
            : locked
            ? null
            : () => prepare(false),
        icon: Icon(test ? Icons.stop_rounded : Icons.graphic_eq),
        label: Text(test ? 'Detener prueba' : 'Probar micrófono'),
      ),
      const SizedBox(height: 8),
      Text(
        mode == 'FM' && busy
            ? 'Desviación FM de pico calculada · ±$deviation Hz'
            : 'La prueba solo mide la entrada de audio. No abre TX1.',
        style: label,
      ),
    ],
    const Divider(color: edge, height: 30),
    if (note.isNotEmpty || (sstv && armed)) ...[
      Text(
        busy && sstv
            ? '$note · ${(progress * 100).floor()} %'
            : busy
            ? '$note · ${elapsed}s'
            : note,
        style: label,
      ),
      const SizedBox(height: 10),
    ],
    if (!armed)
      FilledButton.icon(
        onPressed: locked || (sstv && pixels == null)
            ? null
            : () => prepare(true),
        icon: const Icon(Icons.lock_open_rounded),
        label: const Text('Habilitar PTT'),
      )
    else ...[
      Text(
        '${mhz(hzOf(fields['hz']!)!)} MHz · $description',
        style: heading,
        textAlign: TextAlign.center,
      ),
      const SizedBox(height: 10),
      Listener(
        key: pad,
        onPointerUp: (_) => release(),
        onPointerCancel: (_) => release(),
        child: GestureDetector(
          onLongPressStart: (_) => begin(true),
          onLongPressCancel: () => release(),
          onLongPressMoveUpdate: (e) {
            final render = pad.currentContext?.findRenderObject() as RenderBox?;
            if (render != null &&
                !(Offset.zero & render.size).contains(e.localPosition)) {
              release();
            }
          },
          child: Container(
            height: 110,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: down ? const Color(0xffb61f36) : rose,
              borderRadius: BorderRadius.circular(20),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(
                  sstv ? Icons.image_rounded : Icons.mic_rounded,
                  color: Colors.white,
                  size: 32,
                ),
                Text(
                  down
                      ? 'Soltar para parar'
                      : sstv
                      ? 'Mantén pulsado para enviar'
                      : 'Mantén pulsado para hablar',
                  textAlign: TextAlign.center,
                  style: const TextStyle(
                    color: Colors.white,
                    fontWeight: FontWeight.bold,
                    fontSize: 16,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
      TextButton.icon(
        onPressed: () => release(disarm: true),
        icon: const Icon(Icons.lock_outline),
        label: const Text('Bloquear TX'),
      ),
    ],
    const SizedBox(height: 8),
    if (sstv)
      const Text(
        'Envía una sola imagen. Mantén pulsado hasta que termine. Al soltar o perder el foco se corta el envío.',
        style: label,
      )
    else
      const Text(
        'Máximo 30 s por pulsación. Al salir de TX tendrás que habilitar el PTT de nuevo.',
        style: label,
      ),
  ]);
  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !busy,
    onPopInvokedWithResult: (ok, _) {
      if (!ok) release(disarm: true);
    },
    child: Scaffold(
      appBar: AppBar(
        backgroundColor: const Color(0xfffff5f9),
        title: const Text(
          'Transmisión',
          style: TextStyle(fontWeight: FontWeight.bold),
        ),
        actions: [
          Padding(
            padding: const EdgeInsets.only(right: 16),
            child: Text(
              test
                  ? 'Prueba'
                  : armed
                  ? down
                        ? 'PTT'
                        : 'Habilitado'
                  : 'Bloqueado',
              style: TextStyle(
                color: armed ? rose : dim,
                fontWeight: FontWeight.w700,
              ),
            ),
          ),
        ],
      ),
      body: SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(14),
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 890),
              child: Form(
                key: form,
                child: LayoutBuilder(
                  builder: (context, c) => c.maxWidth >= 700
                      ? Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Expanded(child: settings()),
                            const SizedBox(width: 16),
                            Expanded(child: sourcePanel()),
                          ],
                        )
                      : Column(
                          children: [
                            settings(),
                            const SizedBox(height: 14),
                            sourcePanel(),
                          ],
                        ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
