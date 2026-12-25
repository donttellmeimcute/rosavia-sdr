import 'dart:convert';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/satellites.dart';
import 'package:shared_preferences/shared_preferences.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('El Doppler sube al acercarse y baja al alejarse', () {
    expect(dopplerHz(145800000, -7.0), 3404);
    expect(dopplerHz(145800000, 7.0), -3404);
    expect(dopplerHz(437800000, 0), 0);
  });
  test(
    'La corrección se aplica sobre la frecuencia nominal sin acumularse',
    () async {
      SharedPreferences.setMockInitialValues({});
      final offsets = <int>[];
      final s = SatelliteTracker(
        await SharedPreferences.getInstance(),
        offsets.add,
      );
      s.setFrequency(145800000);
      s.point = {'rate': -7.0};
      s.track(true);
      s.correct();
      s.setFrequency(291600000);
      s.track(false);
      expect(offsets, [3404, 6809, 0]);
      s.dispose();
    },
  );
  testWidgets('Se recalculan los pases al mover la estación', (tester) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    SharedPreferences.setMockInitialValues({'orbitTime.25544': now});
    final tracker = SatelliteTracker(
      await SharedPreferences.getInstance(),
      (_) {},
    );
    tracker.catalog[25544] = {
      'OBJECT_NAME': 'ISS',
      'EPOCH': DateTime.now().toUtc().toIso8601String().substring(0, 19),
    };
    tracker.setFrequency(145800000);
    final messenger = tester.binding.defaultBinaryMessenger;
    final forecasts = <double>[];
    messenger.setMockMethodCallHandler(SatelliteTracker.bridge, (call) async {
      if (call.method != 'solve') return null;
      final args = call.arguments as List;
      if (args.last == true) {
        forecasts.add(args[1]);
        return jsonEncode({
          'passes': [
            {
              'start': now / 1000 + 600,
              'stop': now / 1000 + 1200,
              'rise': 55,
              'set': 230,
              'peak': args[1],
              'open': false,
            },
          ],
        });
      }
      return jsonEncode({'az': 100, 'el': 20, 'rate': -7.0, 'km': 1200});
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SatelliteTracker.bridge, null),
    );
    await tester.pumpWidget(
      MaterialApp(home: SatellitePage(tracker, tracker.setFrequency)),
    );
    await tester.pumpAndSettle();
    tracker.manual(19.0, -99.0);
    await tester.pumpAndSettle();
    expect(find.text('Sobre el horizonte'), findsOneWidget);
    expect(find.text('Máx. 19.0°'), findsOneWidget);
    tracker.manual(22.0, -99.0);
    await tester.pumpAndSettle();
    expect(forecasts, [19.0, 22.0]);
    expect(find.text('Máx. 22.0°'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    tracker.closePage();
    tracker.dispose();
  });
}
