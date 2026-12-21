import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/main.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'widget_test.dart' show TestRadio;

void main() {
  for (final w in [320, 1220]) {
    testWidgets('Filtro por modo y PTT simulado a $w px', (t) async {
      t.view.physicalSize = Size(w.toDouble(), 880);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      SharedPreferences.setMockInitialValues({'ip': '192.0.2.1'});
      final prefs = await SharedPreferences.getInstance();
      final radio = TestRadio();
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await t.pumpWidget(Rosavia(radio, prefs));
      Future<void> press(Finder widget) async {
        await t.ensureVisible(widget);
        await t.pumpAndSettle();
        await t.tap(widget);
        await t.pumpAndSettle();
      }

      Future<void> select(String key, String name) async {
        await press(find.byKey(ValueKey(key)));
        await press(find.text(name).last);
      }

      await select('Modo RX', 'P25');
      await select('Ancho de canal', '8 kHz');
      expect(radio.filterMode, 4);
      expect(radio.filterWidth, 8000);
      expect(prefs.getInt('bw.4'), 8000);
      await select('Modo RX', 'FM comercial');
      expect(radio.filterWidth, 0);
      await select('Ancho de canal', '150 kHz');
      expect(radio.filterWidth, 150000);
      await select('Modo RX', 'P25');
      expect(radio.filterWidth, 8000);
      await select('Modo RX', 'TETRA TMO');
      expect(radio.filterMode, 10);
      await select('Modo RX', 'TETRAPOL UHF');
      expect(radio.filterMode, 11);
      await select('Modo RX', 'TETRA DMO');
      expect(radio.filterMode, 12);
      await press(find.text('TX'));
      expect(find.text("TETRAPOL UHF"), findsNothing);
      expect(find.text('Bloqueado'), findsOneWidget);
      await press(find.text('Habilitar PTT'));
      expect(find.text('Habilitar'), findsNothing);
      for (final (name, field) in [
        ('P25 fase 1', 'P25-nac'),
        ('M17', 'M17-call'),
        ('DMR simplex', 'DMR-color'),
        ('TETRA DMO', 'DMO-mnc'),
        ('NXDN 4800', 'NX48-ran'),
        ('NXDN 9600', 'NX96-ran'),
        ('YSF V/D 1', 'YSF1-call'),
        ('YSF V/D 2', 'YSF2-call'),
        ('YSF FR', 'YSFFR-call'),
        ('AM', 'AM-hz'),
        ('FM estrecha', 'FM-hz'),
      ]) {
        await select('tx-mode', name);
        expect(find.byKey(ValueKey(field)), findsOneWidget);
      }
      expect(radio.txRequests, isEmpty);
      await press(find.text('Probar micrófono'));
      expect(radio.txRequests.single['live'], false);
      await press(find.text('Detener prueba'));
      await t.pump(const Duration(milliseconds: 150));
      expect(radio.active, false);
      await t.enterText(find.byKey(const ValueKey('FM-hz')), '145,500');
      await press(find.text('Habilitar PTT'));
      await press(find.text('Habilitar'));
      expect(radio.txRequests, hasLength(1));
      Future<TestGesture> hold() async {
        final pad = find.text('Mantén pulsado para hablar');
        await t.ensureVisible(pad);
        await t.pumpAndSettle();
        final touch = await t.startGesture(t.getCenter(pad));
        await t.pump(const Duration(milliseconds: 650));
        await t.pump(const Duration(milliseconds: 100));
        expect(radio.active, true);
        expect(radio.keyEvents.last, true);
        return touch;
      }

      final first = await hold();
      expect(radio.txRequests.last['live'], true);
      expect(radio.txRequests.last['hz'], 145500000);
      await first.up();
      await t.pump(const Duration(milliseconds: 150));
      expect(radio.active, false);
      final second = await hold();
      await second.cancel();
      await t.pump(const Duration(milliseconds: 150));
      expect(radio.active, false);
      final third = await hold();
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      await t.pump(const Duration(milliseconds: 150));
      expect(radio.active, false);
      expect(radio.keyEvents.last, false);
      expect(find.text('Bloqueado'), findsOneWidget);
      await third.up();
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await select('tx-mode', 'TETRA DMO');
      for (final (name, value) in [
        ('hz', '430.5'),
        ('id', '100'),
        ('group', '70100'),
        ('mcc', '1'),
        ('mnc', '16384'),
      ]) {
        await t.enterText(find.byKey(ValueKey('DMO-$name')), value);
      }
      await press(find.text('Habilitar PTT'));
      expect(find.text('Habilitar'), findsNothing);
      await t.enterText(find.byKey(const ValueKey('DMO-mnc')), '12');
      await press(find.text('Habilitar PTT'));
      await press(find.text('Habilitar'));
      final gesture = await hold();
      final req = radio.txRequests.last;
      expect(req['mode'], 'DMO');
      expect(req['hz'], 430500000);
      expect(req['id'], 100);
      expect(req['group'], 70100);
      expect(req['mcc'], 1);
      expect(req['mnc'], 12);
      await gesture.moveBy(const Offset(-480, -180));
      await t.pump(const Duration(milliseconds: 150));
      expect(radio.active, false);
      await gesture.up();
      await t.pumpWidget(const SizedBox.shrink());
    });
  }
}
