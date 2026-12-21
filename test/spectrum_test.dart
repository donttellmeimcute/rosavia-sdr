import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rosavia/main.dart';
import 'package:rosavia/spectrum.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'widget_test.dart' show TestRadio;

void main() {
  test('Zoom, bordes y paso relativo a la sintonía inicial', () {
    const band = Band(451212500, 450012500, 16);
    expect(band.span, 375000);
    expect(band.frequency(.5), 450012500);
    expect(band.channel(.536, 450012500, 12500), 450025000);
    expect(band.x(band.frequency(.75)), .75);
    expect(const Band(100000000, 97000000, 4).left, 97000000);
    expect(const Band(100000000, 103000000, 4).frequency(1), 103000000);
  });
  test('Historial acotado, pausa, huecos y cambio de frecuencia central', () {
    final data = Spectrum(ScopeSettings());
    void send(int n, [int lo = 100000000]) =>
        data.push([90, 91, 92, n % 256], n, lo, lo);
    send(1);
    send(1);
    expect(data.rows, hasLength(1));
    send(3);
    expect(data.rows.elementAt(1), isEmpty);
    data.freeze();
    for (int i = 4; i < 350; i++) {
      send(i);
    }
    expect(data.frozen!.rows.first.last, 3);
    expect(data.rows.length, 300);
    expect(data.maxes.last, 255);
    data.resetPeaks();
    expect(data.maxes.last, 349 % 256);
    send(350, 104000000);
    expect(data.rows.length, 1);
    expect(data.frozen!.center, 100000000);
    data.reset();
    expect(data.frozen, isNull);
    expect(data.rows, isEmpty);
  });
  test(
    'Al reducir se conservan los picos. Al recolorear se mantiene la potencia',
    () {
      final s = ScopeSettings()..seconds = 6;
      final data = Spectrum(s);
      final bins = List.filled(4096, 90)..[82] = 151;
      data.push(bins, 1, 100000000, 100000000);
      final cache = Raster();
      final band = data.band(100000000, 100000000);
      final a = cache.pixels(data, band, 512);
      expect(a.length, 512 * 60);
      expect(a[10], isNot(a[11]));
      expect(a[512], 0);
      s.palette = Palette.ocean;
      final b = cache.pixels(data, band, 512);
      expect(b[10], isNot(a[10]));
      expect(data.rows.first[82], 151);
      expect(data.low, -88);
      final zoom = Band(100000000, 100000000, 4);
      expect(cache.pixels(data, zoom, 512)[10], b[11]);
      expect(cache.pixels(data, band, 512)[10], b[10]);
    },
  );

  for (final width in [320, 900, 1220]) {
    testWidgets('Controles, pausa, preferencias y memorias a $width px', (
      t,
    ) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = Size(width.toDouble(), 800);
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      SharedPreferences.setMockInitialValues({});
      final p = await SharedPreferences.getInstance();
      final rx = TestRadio();
      await t.pumpWidget(Rosavia(rx, p));
      Future<void> click(Finder finder) async {
        await t.ensureVisible(finder);
        await t.pumpAndSettle();
        await t.tap(finder);
        await t.pumpAndSettle();
      }

      await click(find.byTooltip('Memorias'));
      await click(find.text('Guardar 100.0000 MHz'));
      await t.enterText(find.byType(TextFormField), 'Prueba');
      await click(find.text('Guardar'));
      expect(p.getStringList('stations'), hasLength(1));
      await click(find.byTooltip('Cerrar memorias'));
      await click(find.byTooltip('Subir frecuencia'));
      expect(rx.freq, 100012500);
      await click(find.byTooltip('Memorias'));
      await click(find.text('Prueba'));
      expect(rx.freq, 100000000);
      await click(find.text('Escuchar'));
      await t.pump(const Duration(milliseconds: 200));
      await click(find.byTooltip('Ampliar espectro'));
      await click(find.byTooltip('Acercar'));
      expect(p.getInt('scope.zoom'), 2);
      await click(find.byTooltip('Pausar cascada'));
      expect(rx.active, isTrue);
      expect(find.text('En pausa'), findsOneWidget);
      await click(find.byTooltip('Ajustar cascada'));
      await click(find.text('Océano'));
      await click(find.text('30 s'));
      await click(find.text('Nivel de fondo automático'));
      await click(find.text('Retener máximos'));
      await click(find.text('Listo'));
      final opt = ScopeSettings.load(p);
      expect(opt.auto, false);
      expect(opt.peaks, true);
      expect(opt.palette, Palette.ocean);
      expect(opt.seconds, 30);
      await click(find.byTooltip('Reanudar cascada'));
      await click(find.byTooltip('Volver al panel'));
      expect(rx.active, true);
      await click(find.text('Detener'));
      await t.pump(const Duration(milliseconds: 200));
      expect(rx.active, false);
    });
  }
}
