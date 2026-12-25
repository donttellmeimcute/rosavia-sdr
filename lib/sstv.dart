import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel;
import 'radio.dart';
import 'scope.dart';

const sstvCarriers = {
  'FM': 'FM · 12,5 kHz',
  'FM25': 'FM · 25 kHz',
  'AM': 'AM',
  'USB': 'USB · Banda superior',
  'LSB': 'LSB · Banda inferior',
};

Future<ui.Image> decodeRgba(Uint8List pixels, SstvMode mode) {
  final ready = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    pixels,
    mode.width,
    mode.height,
    ui.PixelFormat.rgba8888,
    ready.complete,
  );
  return ready.future;
}

Future<Uint8List?> choosePicture() async {
  const images = XTypeGroup(
    label: 'Imágenes',
    extensions: ['jpg', 'jpeg', 'png', 'webp', 'bmp'],
    uniformTypeIdentifiers: ['public.image'],
    mimeTypes: ['image/*'],
  );
  final file = await openFile(acceptedTypeGroups: [images]);
  if (file == null) return null;
  if (await file.length() > 40 * 1024 * 1024) {
    throw const FormatException('El archivo supera los 40 MB.');
  }
  return file.readAsBytes();
}

// Decodificar una vez a una resolución acotada. Cada cambio de formato
// vuelve a partir del original, sin reescalar la miniatura anterior.
Future<ui.Image> openPicture(Uint8List bytes) async {
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  try {
    final info = await ui.ImageDescriptor.encoded(buffer);
    try {
      if (info.width * info.height > 80000000) {
        throw const FormatException('La imagen supera los 80 megapíxeles.');
      }
      final codec = await info.instantiateCodec(
        targetWidth: info.width > 1600 ? 1600 : null,
      );
      try {
        return (await codec.getNextFrame()).image;
      } finally {
        codec.dispose();
      }
    } finally {
      info.dispose();
    }
  } finally {
    buffer.dispose();
  }
}

Future<Uint8List> prepareSstv(SstvMode m, ui.Image? source) async {
  final record = ui.PictureRecorder();
  final canvas = Canvas(record);
  final area = Rect.fromLTWH(0, 0, m.width.toDouble(), m.height.toDouble());
  canvas.drawRect(area, Paint()..color = Colors.black);
  if (source == null) {
    const colors = [
      0xffffffff,
      0xffffff00,
      0xff00ffff,
      0xff00ff00,
      0xffff00ff,
      0xffff0000,
      0xff0000ff,
      0xff111111,
    ];
    for (final (i, c) in colors.indexed) {
      final x = i * area.width / 8;
      final w = area.width / 8;
      canvas.drawRect(
        Rect.fromLTWH(x, 0, w, area.height * .8),
        Paint()..color = Color(c),
      );
      final gray = (i * 255 / 7).round();
      canvas.drawRect(
        Rect.fromLTWH(x, area.height * .8, w, area.height * .2),
        Paint()..color = Color.fromARGB(255, gray, gray, gray),
      );
    }
  } else {
    final from = Rect.fromLTWH(
      0,
      0,
      source.width.toDouble(),
      source.height.toDouble(),
    );
    final size = applyBoxFit(BoxFit.contain, from.size, area.size).destination;
    canvas.drawImageRect(
      source,
      from,
      Alignment.center.inscribe(size, area),
      Paint()..filterQuality = FilterQuality.high,
    );
  }
  final picture = record.endRecording();
  try {
    final image = await picture.toImage(m.width, m.height);
    try {
      return (await image.toByteData(
        format: ui.ImageByteFormat.rawRgba,
      ))!.buffer.asUint8List();
    } finally {
      image.dispose();
    }
  } finally {
    picture.dispose();
  }
}

class SstvPreview extends StatefulWidget {
  final SstvMode mode;
  final Uint8List pixels;
  final double maxHeight;
  const SstvPreview(this.mode, this.pixels, {super.key, this.maxHeight = 240});
  @override
  State<SstvPreview> createState() => _SstvPreviewState();
}

class _SstvPreviewState extends State<SstvPreview> {
  ui.Image? image;
  @override
  void initState() {
    super.initState();
    update();
  }

  @override
  void didUpdateWidget(SstvPreview old) {
    super.didUpdateWidget(old);
    if (widget.pixels != old.pixels) update();
  }

  Future<void> update() async {
    final bytes = widget.pixels;
    final result = await decodeRgba(bytes, widget.mode);
    if (!mounted || bytes != widget.pixels) {
      result.dispose();
      return;
    }
    setState(() {
      image?.dispose();
      image = result;
    });
  }

