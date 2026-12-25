import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:shared_preferences/shared_preferences.dart';

int dopplerHz(int hz, double kmPerSecond) =>
    (-hz * kmPerSecond / 299792.458).round();
String frequency(int hz) => (hz / 1e6).toStringAsFixed(6);
String angle(num n) => '${n.toStringAsFixed(1)}°';
DateTime instant(num secs) =>
    DateTime.fromMillisecondsSinceEpoch((secs * 1000).round());
String clock(num secs) {
  final d = instant(secs);
  return '${d.day}/${d.month} · ${d.hour.toString().padLeft(2, "0")}:${d.minute.toString().padLeft(2, "0")}:${d.second.toString().padLeft(2, "0")}';
}

class SatelliteTracker extends ChangeNotifier {
  final SharedPreferences prefs;
  final ValueChanged<int> apply;
  static const bridge = MethodChannel('rosavia/orbit');
  SatelliteTracker(this.prefs, this.apply);
  final Map<int, Map<String, dynamic>> catalog = {};
  List links = [], passes = [];
  Map? point;
  List<double>? site;
  Timer? timer;
  bool gps = false,
      tracking = false,
      open = false,
      working = false,
      disposed = false;
  int id = 25544, hz = 0, offset = 0, generation = 0;
  String? warning, locationMessage, problem;
  DateTime? forecast;
  String get signedOffset => '${offset > 0 ? "+" : ""}$offset';
  Map<String, dynamic>? get orbit => catalog[id];
  String get epoch => orbit?['EPOCH'] ?? '';
  bool get stale =>
      DateTime.now()
          .difference(DateTime.tryParse('${epoch}Z') ?? DateTime(1970))
          .inHours
          .abs() >
      72;
  void update() {
    if (!disposed) notifyListeners();
  }

  void setFrequency(int value) {
    hz = value;
    correct();
  }

  void correct() {
    final delta = tracking && point != null
        ? dopplerHz(hz, (point!['rate'] as num).toDouble())
        : 0;
    if (delta != offset) {
      offset = delta;
      apply(delta);
    }
  }

  void reset() {
    generation++;
    point = null;
    passes = [];
    forecast = null;
    problem = null;
    correct();
    update();
    tick();
  }

  Future<void> enter() async {
    open = true;
    bridge.setMethodCallHandler((call) async {
      if (!gps || disposed) return;
      if (call.method == 'site') {
        site = List<double>.from(call.arguments);
        locationMessage = null;
        reset();
      } else {
        locationMessage = call.method == 'denied'
            ? 'Permiso denegado. Usa coordenadas o revisa Ajustes.'
            : 'Ubicación no disponible. Esperando una lectura.';
        if (call.method == 'denied') {
          gps = false;
          site = null;
          track(false);
          reset();
        }
        update();
      }
    });
    if (catalog.isEmpty) {
      final seed =
          jsonDecode(await rootBundle.loadString('assets/orbit/seed.json'))
              as List;
      links = jsonDecode(
        await rootBundle.loadString('assets/orbit/links.json'),
      );
      if (disposed || !open) return;
      for (final row in seed) {
        catalog[row['NORAD_CAT_ID']] = row;
      }
      id = prefs.getInt('sat.id') ?? 25544;
    }
    timer ??= Timer.periodic(const Duration(seconds: 1), (_) => tick());
    if (gps) watch();
    await select(id);
  }

  void watch() {
    gps = true;
    locationMessage = 'Buscando ubicación…';
    update();
    bridge.invokeMethod<void>('watch', true);
  }

  void manual(double lat, double lon) {
    gps = false;
    bridge.invokeMethod<void>('watch', false);
    locationMessage = null;
    site = [lat, lon, 0];
    reset();
  }

  void closePage() {
    open = false;
    if (!tracking) {
      timer?.cancel();
      timer = null;
      bridge.invokeMethod<void>('watch', false);
    }
  }

  void track(bool enabled) {
    tracking = enabled;
    correct();
    update();
  }

