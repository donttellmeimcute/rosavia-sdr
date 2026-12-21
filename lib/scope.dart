import 'dart:ui' as ui;
import 'package:flutter/material.dart';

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

class Scope extends CustomPainter {
  final List<List<int>> rows;
  final int center, base, tuned;
  final bool wide;
  Scope(this.rows, this.center, this.base, this.tuned, this.wide);
  static const palette = [
    0xfffdf2f7,
    0xfff8e2ed,
    0xfff4ceed,
    0xffe9b3d6,
    0xffdb97bf,
    0xffd46e9d,
    0xffce457c,
    0xffb32169,
    0xff911653,
    0xff6f124c,
    0xfffa8047,
    0xffffc25c,
  ];
  @override
  void paint(Canvas c, Size s) {
    final w = s.width, h = s.height - 23, y = h * .53;
    final p = Paint()..isAntiAlias = false;
    final lines = wide ? 6 : 4;
    c.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(0, 0, w, h),
        const Radius.circular(14),
      ),
      p..color = const Color(0xfffff9fc),
    );
    c.save();
    c.clipRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(0, 0, w, h),
        const Radius.circular(14),
      ),
    );
    final paints = palette
        .map(
          (color) => Paint()
            ..isAntiAlias = false
            ..color = Color(color),
        )
        .toList();
    c.drawRect(Rect.fromLTRB(0, y, w, h), paints.first);
    final lineH = (h - y) / 54;
    for (int j = 0; j < rows.length; j++) {
      final r = rows[j];
      int start = 0;
      while (start < r.length) {
        final shade = ((r[start] - 23) ~/ 12).clamp(0, 11);
        int end = start + 1;
        while (end < r.length && ((r[end] - 23) ~/ 12).clamp(0, 11) == shade) {
          end++;
        }
        c.drawRect(
          Rect.fromLTRB(
            start * w / r.length,
            y + j * lineH,
            end * w / r.length,
            y + (j + 1) * lineH,
          ),
          paints[shade],
        );
        start = end;
      }
    }
    p.color = const Color(0x25a67393);
    for (int j = 1; j < lines; j++) {
      final x = w * j / lines;
      c.drawLine(Offset(x, 0), Offset(x, h), p);
    }
    for (int j = 1; j <= 4; j++) {
      c.drawLine(Offset(0, y * j / 4), Offset(w, y * j / 4), p);
    }
    if (rows.isNotEmpty) {
      final path = Path();
      final bins = rows.first;
      for (final (i, v) in bins.indexed) {
        final a = w * i / (bins.length - 1),
            b = y - (v / 195).clamp(.015, .98) * y;
        if (i == 0) {
          path.moveTo(a, b);
        } else {
          path.lineTo(a, b);
        }
      }
      c.drawPath(
        path,
        Paint()
          ..color = rose
          ..strokeWidth = 1.4
          ..style = PaintingStyle.stroke,
      );
      path.lineTo(w, y);
      path.lineTo(0, y);
      path.close();
      c.drawPath(
        path,
        Paint()
          ..shader = const LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [Color(0x99fb609b), Color(0x0bdd246c)],
          ).createShader(Rect.fromLTWH(0, 0, w, y)),
      );
    }
    for (final hz in {base, tuned}) {
      final x = (.5 + (hz - center) / 6000000) * w;
      final color = hz == base ? rose : const Color(0xff087d75);
      c.drawRect(
        Rect.fromLTRB(x - 4, 0, x + 4, h),
        p..color = color.withValues(alpha: .09),
      );
      c.drawLine(
        Offset(x, 0),
        Offset(x, h),
        p
          ..color = color
          ..strokeWidth = 1.5,
      );
      c.drawCircle(Offset(x, 8), 3.5, p);
    }
    c.restore();
    for (int j = 0; j <= lines; j++) {
      final label = ((center - 3000000 + j * 6000000 / lines) / 1e6)
          .toStringAsFixed(2);
      final tp = TextPainter(
        text: TextSpan(
          text: label,
          style: const TextStyle(
            fontFamily: 'Roboto',
            color: dim,
            fontSize: 11,
            fontFeatures: [ui.FontFeature.tabularFigures()],
          ),
        ),
        textDirection: TextDirection.ltr,
      )..layout();
      tp.paint(
        c,
        Offset((w * j / lines - tp.width * .5).clamp(0, w - tp.width), h + 6),
      );
    }
  }

  @override
  bool shouldRepaint(Scope old) =>
      rows != old.rows ||
      center != old.center ||
      base != old.base ||
      tuned != old.tuned;
}
