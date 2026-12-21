import 'dart:collection';
import 'dart:math' as math;
import 'dart:typed_data';
import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';

const sampleRate = 6000000;
const scales = [1, 2, 4, 8, 16];
const durations = [6, 15, 30];

enum Palette {
  aurora('Aurora', [
    0xff0a102b,
    0xff182154,
    0xff4040a1,
    0xffa23c9d,
    0xfff26490,
    0xffffae71,
    0xfffff8c7,
  ]),
  ocean('Océano', [
    0xff031126,
    0xff092d60,
    0xff0c5a9b,
    0xff139dcc,
    0xff33eed7,
    0xffeaffab,
    0xffffffff,
  ]),
  rose('Rosa claro', [
    0xfffffafd,
    0xfff9e2ef,
    0xffe9b4d6,
    0xffd96faa,
    0xffbe216a,
    0xff82144a,
    0xff35122e,
  ]),
  fire('Ámbar', [
    0xff190d1e,
    0xff410e36,
    0xff891546,
    0xffca3b35,
    0xffff9025,
    0xffffd360,
    0xffffffe6,
  ]);

  final String label;
  final List<int> stops;
  const Palette(this.label, this.stops);
  List<Color> get colors => stops.map(Color.new).toList();

  // Las imágenes RGBA se rellenan con palabras de 32 bits en little endian.
  Uint32List table(int low, int range) {
    final lut = Uint32List(256);
    for (int i = 0; i < 256; i++) {
      final pos =
          ((i / 2 - 128 - low) / range).clamp(0.0, 1.0) * (stops.length - 1);
      final a = pos.floor(), b = pos.ceil();
      final v = Color.lerp(
        Color(stops[a]),
        Color(stops[b]),
        pos - a,
      )!.toARGB32();
      lut[i] =
          0xff000000 | ((v & 255) << 16) | (v & 0xff00) | ((v >> 16) & 255);
    }
    return lut;
  }
}

class ScopeSettings {
  Palette palette = Palette.aurora;
  int seconds = 15, zoom = 1, range = 34, offset = 0, floor = -90;
  bool auto = true, peaks = false, smooth = true;
  ScopeSettings();
  ScopeSettings.load(SharedPreferences prefs) {
    final index = prefs.getInt('scope.palette') ?? 0;
    if (index >= 0 && index < Palette.values.length) {
      palette = Palette.values[index];
    }
    final z = prefs.getInt('scope.zoom'), s = prefs.getInt('scope.seconds');
    if (scales.contains(z)) zoom = z!;
    if (durations.contains(s)) seconds = s!;
    range = (prefs.getInt('scope.range') ?? range).clamp(12, 60);
    floor = (prefs.getInt('scope.floor') ?? floor).clamp(-128, -range);
    offset = (prefs.getInt('scope.offset') ?? offset).clamp(-15, 15);
    auto = prefs.getBool('scope.auto') ?? auto;
    peaks = prefs.getBool('scope.peaks') ?? peaks;
    smooth = prefs.getBool('scope.smooth') ?? smooth;
  }
  void save(SharedPreferences prefs) {
    prefs.setInt('scope.palette', palette.index);
    prefs.setInt('scope.zoom', zoom);
    prefs.setInt('scope.seconds', seconds);
    prefs.setInt('scope.range', range);
    prefs.setInt('scope.floor', floor);
    prefs.setInt('scope.offset', offset);
    prefs.setBool('scope.auto', auto);
    prefs.setBool('scope.smooth', smooth);
    prefs.setBool('scope.peaks', peaks);
  }
}

// Intervalo visible dentro del mismo flujo I/Q, sin resintonizar el Pluto.
class Band {
  final int center, focus, zoom;
  const Band(this.center, this.focus, this.zoom);
  int get span => sampleRate ~/ zoom;
  int get left =>
      (focus - span ~/ 2).clamp(center - 3000000, center + 3000000 - span);
  double x(int hz) => (hz - left) / span;
  int frequency(double x) => left + (span * x.clamp(0, 1)).round();
  int first(int length) => ((left - center + 3000000) * length / sampleRate)
      .round()
      .clamp(0, length - length ~/ zoom);
  int channel(double x, int base, int step) =>
      base + ((frequency(x) - base) / step).round() * step;
}

