import 'dart:math' as math;
import 'dart:ui' as ui;
import 'package:flutter/material.dart';

import 'spectrum.dart';
import 'radio.dart';

const rose = Color(0xffc52767),
    ink = Color(0xff3a2032),
    dim = Color(0xff795e70),
    edge = Color(0xffefdae4);

class Mark extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final area = Offset.zero & size;
    canvas.drawRect(
      area,
      Paint()
        ..shader = const LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [Color(0xffff739d), Color(0xffd22668), Color(0xffa31153)],
        ).createShader(area),
    );
    canvas.scale(size.width / 100, size.height / 100);
    final p = Paint()
      ..color = Colors.white
      ..strokeCap = StrokeCap.round
      ..strokeWidth = 7;
    for (final (i, h) in [7, 16, 28, 12, 21, 9].indexed) {
      double x = 20 + 12 * i.toDouble();
      canvas.drawLine(
        Offset(x, 51 - h.toDouble()),
        Offset(x, 51 + h.toDouble()),
        p,
      );
    }
    canvas.drawCircle(
      const Offset(80, 29),
      4.4,
      p..color = const Color(0xffffd8b2),
    );
  }

  @override
  bool shouldRepaint(Mark old) => false;
}

const mint = Color(0xff007d74);

class Scope extends CustomPainter {
  final Spectrum data;
  final Band band;
  final int base, tuned;
  final ui.Image? waterfall;
  final Offset? cursor;
  Scope(
    this.data,
    this.band,
    this.base,
    this.tuned,
    this.waterfall,
    this.cursor,
  );

  static double divide(Size s) => (s.height * .36).clamp(78.0, 220.0);
  static const axis = 25.0;
  static TextPainter text(
    String label,
    Color color, {
    double size = 11,
    bool bold = false,
  }) {
    return TextPainter(
      text: TextSpan(
        text: label,
        style: TextStyle(
          color: color,
          fontFamily: 'Roboto',
          fontWeight: bold ? FontWeight.w600 : FontWeight.w500,
          fontSize: size,
          fontFeatures: const [ui.FontFeature.tabularFigures()],
        ),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
  }

  void badge(
    Canvas c,
    String label,
    double x,
    double y,
    Color bg,
    Color fg,
    double width,
  ) {
    final tp = text(label, fg, bold: true);
    final left = x.clamp(0.0, math.max(0.0, width - tp.width - 14)).toDouble();
    c.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(left, y, tp.width + 14, tp.height + 6),
        const Radius.circular(5),
      ),
      Paint()..color = bg,
    );
    tp.paint(c, Offset(left + 7, y + 3));
    tp.dispose();
  }

  @override
  void paint(Canvas c, Size s) {
    final w = s.width, h = s.height, y = divide(s), top = y + axis;
    if (w < 40 || h <= top) return;
    final bounds = Offset.zero & s;
    final plot = Rect.fromLTRB(0, 0, w, y);
    final fall = Rect.fromLTRB(0, top, w, h);
    final p = Paint();
    final opt = data.settings;
    final light = opt.palette == Palette.rose;
    final fg = light ? ink : Colors.white;
    final tag = light ? const Color(0xdfffffff) : const Color(0xb0090c27);
    c.save();
    c.clipRRect(RRect.fromRectAndRadius(bounds, const Radius.circular(14)));
    c.drawRect(bounds, p..color = const Color(0xfffff7fb));
    c.drawRect(fall, p..color = Color(opt.palette.stops.first));
    if (waterfall != null) {
      final image = waterfall!;
      c.drawImageRect(
        image,
        Rect.fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble()),
        fall,
        Paint()..filterQuality = FilterQuality.low,
      );
    }
    final grid = Paint()
      ..strokeWidth = 1
      ..color = const Color(0x1c8c4877);
    final minSpacing = band.span * (w < 450 ? 80 : 98) / w;
    final tick = const [
      10000,
      20000,
      25000,
      50000,
      100000,
      200000,
      250000,
      500000,
      1000000,
      2000000,
      3000000,
      6000000,
    ].firstWhere((v) => v >= minSpacing, orElse: () => 6000000);
    for (
      int f = (band.left / tick).ceil() * tick;
      f < band.left + band.span;
      f += tick
    ) {
      final x = band.x(f) * w;
      c.drawLine(Offset(x, 0), Offset(x, y + 4), grid);
      c.drawLine(
        Offset(x, top),
        Offset(x, h),
        Paint()..color = fg.withValues(alpha: .07),
      );
      final tp = text(
        (f / 1e6).toStringAsFixed(tick % 100000 == 0 ? 2 : 3),
        dim,
      );
      if (x >= tp.width / 2 + 1 && x <= w - tp.width / 2 - 1) {
        tp.paint(c, Offset(x - tp.width / 2, y + (axis - tp.height) / 2));
      }
      tp.dispose();
    }

