import 'dart:math' as math;
import 'dart:ui' as ui;
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'scope.dart';
import 'spectrum.dart';

class Waterfall extends StatefulWidget {
  final Spectrum data;
  final int base, tuned, center, step;
  final bool busy, expanded;
  final double height;
  final ValueChanged<int> tune;
  final VoidCallback expand;
  final SharedPreferences prefs;
  const Waterfall({
    super.key,
    required this.data,
    required this.base,
    required this.tuned,
    required this.center,
    required this.step,
    required this.busy,
    required this.expanded,
    required this.height,
    required this.tune,
    required this.expand,
    required this.prefs,
  });
  @override
  State<Waterfall> createState() => _WaterfallState();
}

class _WaterfallState extends State<Waterfall> {
  Spectrum get data => widget.data.frozen ?? widget.data;
  ScopeSettings get opt => data.settings;
  Band get band => data.band(widget.center, widget.tuned);
  static const small = TextStyle(
    color: dim,
    fontSize: 12,
    fontWeight: FontWeight.w500,
  );
  void zoom(int direction, {double? anchor}) {
    final next = opt.zoom * (direction > 0 ? 2 : .5);
    if (next < 1 || next > 16) return;
    final old = band;
    setState(() {
      opt.zoom = next.toInt();
      if (opt.zoom == 1) {
        data.pan = null;
      } else if (anchor != null) {
        data.pan =
            old.frequency(anchor) +
            ((.5 - anchor) * sampleRate / opt.zoom).round();
      }
    });
    widget.prefs.setInt('scope.zoom', opt.zoom);
  }