class Spectrum {
  ScopeSettings settings;
  Spectrum(this.settings);
  final rows = ListQueue<Uint8List>();
  static const limit = 300;
  int? center, tuned, pan;
  int sequence = -1;
  int revision = 0;
  int channelWidth = 12500;
  Spectrum? frozen;
  void freeze() {
    frozen = Spectrum(settings)
      ..channelWidth = channelWidth
      ..center = center
      ..tuned = tuned
      ..pan = pan
      ..noise = noise
      ..sequence = sequence
      ..maxes = Uint8List.fromList(maxes)
      ..average = Float32List.fromList(average)
      ..rows.addAll(rows);
  }

  double? noise;
  Uint8List maxes = Uint8List(0);
  Float32List average = Float32List(0);
  int get low =>
      (settings.auto
              ? (noise ?? -84).round() - 5 - settings.offset
              : settings.floor)
          .clamp(-128, -settings.range);
  int get high => low + settings.range;
  Band band(int lo, int hz) =>
      Band(center ?? lo, pan ?? tuned ?? hz, settings.zoom);

  void reset({bool keepFrozen = false}) {
    if (!keepFrozen) frozen = null;
    rows.clear();
    average = Float32List(0);
    maxes = Uint8List(0);
    center = tuned = pan = null;
    noise = null;
    sequence = -1;
    revision++;
  }

  void resetPeaks() {
    maxes = rows.isEmpty ? Uint8List(0) : Uint8List.fromList(rows.first);
    revision++;
  }

  void push(List bins, int seq, int lo, int hz) {
    if (bins.isEmpty || (center == lo && seq <= sequence)) return;
    if (center != lo || (rows.isNotEmpty && rows.first.length != bins.length)) {
      reset(keepFrozen: true);
    }
    final row = Uint8List.fromList(bins.cast<int>());
    if (rows.isEmpty) {
      average = Float32List(row.length);
      maxes = Uint8List(row.length);
    } else {
      // No inventar muestras repetidas si se pierde una actualización.
      for (int i = 1; i < math.min(seq - sequence, limit); i++) {
        rows.addFirst(Uint8List(0));
      }
    }
    final histogram = Uint32List(256);
    for (int i = 0; i < row.length; i++) {
      final v = row[i];
      histogram[v]++;
      if (v > maxes[i]) maxes[i] = v;
      average[i] = rows.isEmpty ? v.toDouble() : average[i] * .62 + v * .38;
    }
    int median = 0, n = 0;
    while (median < 255 && (n += histogram[median]) < row.length / 2) {
      median++;
    }
    final db = median / 2 - 128;
    noise = noise == null ? db : noise! * .90 + db * .10;
    if (hz != tuned) pan = null;
    center = lo;
    tuned = hz;
    sequence = seq;
    rows.addFirst(row);
    while (rows.length > limit) {
      rows.removeLast();
    }
    revision++;
  }

  /// El máximo por píxel evita que una portadora de un bin desaparezca al reducir.
  static Uint8List reduce(List<num> data, Band band, int width) {
    final n = data.length ~/ band.zoom, first = band.first(data.length);
    final result = Uint8List(width);
    for (int i = 0; i < width; i++) {
      final start = first + i * n ~/ width;
      final end = first + (i + 1) * n ~/ width;
      num v = data[start];
      for (int j = start + 1; j < end; j++) {
        if (data[j] > v) v = data[j];
      }
      result[i] = v.round();
    }
    return result;
  }
}

// Una caché por fila y ventana. El movimiento vertical solo necesita reducir
// una fila nueva, aunque en pantalla haya cientos de filas.
class Raster {
  var _cache = Expando<Uint8List>();
  (int, int, int)? _key;
  Uint32List pixels(Spectrum data, Band band, int width) {
    final key = (band.left, band.zoom, width);
    if (_key != key) _cache = Expando<Uint8List>();
    final settings = data.settings;
    final height = settings.seconds * 10;
    final lut = settings.palette.table(data.low, settings.range);
    final output = Uint32List(width * height);
    int offset = 0;
    for (final row in data.rows.take(height)) {
      if (row.isEmpty) {
        offset += width;
        continue;
      }
      final values = _cache[row] ??= Spectrum.reduce(row, band, width);
      for (final v in values) {
        output[offset++] = lut[v];
      }
    }
    _key = key;
    return output;
  }
}
