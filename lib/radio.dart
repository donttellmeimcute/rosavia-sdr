import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'package:ffi/ffi.dart';

abstract interface class Receiver {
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
  final DynamicLibrary _lib = Platform.isIOS
      ? DynamicLibrary.process()
      : DynamicLibrary.open(
          Platform.isWindows ? 'rosavia.dll' : 'librosavia.so',
        );
  late final _start = _lib
      .lookupFunction<Int32 Function(Uint32, Int64), int Function(int, int)>(
        'rv_start',
      );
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
  late final _key = _lib
      .lookupFunction<Void Function(Int32), void Function(int)>('rv_key');
  @override
  void filter(int mode, int width) => _filter(mode, width);
  @override
  bool transmit(int address, Map<String, dynamic> config) {
    final bytes = utf8.encode(jsonEncode(config));
    final ptr = calloc<Uint8>(bytes.length);
    try {
      ptr.asTypedList(bytes.length).setAll(0, bytes);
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