  final attempts = <int, DateTime>{};
  Future<void> select(int next) async {
    if (id != next) track(false);
    id = next;
    warning = null;
    final cached = prefs.getString('orbit.$id');
    if (cached != null) catalog[id] = jsonDecode(cached);
    reset();
    final now = DateTime.now();
    final last = prefs.getInt('orbitTime.$id') ?? 0;
    if (orbit != null) prefs.setInt("sat.id", id);
    if (orbit != null && now.millisecondsSinceEpoch - last < 21600000) {
      attempts[id] = DateTime.fromMillisecondsSinceEpoch(last);
      return;
    }
    if (now.difference(attempts[id] ?? DateTime(1970)).inMinutes < 15) {
      warning = 'Sin actualización. Reintenta en 15 minutos.';
      update();
      return;
    }
    attempts[next] = now;
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 10);
    try {
      final request = await client.getUrl(
        Uri.https('celestrak.org', '/NORAD/elements/gp.php', {
          'CATNR': '$next',
          'FORMAT': 'json',
        }),
      );
      final response = await request.close().timeout(
        const Duration(seconds: 15),
      );
      if (response.statusCode != 200) throw const FormatException();
      final rows =
          jsonDecode(
                await utf8.decoder
                    .bind(response)
                    .join()
                    .timeout(const Duration(seconds: 15)),
              )
              as List;
      final row = rows.single as Map<String, dynamic>;
      if (row['NORAD_CAT_ID'] != next ||
          row['MEAN_MOTION'] is! num ||
          row['OBJECT_NAME'] is! String ||
          DateTime.tryParse('${row['EPOCH']}Z') == null) {
        throw const FormatException();
      }
      if (disposed) return;
      catalog[next] = row;
      await prefs.setString('orbit.$next', jsonEncode(row));
      await prefs.setInt('orbitTime.$next', now.millisecondsSinceEpoch);
      if (!disposed && id == next) {
        prefs.setInt('sat.id', next);
        reset();
      }
    } catch (_) {
      if (next == id) {
        warning = orbit == null
            ? 'No se encontró la órbita. Revisa el NORAD y la red.'
            : 'Sin conexión a CelesTrak. Usando datos guardados.';
        update();
      }
    } finally {
      client.close(force: true);
    }
  }

  Future<void> tick() async {
    if (disposed || working || (!open && !tracking)) return;
    final now = DateTime.now();
    if (now.difference(attempts[id] ?? now).inHours >= 6) {
      attempts[id] = now.subtract(const Duration(minutes: 16));
      select(id);
      return;
    }
    if (site == null || orbit == null) return;
    working = true;
    final token = generation;
    try {
      Future<Map> solve(bool forecast) async {
        final value = await bridge.invokeMethod<String>('solve', [
          jsonEncode(orbit),
          ...site!,
          now.millisecondsSinceEpoch / 1000,
          forecast,
        ]);
        return jsonDecode(value!) as Map;
      }

      final current = await solve(false);
      if (disposed || token != generation) return;
      point = current;
      problem = null;
      correct();
      if (open &&
          (forecast == null || now.difference(forecast!).inMinutes >= 5)) {
        final prediction = await solve(true);
        if (disposed || token != generation) return;
        passes = prediction['passes'];
        forecast = now;
      }
      passes.removeWhere((p) => instant(p['stop']).isBefore(now));
      update();
    } catch (_) {
      if (!disposed && token == generation) {
        point = null;
        problem = 'No se pudo calcular la órbita.';
        correct();
        update();
      }
    } finally {
      working = false;
    }
  }

  @override
  void dispose() {
    disposed = true;
    timer?.cancel();
    if (gps) bridge.invokeMethod<void>('watch', false);
    bridge.setMethodCallHandler(null);
    super.dispose();
  }
}

class SatellitePage extends StatefulWidget {
  final SatelliteTracker tracker;
  final ValueChanged<int> tune;
  const SatellitePage(this.tracker, this.tune, {super.key});
  @override
  State<SatellitePage> createState() => _SatellitePageState();
}

