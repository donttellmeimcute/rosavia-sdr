import 'package:flutter/material.dart';
import 'scope.dart';

class GainControl extends StatefulWidget {
  final Map<String, dynamic>? info;
  final String unavailable;
  final void Function(int, int) send;
  const GainControl({
    super.key,
    required this.info,
    required this.unavailable,
    required this.send,
  });
  @override
  State<GainControl> createState() => _GainControlState();
}

class _GainControlState extends State<GainControl> {
  static const modes = ['Manual', 'AGC lento', 'AGC rápido', 'AGC híbrido'];
  static const hint = TextStyle(fontSize: 12, color: dim);
  int? drag;
  int? requested;

  @override
  void didUpdateWidget(GainControl old) {
    super.didUpdateWidget(old);
    final info = widget.info;
    if (info == null ||
        info['mode'] != 0 ||
        info['min'] != old.info?['min'] ||
        info['max'] != old.info?['max']) {
      drag = requested = null;
    } else if (info['db'] == requested || info['warning'] != null) {
      requested = null;
    }
  }

  void setManual(int db) {
    setState(() {
      requested = db;
      drag = null;
    });
    widget.send(0, db);
  }

  @override
  Widget build(BuildContext context) {
    final info = widget.info;
    final int db = info?['db'] ?? 0;
    final int low = info?['min'] ?? 0,
        high = info?['max'] ?? 1,
        step = info?['step'] ?? 1;
    final int mode = info?['mode'] ?? -1;
    final value = (drag ?? requested ?? db).clamp(low, high);
    final manual = mode == 0;
    final display = manual ? value : db;
    final canRestore = info?['modified'] == true;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const Icon(
              Icons.settings_input_antenna_rounded,
              color: rose,
              size: 19,
            ),
            const SizedBox(width: 7),
            const Expanded(
              child: Text(
                'Ganancia RX',
                style: TextStyle(
                  fontSize: 16,
                  fontWeight: FontWeight.w700,
                  color: ink,
                ),
              ),
            ),
            if (info != null) ...[
              Container(
                decoration: BoxDecoration(
                  color: const Color(0xffffedf5),
                  borderRadius: BorderRadius.circular(10),
                ),
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
                child: Text(
                  '$display dB',
                  style: const TextStyle(
                    fontWeight: FontWeight.w700,
                    fontSize: 14,
                    color: rose,
                  ),
                ),
              ),
              if (canRestore)
                IconButton(
                  tooltip: 'Restaurar ganancia inicial',
                  constraints: const BoxConstraints(
                    minHeight: 36,
                    minWidth: 36,
                  ),
                  padding: const EdgeInsets.all(5),
                  onPressed: () {
                    setState(() {
                      drag = requested = null;
                    });
                    widget.send(-1, 0);
                  },
                  icon: const Icon(
                    Icons.restore_rounded,
                    color: rose,
                    size: 20,
                  ),
                ),
            ],
          ],
        ),
        const SizedBox(height: 6),
        if (info == null)
          Text(widget.unavailable, style: hint)
        else ...[
          Row(
            children: [
              Expanded(
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(12),
                    color: const Color(0xfffff3f8),
                  ),
                  child: DropdownButtonHideUnderline(
                    child: DropdownButton<int>(
                      key: const ValueKey('rx-mode'),
                      isExpanded: true,
                      value: mode,
                      icon: const Icon(
                        Icons.keyboard_arrow_down,
                        color: rose,
                        size: 20,
                      ),
                      style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                        color: ink,
                        fontWeight: FontWeight.w600,
                        fontSize: 14,
                      ),
                      items: [
                        for (final id in (info['modes'] as List).cast<int>())
                          DropdownMenuItem(
                            value: id,
                            child: FittedBox(
                              fit: BoxFit.scaleDown,
                              child: Text(modes[id]),
                            ),
                          ),
                      ],
                      onChanged: (id) {
                        if (id == null || id == mode) return;
                        setState(() {
                          drag = requested = null;
                        });
                        widget.send(id, db.clamp(low, high));
                      },
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 12),
              Flexible(
                child: Align(
                  alignment: Alignment.centerRight,
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    child: Text('$low a $high dB', style: hint),
                  ),
                ),
              ),
            ],
          ),
          if (manual)
            Row(
              children: [
                IconButton(
                  tooltip: 'Bajar ganancia RX',
                  onPressed: value > low ? () => setManual(value - step) : null,
                  icon: const Icon(Icons.remove_rounded),
                  color: rose,
                ),
                Expanded(
                  child: Slider(
                    key: const ValueKey('rx-gain'),
                    value: value.toDouble(),
                    min: low.toDouble(),
                    max: high.toDouble(),
                    divisions: (high - low) ~/ step,
                    label: '$value dB',
                    semanticFormatterCallback: (v) =>
                        '${v.round()} dB de ganancia de recepción',
                    onChanged: (v) => setState(() => drag = v.round()),
                    onChangeEnd: (v) => setManual(v.round()),
                  ),
                ),
                IconButton(
                  tooltip: 'Subir ganancia RX',
                  onPressed: value < high
                      ? () => setManual(value + step)
                      : null,
                  icon: const Icon(Icons.add_rounded),
                  color: rose,
                ),
              ],
            )
          else ...[
            const SizedBox(height: 6),
            const Text('Elige Manual para ajustar la ganancia.', style: hint),
          ],
          if (info['warning'] != null)
            Text(info['warning'], style: hint.copyWith(color: rose)),
        ],
      ],
    );
  }
}