  Future<void> adjust() async {
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      constraints: const BoxConstraints(maxWidth: 510),
      backgroundColor: Colors.white,
      barrierColor: const Color(0x35290424),
      builder: (ctx) => StatefulBuilder(
        builder: (context, update) {
          void change(VoidCallback fn) {
            if (!mounted) return;
            setState(fn);
            update(() {});
          }

          Widget slider(
            String label,
            int value,
            int min,
            int max,
            ValueChanged<int> onChange, {
            String unit = 'dB',
          }) {
            return Column(
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        label,
                        style: const TextStyle(fontWeight: FontWeight.w600),
                      ),
                    ),
                    Text(
                      '$value $unit',
                      style: small.copyWith(color: rose, fontSize: 14),
                    ),
                  ],
                ),
                Slider(
                  value: value.toDouble(),
                  min: min.toDouble(),
                  max: max.toDouble(),
                  divisions: max - min,
                  label: '$value $unit',
                  onChanged: (v) => change(() => onChange(v.round())),
                ),
              ],
            );
          }

          Widget toggle(String name, bool value, ValueChanged<bool> fn) =>
              SwitchListTile.adaptive(
                contentPadding: EdgeInsets.zero,
                dense: true,
                title: Text(
                  name,
                  style: const TextStyle(
                    fontSize: 14,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                value: value,
                onChanged: (v) => change(() => fn(v)),
              );
          return SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(22, 16, 22, 22),
            child: SafeArea(
              top: false,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Row(
                    children: [
                      const Expanded(
                        child: Text(
                          'Espectro y cascada',
                          style: TextStyle(
                            fontSize: 20,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                      ),
                      IconButton(
                        tooltip: 'Cerrar ajustes',
                        onPressed: () => Navigator.pop(ctx),
                        icon: const Icon(Icons.close),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  LayoutBuilder(
                    builder: (context, c) => Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        for (final palette in Palette.values)
                          SizedBox(
                            width: (c.maxWidth - 8) / 2,
                            child: OutlinedButton(
                              style: OutlinedButton.styleFrom(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 9,
                                  vertical: 8,
                                ),
                                backgroundColor: palette == opt.palette
                                    ? const Color(0xfffff2f8)
                                    : Colors.white,
                                side: BorderSide(
                                  color: palette == opt.palette ? rose : edge,
                                ),
                                shape: RoundedRectangleBorder(
                                  borderRadius: BorderRadius.circular(12),
                                ),
                              ),
                              onPressed: () =>
                                  change(() => opt.palette = palette),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  Container(
                                    height: 13,
                                    decoration: BoxDecoration(
                                      borderRadius: BorderRadius.circular(5),
                                      gradient: LinearGradient(
                                        colors: palette.colors,
                                      ),
                                    ),
                                  ),
                                  const SizedBox(height: 4),
                                  Row(
                                    children: [
                                      Expanded(
                                        child: Text(
                                          palette.label,
                                          style: TextStyle(
                                            color: palette == opt.palette
                                                ? rose
                                                : ink,
                                          ),
                                        ),
                                      ),
                                      if (palette == opt.palette)
                                        const Icon(Icons.check, size: 16),
                                    ],
                                  ),
                                ],
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                  const SizedBox(height: 18),
                  const Text(
                    'Historial visible',
                    style: TextStyle(fontWeight: FontWeight.w600),
                  ),
                  const SizedBox(height: 7),
                  SegmentedButton<int>(
                    showSelectedIcon: false,
                    segments: [
                      for (final s in durations)
                        ButtonSegment(value: s, label: Text('$s s')),
                    ],
                    selected: {opt.seconds},
                    onSelectionChanged: (v) =>
                        change(() => opt.seconds = v.first),
                  ),
                  toggle('Nivel de fondo automático', opt.auto, (v) {
                    if (!v) opt.floor = data.low;
                    opt.auto = v;
                  }),
                  if (opt.auto)
                    slider(
                      'Sensibilidad',
                      opt.offset,
                      -15,
                      15,
                      (v) => opt.offset = v,
                    )
                  else
                    slider(
                      'Nivel mínimo',
                      opt.floor,
                      -128,
                      -opt.range,
                      (v) => opt.floor = v,
                      unit: 'dBFS',
                    ),
                  slider('Rango de contraste', opt.range, 12, 60, (v) {
                    opt.range = v;
                    opt.floor = math.min(-v, opt.floor);
                  }),
                  toggle(
                    'Suavizar el espectro',
                    opt.smooth,
                    (v) => opt.smooth = v,
                  ),
                  toggle('Retener máximos', opt.peaks, (v) {
                    opt.peaks = v;
                    data.resetPeaks();
                  }),
                  if (opt.peaks)
                    TextButton.icon(
                      onPressed: () => change(data.resetPeaks),
                      icon: const Icon(Icons.restart_alt),
                      label: const Text('Borrar máximos'),
                    ),
                  const Divider(color: edge),
                  Wrap(
                    alignment: WrapAlignment.spaceBetween,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    runSpacing: 6,
                    children: [
                      TextButton(
                        onPressed: () => change(() {
                          widget.data.settings = data.settings =
                              ScopeSettings();
                          widget.data.pan = data.pan = null;
                          data.resetPeaks();
                          if (widget.data != data) widget.data.resetPeaks();
                        }),
                        child: const Text('Restablecer'),
                      ),
                      FilledButton(
                        onPressed: () => Navigator.pop(ctx),
                        child: const Text('Listo'),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          );
        },
      ),
    );
    if (mounted) opt.save(widget.prefs);
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final width = constraints.maxWidth;
      final narrow = width < 510;
      final short = widget.expanded && MediaQuery.sizeOf(context).height < 500;
      final paused = widget.data.frozen != null;
      final span = band.span % 1000000 == 0
          ? '${band.span ~/ 1000000} MHz'
          : '${band.span ~/ 1000} kHz';
      Widget button(
        String name,
        IconData icon,
        VoidCallback? fn, {
        bool selected = false,
      }) => IconButton(
        tooltip: name,
        icon: Icon(icon, size: 21),
        onPressed: fn,
        style: IconButton.styleFrom(
          foregroundColor: selected ? Colors.white : rose,
          backgroundColor: selected ? rose : null,
          minimumSize: const Size(36, 38),
          padding: const EdgeInsets.all(6),
        ),
      );
      final magnify = Container(
        decoration: BoxDecoration(
          color: const Color(0xfffff2f8),
          borderRadius: BorderRadius.circular(14),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            button(
              'Alejar',
              Icons.remove,
              opt.zoom == 1 ? null : () => zoom(-1),
            ),
            SizedBox(
              width: 35,
              child: Center(
                child: Text(
                  '${opt.zoom}×',
                  style: small.copyWith(
                    fontWeight: FontWeight.w700,
                    color: ink,
                    fontSize: 14,
                  ),
                ),
              ),
            ),
            button('Acercar', Icons.add, opt.zoom == 16 ? null : () => zoom(1)),
          ],
        ),
      );
      final title = Row(
        children: [
          if (width > 310) ...[
            const Icon(Icons.waves_rounded, color: rose, size: 21),
            const SizedBox(width: 7),
          ],
          Expanded(
            child: FittedBox(
              alignment: Alignment.centerLeft,
              fit: BoxFit.scaleDown,
              child: Text(
                paused ? 'En pausa' : 'Espectro',
                style: const TextStyle(
                  fontSize: 18,
                  fontWeight: FontWeight.w700,
                  color: ink,
                ),
              ),
            ),
          ),
          if (!narrow) ...[
            Text(span, style: small),
            const SizedBox(width: 12),
            magnify,
            button(
              'Centrar sintonía',
              Icons.my_location_rounded,
              opt.zoom == 1 ? null : () => setState(() => data.pan = null),
            ),
          ],
          button(
            paused ? 'Reanudar cascada' : 'Pausar cascada',
            paused ? Icons.play_arrow_rounded : Icons.pause_rounded,
            !widget.busy || data.rows.isEmpty
                ? null
                : () => setState(() {
                    if (paused) {
                      widget.data.frozen = null;
                    } else {
                      widget.data.freeze();
                    }
                  }),
            selected: paused,
          ),
          button('Ajustar cascada', Icons.tune_rounded, adjust),
          button(
            widget.expanded ? 'Volver al panel' : 'Ampliar espectro',
            widget.expanded
                ? Icons.fullscreen_exit_rounded
                : Icons.fullscreen_rounded,
            widget.expand,
          ),
        ],
      );
      final top = narrow ? 105 : 54;
      final height = widget.expanded
          ? math.max(175.0, widget.height - top - (short ? 0 : 38))
          : widget.height;
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          title,
          if (narrow)
            Row(
              children: [
                Expanded(child: Text(span, style: small)),
                magnify,
                button(
                  'Centrar sintonía',
                  Icons.my_location_rounded,
                  opt.zoom == 1 ? null : () => setState(() => data.pan = null),
                ),
              ],
            ),
          const SizedBox(height: 10),
          Stack(
            alignment: Alignment.center,
            children: [
              _Plot(
                data: data,
                band: band,
                base: widget.base,
                tuned: data.tuned ?? widget.tuned,
                width: width,
                height: height,
                zoom: (direction, x) => zoom(direction, anchor: x),
                pan: opt.zoom == 1
                    ? null
                    : (dx) => setState(() {
                        final visible = band;
                        data.pan =
                            visible.left +
                            visible.span ~/ 2 -
                            (dx * visible.span).round();
                      }),
                select: !widget.busy || data.rows.isEmpty
                    ? null
                    : (x) {
                        final target = band.channel(
                          x,
                          widget.base,
                          widget.step,
                        );
                        if (target != widget.base) widget.tune(target);
                      },
              ),
              if (data.rows.isEmpty)
                IgnorePointer(
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 14,
                      vertical: 8,
                    ),
                    decoration: BoxDecoration(
                      color: const Color(0xecffffff),
                      borderRadius: BorderRadius.circular(12),
                    ),
                    child: Text(
                      widget.busy
                          ? 'Esperando muestras'
                          : 'Sin conexión al receptor',
                      style: small.copyWith(color: ink),
                    ),
                  ),
                ),
            ],
          ),
          if (!short) ...[
            const SizedBox(height: 12),
            Row(
              children: [
                if (!narrow) ...[
                  for (final (name, color) in [
                    ('Sintonía', rose),
                    ('Voz P25', mint),
                    if (opt.peaks && width > 615)
                      ('Máximos', const Color(0xffdb862d)),
                  ]) ...[
                    Icon(Icons.circle, color: color, size: 8),
                    const SizedBox(width: 5),
                    Text(name, style: small),
                    const SizedBox(width: 14),
                  ],
                  const Spacer(),
                ],
                Text('${data.low}', style: small),
                const SizedBox(width: 7),
                Expanded(
                  flex: 2,
                  child: Container(
                    height: 9,
                    decoration: BoxDecoration(
                      gradient: LinearGradient(colors: opt.palette.colors),
                      borderRadius: BorderRadius.circular(3),
                    ),
                  ),
                ),
                const SizedBox(width: 7),
                Text('${data.high} dBFS', style: small),
              ],
            ),
          ],
        ],
      );
    },
  );
}