    double dy(int db) => y - (db - data.low) * y / opt.range;
    final spacing = opt.range > 42
        ? 15
        : opt.range > 20
        ? 10
        : 5;
    for (
      int db = (data.low / spacing).ceil() * spacing;
      db < data.high;
      db += spacing
    ) {
      final a = dy(db);
      c.drawLine(Offset(0, a), Offset(w, a), grid);
      if (a > 9 && a < y - 8) {
        final tp = text('$db', dim, size: 10);
        tp.paint(c, Offset(6, a - tp.height * .5));
        tp.dispose();
      }
    }
    if (data.rows.isNotEmpty) {
      c.save();
      c.clipRect(plot);
      final width = math.min(
        (w * 1.5).ceil(),
        data.rows.first.length ~/ band.zoom,
      );
      void trace(List<num> bins, bool peak) {
        final b = Spectrum.reduce(bins, band, width);
        final path = Path();
        for (int i = 0; i < b.length; i++) {
          final x = i * w / (b.length - 1);
          final value =
              y -
              ((b[i] / 2 - 128 - data.low) / opt.range).clamp(0.01, .99) * y;
          if (i == 0) {
            path.moveTo(x, value);
          } else {
            path.lineTo(x, value);
          }
        }
        c.drawPath(
          path,
          Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = peak ? 1 : 1.4
            ..color = peak ? const Color(0xffdb862d) : rose
            ..strokeJoin = StrokeJoin.round,
        );
        if (!peak) {
          path
            ..lineTo(w, y)
            ..lineTo(0, y)
            ..close();
          c.drawPath(
            path,
            Paint()
              ..shader = const LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: [Color(0x96ee4184), Color(0x13ef4385)],
              ).createShader(plot),
          );
        }
      }

      if (opt.peaks) trace(data.maxes, true);
      trace(opt.smooth ? data.average : data.rows.first, false);
      c.restore();
    }

    for (int j = 1; j <= 3; j++) {
      final age = opt.seconds * j ~/ 3;
      final a = top + (h - top) * j / 3;
      c.drawLine(
        Offset(0, a),
        Offset(w, a),
        Paint()..color = fg.withValues(alpha: .11),
      );
      if (h - top > 95 || j == 3) badge(c, '−$age s', 6, a - 24, tag, fg, w);
    }
    for (final hz in {base, tuned}) {
      final x = band.x(hz) * w;
      if (x < 0 || x > w) continue;
      final active = hz != base;
      final color = active ? mint : rose;
      final bright = light
          ? color
          : active
          ? const Color(0xff64ffe0)
          : const Color(0xffff91bf);
      final bw = (data.channelWidth * w / band.span).clamp(1.5, w);
      c.drawRect(
        Rect.fromLTRB(x - bw / 2, 0, x + bw / 2, y),
        Paint()..color = color.withValues(alpha: .10),
      );
      c.drawLine(
        Offset(x, 0),
        Offset(x, y),
        Paint()
          ..color = color
          ..strokeWidth = 1.3,
      );
      c.drawPath(
        Path()
          ..moveTo(x - 6, 0)
          ..lineTo(x + 6, 0)
          ..lineTo(x, 8)
          ..close(),
        p..color = color,
      );
      // Los bordes dejan visible la propia señal en el centro.
      for (final d in [-bw / 2, bw / 2]) {
        c.drawLine(
          Offset(x + d, top),
          Offset(x + d, h),
          Paint()
            ..color = bright.withValues(alpha: .55)
            ..strokeWidth = 1,
        );
      }
    }
    if (cursor != null && data.rows.isNotEmpty) {
      final x = cursor!.dx.clamp(0.0, w), a = cursor!.dy.clamp(0.0, h);
      final hz = band.frequency(x / w);
      final row = a < top
          ? 0
          : ((a - top) / (h - top) * opt.seconds * 10).floor();
      final bin = row < data.rows.length ? data.rows.elementAt(row) : null;
      final strength = bin == null || bin.isEmpty
          ? ''
          : '   ${(bin[((hz - band.center + 3000000) / sampleRate * bin.length).floor().clamp(0, bin.length - 1)] / 2 - 128).toStringAsFixed(1)} dBFS';
      final seconds = row == 0 ? '' : '   −${(row / 10).toStringAsFixed(1)} s';
      c.drawLine(Offset(x, 0), Offset(x, y), Paint()..color = dim);
      c.drawLine(
        Offset(x, top),
        Offset(x, h),
        Paint()..color = fg.withValues(alpha: .7),
      );
      if (a >= top) {
        c.drawLine(
          Offset(0, a),
          Offset(w, a),
          Paint()..color = fg.withValues(alpha: .5),
        );
      }
      badge(
        c,
        '${mhz(hz)} MHz$strength$seconds',
        x + 10,
        (a - 31).clamp(5.0, h - 25),
        const Color(0xef28172f),
        Colors.white,
        w,
      );
    }
    c.restore();
  }

  @override
  bool shouldRepaint(Scope old) => true;
}