  @override
  void dispose() {
    image?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Center(
    child: ConstrainedBox(
      constraints: BoxConstraints(maxHeight: widget.maxHeight),
      child: AspectRatio(
        aspectRatio: widget.mode.width / widget.mode.height,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(10),
          child: ColoredBox(
            color: const Color(0xff251926),
            child: RawImage(
              image: image,
              fit: BoxFit.contain,
              filterQuality: FilterQuality.low,
            ),
          ),
        ),
      ),
    ),
  );
}

class SstvReception extends StatelessWidget {
  final SstvFrame? frame;
  final bool live;
  const SstvReception({super.key, required this.frame, required this.live});
  Future<void> save(BuildContext context, SstvFrame f) async {
    final bar = ScaffoldMessenger.of(context);
    final useShareSheet = Theme.of(context).platform == TargetPlatform.iOS;
    try {
      final file = useShareSheet
          ? null
          : await getSaveLocation(
              suggestedName:
                  'SSTV-${f.hz}-${DateTime.now().millisecondsSinceEpoch}.png',
              acceptedTypeGroups: const [
                XTypeGroup(label: 'PNG', extensions: ['png']),
              ],
            );
      if (file == null && !useShareSheet) return;
      final image = await decodeRgba(f.rgba, f.mode);
      try {
        final png = await image.toByteData(format: ui.ImageByteFormat.png);
        final bytes = png!.buffer.asUint8List(
          png.offsetInBytes,
          png.lengthInBytes,
        );
        if (file == null) {
          await const MethodChannel(
            'rosavia/sstv',
          ).invokeMethod<void>('exportPNG', bytes);
          return;
        }
        final path = file.path.toLowerCase().endsWith('.png')
            ? file.path
            : '${file.path}.png';
        await File(path).writeAsBytes(bytes);
        if (bar.mounted) {
          bar.showSnackBar(SnackBar(content: Text('Imagen guardada en $path')));
        }
      } finally {
        image.dispose();
      }
    } catch (_) {
      if (bar.mounted) {
        bar.showSnackBar(
          const SnackBar(content: Text('No se pudo guardar el PNG.')),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final f = frame;
    final useShareSheet = Theme.of(context).platform == TargetPlatform.iOS;
    const secondary = TextStyle(color: dim, fontSize: 13, height: 1.4);
    final done = f != null && f.rows == f.mode.height;
    final state = done
        ? 'Completa'
        : f?.lost == true
        ? 'Sin sincronía'
        : live
        ? 'Recibiendo'
        : 'Parcial';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            const Icon(Icons.satellite_alt_rounded, color: rose, size: 21),
            const SizedBox(width: 9),
            Expanded(
              child: Text(
                f == null ? 'SSTV · Automático' : 'SSTV · ${f.mode.name}',
                style: const TextStyle(
                  color: ink,
                  fontSize: 17,
                  fontWeight: FontWeight.w700,
                ),
              ),
            ),
            if (f != null)
              Text(
                state,
                style: TextStyle(
                  color: done ? const Color(0xff087769) : rose,
                  fontWeight: FontWeight.w600,
                ),
              ),
          ],
        ),
        const SizedBox(height: 10),
        if (f == null)
          const Text(
            'Pulsa Escuchar antes de que empiece la imagen. Rosavia identifica el formato por su cabecera en FM, AM, USB o LSB.',
            style: secondary,
          )
        else ...[
          Text(
            '${mhz(f.hz)} MHz · ${f.carrier} · ${f.mode.size} · ${f.rows}/${f.mode.height} líneas',
            style: secondary,
          ),
          const SizedBox(height: 12),
          SstvPreview(f.mode, f.rgba, maxHeight: 385),
          const SizedBox(height: 10),
          LinearProgressIndicator(
            value: f.rows / f.mode.height,
            color: done ? mint : rose,
            backgroundColor: const Color(0xfff4e5ed),
            borderRadius: BorderRadius.circular(4),
            minHeight: 5,
          ),
          const SizedBox(height: 10),
          Wrap(
            spacing: 10,
            runSpacing: 6,
            children: [
              if (Platform.isWindows ||
                  Platform.isLinux ||
                  Platform.isMacOS ||
                  useShareSheet)
                OutlinedButton.icon(
                  onPressed: f.rows > 0 ? () => save(context, f) : null,
                  icon: const Icon(Icons.download_rounded),
                  label: Text(
                    useShareSheet ? 'Guardar o compartir PNG' : 'Guardar PNG',
                  ),
                ),
              TextButton.icon(
                icon: const Icon(Icons.zoom_in_rounded),
                label: const Text('Ampliar'),
                onPressed: () => showDialog<void>(
                  context: context,
                  builder: (ctx) => Dialog(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Align(
                          alignment: Alignment.centerRight,
                          child: CloseButton(
                            onPressed: () => Navigator.pop(ctx),
                          ),
                        ),
                        Flexible(
                          child: InteractiveViewer(
                            maxScale: 8,
                            child: SstvPreview(f.mode, f.rgba, maxHeight: 900),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }
}