class _Plot extends StatefulWidget {
  final Spectrum data;
  final Band band;
  final int base, tuned;
  final double width, height;
  final ValueChanged<double>? select, pan;
  final void Function(int, double) zoom;
  const _Plot({
    required this.data,
    required this.band,
    required this.base,
    required this.tuned,
    required this.width,
    required this.height,
    required this.select,
    required this.pan,
    required this.zoom,
  });
  @override
  State<_Plot> createState() => _PlotState();
}

class _PlotState extends State<_Plot> {
  final raster = Raster();
  ui.Image? bitmap;
  Record? last;
  bool pending = false;
  Offset? cursor;

  @override
  void initState() {
    super.initState();
    render();
  }

  @override
  void didUpdateWidget(_Plot old) {
    super.didUpdateWidget(old);
    render();
  }

  @override
  void dispose() {
    bitmap?.dispose();
    super.dispose();
  }

  void render() {
    final data = widget.data, band = widget.band, opt = data.settings;
    if (data.rows.isEmpty) {
      bitmap?.dispose();
      bitmap = null;
      last = null;
      return;
    }
    if (pending) return;
    final width = math.min(
      (widget.width * 1.4).ceil().clamp(1, 2400),
      data.rows.first.length ~/ band.zoom,
    );
    final key = (
      data,
      data.revision,
      band.left,
      band.zoom,
      width,
      opt.seconds,
      opt.palette,
      data.low,
      opt.range,
    );
    if (width == 0 || key == last) return;
    last = key;
    final pixels = raster.pixels(data, band, width);
    pending = true;
    ui.decodeImageFromPixels(
      pixels.buffer.asUint8List(),
      width,
      opt.seconds * 10,
      ui.PixelFormat.rgba8888,
      (img) {
        pending = false;
        if (!mounted || last != key || data.rows.isEmpty) {
          img.dispose();
        } else {
          setState(() {
            bitmap?.dispose();
            bitmap = img;
          });
        }
        if (mounted) render();
      },
    );
  }

