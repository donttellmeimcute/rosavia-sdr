import 'dart:typed_data';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodCall, MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/main.dart';
import 'package:rosavia/radio.dart';
import 'package:rosavia/sstv.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'widget_test.dart' show TestRadio;

void main() {
  testWidgets('iPhone comparte una recepción como PNG en su tamaño original', (
    t,
  ) async {
    t.view.physicalSize = const Size(375, 812);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.resetPhysicalSize);
    addTearDown(t.view.resetDevicePixelRatio);
    const channel = MethodChannel('rosavia/sstv');
    final messenger = t.binding.defaultBinaryMessenger;
    MethodCall? shared;
    messenger.setMockMethodCallHandler(channel, (call) async {
      shared = call;
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final frame = SstvFrame(
      1,
      TestRadio().sstvModes.first,
      240,
      'FM',
      false,
      145000000,
      Uint8List(320 * 240 * 4),
    );
    await t.pumpWidget(
      MaterialApp(
        theme: ThemeData(platform: TargetPlatform.iOS),
        home: Scaffold(body: SstvReception(frame: frame, live: false)),
      ),
    );
    final button = find.text('Guardar o compartir PNG');
    expect(button, findsOneWidget);
    await t.runAsync(() async {
      await t.tap(button);
      for (int n = 0; n < 100 && shared == null; n++) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
    });
    await t.pump();
    expect(shared?.method, 'exportPNG');
    final bytes = shared!.arguments as Uint8List;
    expect(bytes.take(8), [137, 80, 78, 71, 13, 10, 26, 10]);
    final header = ByteData.sublistView(bytes);
    expect(header.getUint32(16), 320);
    expect(header.getUint32(20), 240);
    expect(t.takeException(), isNull);
  });

  for (final w in [320, 1220]) {
    testWidgets('SSTV automática y PTT de una imagen a $w px', (t) async {
      t.view.physicalSize = Size(w.toDouble(), 860);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      SharedPreferences.setMockInitialValues({'ip': '192.0.2.1'});
      final prefs = await SharedPreferences.getInstance();
      final radio = TestRadio();
      await t.pumpWidget(Rosavia(radio, prefs));
      Future<void> press(Finder f) async {
        await t.ensureVisible(f);
        await t.pumpAndSettle();
        await t.tap(f);
        await t.pumpAndSettle();
      }

      Future<void> select(String key, String value) async {
        await press(find.byKey(ValueKey(key)));
        await press(find.text(value).last);
      }

      await select('Modo RX', 'SSTV · Auto');
      expect(radio.filterMode, 13);
      expect(find.text('SSTV · Automático'), findsOneWidget);
      radio.frame = SstvFrame(
        1,
        radio.sstvModes.first,
        240,
        'FM',
        false,
        145000000,
        Uint8List(320 * 240 * 4),
      );
      await press(find.text('Escuchar'));
      await t.pump(const Duration(milliseconds: 140));
      expect(find.text('SSTV · Robot 36'), findsOneWidget);
      expect(find.text('Guardar PNG'), findsOneWidget);
      await press(find.text('Detener'));
      await t.pump(const Duration(milliseconds: 150));
      expect(find.text('Completa'), findsOneWidget);
      await press(find.text('TX'));
      await select('tx-mode', 'SSTV · Imagen');
      expect(find.text('Probar micrófono'), findsNothing);
      expect(find.text('Elegir imagen'), findsOneWidget);
      await t.enterText(find.byKey(const ValueKey('SSTV-hz')), '145,5');
      await select('sstv-format', 'PD120');
      expect(find.textContaining('640 × 496'), findsOneWidget);
      await select('sstv-carrier', 'USB · Banda superior');
      final pattern = find.text('Barras de color');
      await t.ensureVisible(pattern);
      await t.pumpAndSettle();
      await t.tap(pattern);
      await t.pump();
      for (
        int i = 0;
        i < 15 && find.text('Probar sin emitir').evaluate().isEmpty;
        i++
      ) {
        await t.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 40)),
        );
        await t.pump();
      }
      await press(find.text('Probar sin emitir'));
      expect(find.textContaining('Recepción simulada'), findsOneWidget);
      await press(find.text('Cerrar'));
      await press(find.text('Habilitar PTT'));
      await press(find.text('Habilitar'));
      expect(radio.txRequests, isEmpty);
      final send = find.text('Mantén pulsado para enviar');
      await t.ensureVisible(send);
      await t.pumpAndSettle();
      final g = await t.startGesture(t.getCenter(send));
      await t.pump(const Duration(milliseconds: 650));
      await t.pump(const Duration(milliseconds: 150));
      expect(radio.active, true);
      final req = radio.txRequests.single;
      expect(req['mode'], 'SSTV');
      expect(req['carrier'], 'USB');
      expect(req['format'], 95);
      expect(req['hz'], 145500000);
      expect((req['rgba'] as Uint8List).length, 640 * 496 * 4);
      await g.up();
      await t.pump(const Duration(milliseconds: 200));
      expect(radio.active, false);
      expect(find.text('Bloqueado'), findsOneWidget);
      await t.pumpWidget(const SizedBox.shrink());
    });
  }
}
