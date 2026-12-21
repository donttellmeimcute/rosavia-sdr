import 'dart:convert';
import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'radio.dart';
import 'scope.dart';

Future<int?> memories(BuildContext context, SharedPreferences prefs, int base) {
  final entries = <int, String>{};
  for (final line in prefs.getStringList('stations') ?? const <String>[]) {
    try {
      final v = jsonDecode(line);
      if (v is List &&
          v.length == 2 &&
          v[0] is int &&
          v[0] >= 70000000 &&
          v[0] <= 6000000000 &&
          v[1] is String) {
        entries[v[0]] = v[1];
      }
    } on FormatException {
      continue;
    }
  }
  void save() {
    prefs.setStringList('stations', [
      for (final e in entries.entries) jsonEncode([e.key, e.value]),
    ]);
  }

  return showModalBottomSheet<int>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    constraints: const BoxConstraints(maxWidth: 490),
    backgroundColor: Colors.white,
    builder: (ctx) => StatefulBuilder(
      builder: (context, update) {
        Future<void> edit(int hz) async {
          String name = entries[hz] ?? '';
          final value = await showDialog<String>(
            context: ctx,
            builder: (dialog) => AlertDialog(
              title: Text('${mhz(hz)} MHz'),
              content: TextFormField(
                initialValue: name,
                maxLength: 40,
                autofocus: true,
                decoration: const InputDecoration(
                  labelText: 'Nombre de la memoria',
                ),
                onChanged: (s) => name = s,
                onFieldSubmitted: (s) => Navigator.pop(dialog, s.trim()),
              ),
              actions: [
                TextButton(
                  onPressed: () => Navigator.pop(dialog),
                  child: const Text('Cancelar'),
                ),
                FilledButton(
                  onPressed: () => Navigator.pop(dialog, name.trim()),
                  child: const Text('Guardar'),
                ),
              ],
            ),
          );
          if (value == null || !ctx.mounted) return;
          update(() => entries[hz] = value);
          save();
        }

        return SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.all(18),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    const Expanded(
                      child: Text(
                        'Memorias',
                        style: TextStyle(
                          fontSize: 21,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                    IconButton(
                      tooltip: 'Cerrar memorias',
                      onPressed: () => Navigator.pop(ctx),
                      icon: const Icon(Icons.close),
                    ),
                  ],
                ),
                const Text(
                  'Se guarda la frecuencia inicial, incluso durante una llamada P25.',
                  style: TextStyle(color: dim, fontSize: 13),
                ),
                const SizedBox(height: 14),
                FilledButton.icon(
                  onPressed: () => edit(base),
                  icon: Icon(
                    entries.containsKey(base)
                        ? Icons.edit_outlined
                        : Icons.bookmark_add_outlined,
                  ),
                  label: Text(
                    '${entries.containsKey(base) ? 'Editar' : 'Guardar'} ${mhz(base)} MHz',
                  ),
                ),
                const SizedBox(height: 12),
                Flexible(
                  child: ListView(
                    shrinkWrap: true,
                    children: [
                      for (final e in entries.entries)
                        ListTile(
                          contentPadding: EdgeInsets.zero,
                          onTap: () => Navigator.pop(ctx, e.key),
                          title: Text(
                            e.value.isEmpty ? '${mhz(e.key)} MHz' : e.value,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: e.value.isEmpty
                              ? null
                              : Text('${mhz(e.key)} MHz'),
                          selected: e.key == base,
                          trailing: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              IconButton(
                                tooltip: 'Renombrar',
                                onPressed: () => edit(e.key),
                                icon: const Icon(Icons.edit_outlined, size: 20),
                              ),
                              IconButton(
                                tooltip: 'Eliminar memoria',
                                onPressed: () async {
                                  final confirmed = await showDialog<bool>(
                                    context: ctx,
                                    builder: (dialog) => AlertDialog(
                                      title: Text(
                                        '¿Eliminar ${mhz(e.key)} MHz?',
                                      ),
                                      actions: [
                                        TextButton(
                                          onPressed: () =>
                                              Navigator.pop(dialog, false),
                                          child: const Text('Cancelar'),
                                        ),
                                        FilledButton(
                                          onPressed: () =>
                                              Navigator.pop(dialog, true),
                                          child: const Text('Eliminar'),
                                        ),
                                      ],
                                    ),
                                  );
                                  if (confirmed == true && ctx.mounted) {
                                    update(() => entries.remove(e.key));
                                    save();
                                  }
                                },
                                icon: const Icon(
                                  Icons.delete_outline,
                                  size: 21,
                                ),
                              ),
                            ],
                          ),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        );
      },
    ),
  );
}