  @override
  Widget build(BuildContext context) => MouseRegion(
    cursor: widget.select == null
        ? SystemMouseCursors.basic
        : SystemMouseCursors.precise,
    onHover: (e) => setState(() => cursor = e.localPosition),
    onExit: (_) {
      if (mounted) setState(() => cursor = null);
    },
    child: Listener(
      onPointerSignal: (event) {
        if (event is PointerScrollEvent && event.scrollDelta.dy != 0) {
          GestureBinding.instance.pointerSignalResolver.register(event, (_) {
            widget.zoom(
              event.scrollDelta.dy < 0 ? 1 : -1,
              event.localPosition.dx / widget.width,
            );
          });
        }
      },
      child: GestureDetector(
        onLongPressStart: (e) => setState(() => cursor = e.localPosition),
        onLongPressMoveUpdate: (e) => setState(() => cursor = e.localPosition),
        onLongPressEnd: (_) => setState(() => cursor = null),
        onTapUp: widget.select == null
            ? null
            : (e) => widget.select!(e.localPosition.dx / widget.width),
        onHorizontalDragUpdate: widget.pan == null
            ? null
            : (e) => widget.pan!(e.delta.dx / widget.width),
        child: RepaintBoundary(
          child: CustomPaint(
            size: Size(widget.width, widget.height),
            painter: Scope(
              widget.data,
              widget.band,
              widget.base,
              widget.tuned,
              bitmap,
              cursor,
            ),
          ),
        ),
      ),
    ),
  );
}
