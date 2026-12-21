import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/main.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'widget_test.dart' show TestRadio;

void main() {
  for (final w in [320, 390, 820, 1220]) {
    testWidgets('Ganancia RX manual, automática y restauración a $w px', (
      t,
    ) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = Size(w.toDouble(), 860);
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      SharedPreferences.setMockInitialValues({});
      final r = TestRadio();
      await t.pumpWidget(Rosavia(r, await SharedPreferences.getInstance()));
      Future<void> tap(Finder f) async {
        await t.ensureVisible(f);
        await t.pumpAndSettle();
        await t.tap(f);
        await t.pump(const Duration(milliseconds: 160));
        await t.pumpAndSettle();
      }

      final mode = find.byKey(const ValueKey('rx-mode'));
      final slider = find.byKey(const ValueKey('rx-gain'));
      expect(mode, findsNothing);
      await tap(find.text('Escuchar'));
      expect(r.requests, isEmpty);
      expect(find.text('46 dB'), findsOneWidget);
      expect(slider, findsNothing);
      await tap(mode);
      await tap(find.text('Manual').last);
      expect(r.requests.single, (0, 46));
      expect(find.text('-3 a 71 dB'), findsOneWidget);
      await tap(find.byTooltip('Subir ganancia RX'));
      expect(r.gainValue, 47);
      await tap(find.byTooltip('Bajar ganancia RX'));
      expect(r.gainValue, 46);
      await tap(slider);
      expect(r.gainValue, 34);
      await tap(mode);
      await tap(find.text('AGC rápido').last);
      expect(r.gainMode, 2);
      expect(slider, findsNothing);
      await tap(mode);
      await tap(find.text('AGC híbrido').last);
      expect(r.gainMode, 3);
      await tap(find.byTooltip('Restaurar ganancia inicial'));
      expect(r.requests.last, (-1, 0));
      expect(r.gainMode, 1);
      expect(r.active, true);
      expect(r.freq, 100000000);
      await tap(find.text('Detener'));
      expect(mode, findsNothing);
    });
  }
}
