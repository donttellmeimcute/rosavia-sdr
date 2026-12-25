import 'dart:typed_data';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel, PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/main.dart';
import 'package:rosavia/radio.dart';
import 'package:shared_preferences/shared_preferences.dart';

class TestRadio implements Receiver {
  @override
  final sstvModes = const [
    SstvMode(8, 'Robot 36', 320, 240, 36910),
    SstvMode(95, 'PD120', 640, 496, 127014),
  ];
  SstvFrame? frame;
  @override
  Future<Uint8List?> simulate(int id, String carrier, Uint8List source) async =>
      source;
  @override
  SstvFrame? image(int seq) => frame?.seq == seq ? null : frame;
  int reads = 0;
  int freq = 0;
  int filterMode = 0, filterWidth = 0;
  final txRequests = <Map<String, dynamic>>[];
  final keyEvents = <bool>[];
  @override
  void filter(int mode, int width) {
    filterMode = mode;
    filterWidth = width;
  }

  @override
  bool transmit(int address, Map<String, dynamic> config) {
    active = true;
    txRequests.add(config);
    return true;
  }

  @override
  void ptt(bool down) {
    keyEvents.add(down);
    if (!down) active = false;
  }

  bool active = false, follow = true;
  @override
  bool start(int address, int hz) {
    active = true;
    freq = hz;
    return true;
  }

  @override
  void set(int hz, int volume, bool f) {
    freq = hz;
    follow = f;
  }

  @override
  void tone() {}
  @override
  void squelch(int db) {}
  int gainMode = 1, gainValue = 46;
  final requests = <(int, int)>[];
  @override
  void gain(int mode, int db) {
    requests.add((mode, db));
    gainMode = mode == -1 ? 1 : mode;
    gainValue = mode == -1 ? 46 : db;
  }

  @override
  void stop() {
    active = false;
  }

  @override
  void dispose() {}
  @override
  Map<String, dynamic> read() => {
    'seq': ++reads,
    'running': active,
    if (active)
      'gain': {
        'modes': [0, 1, 2, 3],
        'mode': gainMode,
        'db': gainValue,
        'min': -3,
        'max': 71,
        'step': 1,
        'modified': gainMode != 1,
      },
    'mode': active ? 'P25 · Canal de control' : 'Detenido',
    'center': freq + 1200000,
    'hz': freq,
    'bins': List.filled(512, 40),
  };
}

void main() {
  test('dirección y MHz', () {
    expect(addressOf('192.0.2.1'), 0xc0000201);
    expect(addressOf('255.256.0.0'), isNull);
    expect(hzOf('450,0125'), 450012500);
    expect(hzOf('NaN'), isNull);
    expect(hzOf('6001'), isNull);
  });
  testWidgets('iOS activa la salida antes de RX y permite reintentar', (
    tester,
  ) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    const channel = MethodChannel('rosavia/audio');
    final messenger = tester.binding.defaultBinaryMessenger;
    final rx = TestRadio();
    var attempts = 0;
    messenger.setMockMethodCallHandler(channel, (call) async {
      expect(call.method, 'playback');
      expect(rx.active, isFalse);
      if (++attempts == 1) throw PlatformException(code: 'playback');
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    SharedPreferences.setMockInitialValues({});
    await tester.pumpWidget(Rosavia(rx, await SharedPreferences.getInstance()));
    await tester.tap(find.text('Escuchar'));
    await tester.pumpAndSettle();
    expect(rx.active, isFalse);
    expect(find.text('No se pudo activar el audio'), findsOneWidget);
    await tester.tap(find.text('Escuchar'));
    await tester.pump();
    expect(attempts, 2);
    expect(rx.active, isTrue);

    Future<void> transition(AppLifecycleState state) async {
      tester.binding.handleAppLifecycleStateChanged(state);
      await tester.pump(const Duration(milliseconds: 120));
    }

    await transition(AppLifecycleState.inactive);
    await transition(AppLifecycleState.hidden);
    await transition(AppLifecycleState.paused);
    final reads = rx.reads;
    await tester.pump(const Duration(seconds: 1));
    expect(rx.active, isTrue);
    expect(rx.reads, reads);
    await transition(AppLifecycleState.hidden);
    await transition(AppLifecycleState.inactive);
    await transition(AppLifecycleState.resumed);
    expect(rx.reads, greaterThan(reads));
    expect(attempts, 2);
    await tester.tap(find.text('Detener'));
    await tester.pump(const Duration(milliseconds: 120));
    expect(rx.active, isFalse);
    await tester.pumpWidget(const SizedBox.shrink());
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  for (final w in [320, 390, 820, 1100]) {
    testWidgets('panel y seguimiento a $w px', (tester) async {
      tester.view.physicalSize = Size(w.toDouble(), 840);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      SharedPreferences.setMockInitialValues({});
      final rx = TestRadio();
      await tester.pumpWidget(
        Rosavia(rx, await SharedPreferences.getInstance()),
      );
      await tester.tap(find.text('100.0000'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), '450,0125');
      await tester.tap(find.text('Sintonizar'));
      await tester.pumpAndSettle();
      expect(rx.freq, 450012500);
      await tester.tap(find.text('Escuchar'));
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('P25 · Canal de control'), findsOneWidget);
      await tester.ensureVisible(find.byType(Switch));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(Switch));
      await tester.pump(const Duration(milliseconds: 200));
      expect(rx.follow, false);
      await tester.ensureVisible(find.text('Detener'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Detener'));
      await tester.pump(const Duration(milliseconds: 200));
      expect(rx.active, false);
      expect(tester.takeException(), isNull);
    });
  }
}
