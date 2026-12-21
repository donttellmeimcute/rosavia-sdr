// flutter test tool/icons.dart
import 'dart:io';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui';
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/scope.dart';

Future<Uint8List> draw(int n) async {
  final rec = PictureRecorder();
  Mark().paint(Canvas(rec), Size.square(n.toDouble()));
  final bitmap = await rec.endRecording().toImage(n, n);
  final result = (await bitmap.toByteData(
    format: ImageByteFormat.png,
  ))!.buffer.asUint8List();
  bitmap.dispose();
  return result;
}

void main() {
  test('Exportar el emblema del receptor', () async {
    const root = 'ios/Runner/Assets.xcassets/AppIcon.appiconset';
    final items = jsonDecode(
      File('$root/Contents.json').readAsStringSync(),
    )['images'];
    for (final item in items) {
      final n =
          (double.parse(item['size'].split('x')[0]) *
                  int.parse(item['scale'][0]))
              .round();
      final name = item['filename'];
      File('$root/$name').writeAsBytesSync(await draw(n));
    }
    for (final (type, n) in [
      ('mdpi', 48),
      ('hdpi', 72),
      ('xhdpi', 96),
      ('xxhdpi', 144),
      ('xxxhdpi', 192),
    ]) {
      File(
        'android/app/src/main/res/mipmap-$type/ic_launcher.png',
      ).writeAsBytesSync(await draw(n));
    }
    final ico = await draw(256);
    final header = ByteData(22)
      ..setUint16(2, 1, Endian.little)
      ..setUint16(4, 1, Endian.little)
      ..setUint16(10, 1, Endian.little)
      ..setUint16(12, 32, Endian.little)
      ..setUint32(14, ico.length, Endian.little)
      ..setUint32(18, 22, Endian.little);
    File(
      'windows/runner/resources/app_icon.ico',
    ).writeAsBytesSync([...header.buffer.asUint8List(), ...ico]);
  });
}
