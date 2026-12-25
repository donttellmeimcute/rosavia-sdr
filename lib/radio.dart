import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';
import 'package:ffi/ffi.dart';

class SstvMode {
  final int id, width, height, ms;
  final String name;
  const SstvMode(this.id, this.name, this.width, this.height, this.ms);
  String get duration {
    final seconds = (ms / 1000).ceil();
    if (seconds < 60) return '$seconds s';
    return '${seconds ~/ 60} min ${seconds % 60} s';
  }

  String get size => '$width × $height';
}

class SstvFrame {
  final int seq, rows, hz;
  final String carrier;
  final bool lost;
  final SstvMode mode;
  final Uint8List rgba;
  const SstvFrame(
    this.seq,
    this.mode,
    this.rows,
    this.carrier,
    this.lost,
    this.hz,
    this.rgba,
  );
}

abstract interface class Receiver {
  List<SstvMode> get sstvModes;
  Future<Uint8List?> simulate(int id, String carrier, Uint8List source);
  SstvFrame? image(int seq);
  bool start(int address, int hz);
  void stop();
  void set(int hz, int volume, bool follow);
  void tone();
  void squelch(int db);
  void gain(int mode, int db);
  void filter(int mode, int width);
  bool transmit(int address, Map<String, dynamic> config);
  void ptt(bool down);
  Map<String, dynamic> read();
  void dispose();
}

class PlutoRadio implements Receiver {
  static final DynamicLibrary _lib = Platform.isIOS
      ? DynamicLibrary.process()
      : DynamicLibrary.open(
          Platform.isWindows ? 'rosavia.dll' : 'librosavia.so',
        );
  late final doppler = _lib
      .lookupFunction<Void Function(Int32), void Function(int)>('rv_doppler');
  late final _start = _lib
      .lookupFunction<Int32 Function(Uint32, Int64), int Function(int, int)>(
        'rv_start',
      );
  @override
  Future<Uint8List?> simulate(int id, String carrier, Uint8List source) =>
      Isolate.run(() {
        const carriers = ['FM', 'FM25', 'AM', 'USB', 'LSB'];
        final loop = _lib
            .lookupFunction<
              Int32 Function(Uint32, Uint32, Pointer<Uint8>, UintPtr),
              int Function(int, int, Pointer<Uint8>, int)
            >('rv_sstv_loop');
        final pixels = calloc<Uint8>(source.length);
        try {
          final data = pixels.asTypedList(source.length)..setAll(0, source);
          return loop(id, carriers.indexOf(carrier), pixels, source.length) == 1
              ? Uint8List.fromList(data)
              : null;
        } finally {
          calloc.free(pixels);
        }
      });
  late final _set = _lib
      .lookupFunction<
        Void Function(Int64, Uint32, Int32),
        void Function(int, int, int)
      >('rv_set');
  late final _filter = _lib
      .lookupFunction<Void Function(Uint32, Uint32), void Function(int, int)>(
        'rv_filter',
      );
  late final _tx = _lib
      .lookupFunction<
        Int32 Function(Uint32, Pointer<Uint8>, UintPtr),
        int Function(int, Pointer<Uint8>, int)
      >('rv_tx');
  late final _txImage = _lib
      .lookupFunction<
        Int32 Function(
          Uint32,
          Pointer<Uint8>,
          UintPtr,
          Pointer<Uint8>,
          UintPtr,
        ),
        int Function(int, Pointer<Uint8>, int, Pointer<Uint8>, int)
      >('rv_tx_image');
  late final _image = _lib
      .lookupFunction<
        UintPtr Function(Uint32, Pointer<Uint8>, UintPtr),
        int Function(int, Pointer<Uint8>, int)
      >('rv_sstv_read');
  late final _catalog = _lib
      .lookupFunction<
        UintPtr Function(Pointer<Uint8>, UintPtr),
        int Function(Pointer<Uint8>, int)
      >('rv_sstv_modes');
  late final Map<String, dynamic> _formats = jsonDecode(
    utf8.decode(_buf.asTypedList(_catalog(_buf, capacity))),
  );
  @override
  late final List<SstvMode> sstvModes = [
    for (final m in _formats['modes'])
      SstvMode(m['id'], m['name'], m['w'], m['h'], m['ms']),
  ];
  static const _pictureSize = 28 + 800 * 616 * 4;
  Pointer<Uint8>? _picture;
  @override
  SstvFrame? image(int seq) {
    final p = _picture ??= calloc<Uint8>(_pictureSize);
    final n = _image(seq, p, _pictureSize);
    if (n < 28) return null;
    final bytes = p.asTypedList(n);
    final header = ByteData.sublistView(bytes);
    int word(int index) => header.getUint32(index * 4, Endian.little);
    final mode = sstvModes.where((m) => m.id == word(1)).firstOrNull;
    if (mode == null ||
        n != 28 + mode.width * mode.height * 4 ||
        word(2) > mode.height) {
      return null;
    }
    return SstvFrame(
      word(0),
      mode,
      word(2),
      _formats['carriers'][word(3)],
      word(4) != 0,
      header.getUint64(20, Endian.little),
      bytes.sublist(28),
    );
  }