class _SatellitePageState extends State<SatellitePage> {
  SatelliteTracker get s => widget.tracker;
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) s.enter();
    });
  }

  Future<void> input(bool coords) async {
    String a = '', b = '';
    final form = GlobalKey<FormState>();
    double? parse(String text) =>
        double.tryParse(text.trim().replaceAll(',', '.'));
    Widget field(String label, int limit, bool second) => TextFormField(
      decoration: InputDecoration(labelText: label),
      keyboardType: TextInputType.numberWithOptions(
        decimal: coords,
        signed: coords,
      ),
      onChanged: (v) {
        if (second) {
          b = v;
        } else {
          a = v;
        }
      },
      validator: (v) {
        if (!coords) {
          final n = int.tryParse(v ?? '');
          return n != null && n > 0 && n <= 999999999
              ? null
              : 'Número NORAD inválido';
        }
        final n = parse(v ?? '');
        return n != null && n.abs() <= limit
            ? null
            : 'Usa un valor de −$limit a $limit';
      },
    );
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(coords ? 'Estación manual' : 'Consultar satélite'),
        content: Form(
          key: form,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              field(coords ? 'Latitud' : 'NORAD', 90, false),
              if (coords) field('Longitud', 180, true),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('Cancelar'),
          ),
          FilledButton(
            onPressed: () {
              if (form.currentState!.validate()) Navigator.pop(ctx, true);
            },
            child: const Text('Aceptar'),
          ),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    if (coords) {
      s.manual(parse(a)!, parse(b)!);
    } else {
      s.select(int.parse(a));
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Satélites y pases')),
    body: SafeArea(
      child: ListenableBuilder(
        listenable: s,
        builder: (context, _) {
          final p = s.point;
          final channels = s.links.where((row) => row[0] == s.id);
          final style = Theme.of(context).textTheme.titleMedium;
          return ListView(
            padding: const EdgeInsets.all(18),
            children: [
              DropdownButton<int>(
                isExpanded: true,
                value: s.orbit == null ? null : s.id,
                hint: Text('NORAD ${s.id}'),
                items: [
                  for (final e in s.catalog.entries)
                    DropdownMenuItem(
                      value: e.key,
                      child: Text(
                        '${e.value['OBJECT_NAME']} · ${e.key}',
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                ],
                onChanged: (id) {
                  if (id != null) s.select(id);
                },
              ),
              Wrap(
                spacing: 10,
                children: [
                  FilledButton.icon(
                    onPressed: s.watch,
                    icon: const Icon(Icons.my_location),
                    label: const Text('Mi ubicación'),
                  ),
                  TextButton(
                    onPressed: () => input(true),
                    child: const Text('Coordenadas'),
                  ),
                  TextButton(
                    onPressed: () => input(false),
                    child: const Text('Buscar NORAD'),
                  ),
                ],
              ),
              if (s.site != null)
                Text(
                  '${s.gps ? "GPS" : "Manual"} · ${angle(s.site![0])}, ${angle(s.site![1])}',
                ),
              if (s.site == null)
                const Text(
                  'Elige una ubicación para calcular los pases. Tus coordenadas se quedan en el dispositivo.',
                ),
              if (s.epoch.isNotEmpty)
                Text(
                  'Órbita · ${s.epoch.substring(0, 10)} UTC${s.stale ? " · Datos antiguos, menor precisión" : ""}',
                ),
              for (final msg in [s.warning, s.locationMessage, s.problem])
                if (msg != null) Text(msg),
              const Divider(height: 30),
              if (p != null) ...[
                Text(
                  p['el'] >= 0 ? 'Sobre el horizonte' : 'Bajo el horizonte',
                  style: style,
                ),
                Text(
                  'Azimut ${angle(p['az'])}   ·   Elevación ${angle(p['el'])}   ·   ${p['km'].round()} km',
                ),
                const SizedBox(height: 12),
              ],
              Text('RX nominal · ${frequency(s.hz)} MHz', style: style),
              if (channels.isNotEmpty)
                DropdownButton<int>(
                  isExpanded: true,
                  hint: const Text('Sintonizar una bajada de radio'),
                  items: [
                    for (final row in channels)
                      DropdownMenuItem(
                        value: s.links.indexOf(row),
                        child: Text(
                          '${frequency(row[2])} · ${row[1]}',
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                  ],
                  onChanged: (i) {
                    if (i != null) {
                      widget.tune(s.links[i][2]);
                      s.update();
                    }
                  },
                ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Corregir Doppler en RX'),
                subtitle: Text(
                  p == null
                      ? 'Esperando posición y órbita'
                      : '${dopplerHz(s.hz, p["rate"].toDouble())} Hz · ${frequency(s.hz + dopplerHz(s.hz, p["rate"].toDouble()))} MHz',
                ),
                value: s.tracking,
                onChanged: p != null || s.tracking ? s.track : null,
              ),
              const Text(
                'La corrección sigue activa al volver al receptor. En segundo plano se usa la última ubicación. Elige el modo de recepción en el panel.',
              ),
              const Divider(height: 30),
              Text('Próximas 24 horas · hora local', style: style),
              if (s.forecast != null && s.passes.isEmpty)
                const Text('Sin pases previstos en esta ventana.'),
              for (final pass in s.passes)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(
                    instant(pass['start']).isAfter(DateTime.now())
                        ? clock(pass['start'])
                        : 'En curso',
                  ),
                  subtitle: Text(
                    '${pass["open"] ? "Hasta al menos" : "Fin"} ${clock(pass["stop"])}\nAzimut ${angle(pass["rise"])} → ${angle(pass["set"])}',
                  ),
                  trailing: Text('Máx. ${angle(pass["peak"])}'),
                ),
              const SizedBox(height: 18),
              const Text(
                'Órbitas de CelesTrak · SGP4 con satellite.js\nFrecuencias de SatNOGS DB y colaboradores · CC BY-SA 4.0. La emisión puede estar inactiva.',
              ),
            ],
          );
        },
      ),
    ),
  );
}