  late final _key = _lib
      .lookupFunction<Void Function(Int32), void Function(int)>('rv_key');
  @override
  void filter(int mode, int width) => _filter(mode, width);
  @override
  bool transmit(int address, Map<String, dynamic> config) {
    final settings = Map.of(config);
    final pixels = settings.remove('rgba') as Uint8List?;
    final bytes = utf8.encode(jsonEncode(settings));
    final ptr = calloc<Uint8>(bytes.length);
    try {
      ptr.asTypedList(bytes.length).setAll(0, bytes);
      if (pixels != null) {
        final image = calloc<Uint8>(pixels.length);
        try {
          image.asTypedList(pixels.length).setAll(0, pixels);
          return _txImage(address, ptr, bytes.length, image, pixels.length) ==
              1;
        } finally {
          calloc.free(image);
        }
      }
      return _tx(address, ptr, bytes.length) == 1;
    } finally {
      calloc.free(ptr);
    }
  }

  @override
  void ptt(bool down) => _key(down ? 1 : 0);
  late final _gain = _lib
      .lookupFunction<Void Function(Int32, Int32), void Function(int, int)>(
        'rv_gain',
      );
  @override
  void gain(int mode, int db) => _gain(mode, db);
  late final _sql = _lib
      .lookupFunction<Void Function(Int32), void Function(int)>('rv_sql');
  @override
  void squelch(int db) => _sql(db);
  late final _tone = _lib.lookupFunction<Void Function(), void Function()>(
    'rv_tone',
  );
  late final _stop = _lib.lookupFunction<Void Function(), void Function()>(
    'rv_stop',
  );
  late final _read = _lib
      .lookupFunction<
        UintPtr Function(Pointer<Uint8>, UintPtr),
        int Function(Pointer<Uint8>, int)
      >('rv_state');
  static const capacity = 32768;
  final _buf = calloc<Uint8>(capacity);
  @override
  bool start(int address, int hz) => _start(address, hz) == 1;
  @override
  void stop() => _stop();
  @override
  void tone() => _tone();
  @override
  void set(int hz, int volume, bool follow) => _set(hz, volume, follow ? 1 : 0);
  @override
  Map<String, dynamic> read() {
    final n = _read(_buf, capacity);
    return n == 0
        ? {}
        : jsonDecode(utf8.decode(_buf.asTypedList(n))) as Map<String, dynamic>;
  }

  @override
  void dispose() {
    _stop();
    if (_picture != null) calloc.free(_picture!);
    calloc.free(_buf);
  }
}

int? addressOf(String text) {
  final a = InternetAddress.tryParse(text.trim());
  if (a == null ||
      a.type != InternetAddressType.IPv4 ||
      a.isMulticast ||
      a.isLoopback ||
      a.rawAddress.first == 0 ||
      a.rawAddress.first == 255) {
    return null;
  }
  return a.rawAddress.fold<int>(0, (v, x) => (v << 8) | x);
}

int? hzOf(String text) {
  final v = double.tryParse(text.trim().replaceAll(',', '.'));
  return v != null && v >= 70 && v <= 6000 ? (v * 1000000).round() : null;
}

String mhz(int hz) => (hz / 1000000).toStringAsFixed(hz % 100 == 0 ? 4 : 6);
