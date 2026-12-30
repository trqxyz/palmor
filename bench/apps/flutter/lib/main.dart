/// `compare_flutter counter|todo|table|anim`
library;

import 'package:flutter/scheduler.dart';
import 'package:material_ui/material_ui.dart';

const green = Color(0xff00c853);
const line = BorderSide(color: Color(0xffdddddd));

void main(List<String> args) {
  final home = switch (args.firstOrNull) {
    'todo' => const Todos(),
    'table' => const TablePage(),
    'anim' => const Anim(),
    _ => const Counter(),
  };
  runApp(MaterialApp(
    debugShowCheckedModeBanner: false,
    home: Scaffold(backgroundColor: Colors.white, body: home),
  ));
}

class TopButton extends StatelessWidget {
  const TopButton(this.text, {super.key, required this.onPressed});
  final String text;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => SizedBox(
        width: double.infinity,
        height: 60,
        child: FilledButton(
          style: FilledButton.styleFrom(backgroundColor: green, shape: const RoundedRectangleBorder()),
          onPressed: onPressed,
          child: Text(text, style: const TextStyle(fontSize: 18)),
        ),
      );
}

class Counter extends StatefulWidget {
  const Counter({super.key});
  @override
  State<Counter> createState() => _CounterState();
}

class _CounterState extends State<Counter> {
  int value = 0;

  @override
  Widget build(BuildContext context) => Column(children: [
        TopButton('+1', onPressed: () => setState(() => value++)),
        Expanded(child: Center(child: Text('$value', style: const TextStyle(fontSize: 48)))),
      ]);
}

class Todo {
  Todo(this.title);
  final String title;
  bool done = false;
}

class Todos extends StatefulWidget {
  const Todos({super.key});
  @override
  State<Todos> createState() => _TodosState();
}

class _TodosState extends State<Todos> {
  final todos = [for (var i = 0; i < 12; i++) Todo('Task $i')];
  final input = TextEditingController();
  String filter = 'All';

  void toggleAll() {
    final done = todos.any((t) => !t.done);
    for (final t in todos) {
      t.done = done;
    }
  }

  @override
  Widget build(BuildContext context) {
    final shown = [
      for (final t in todos)
        if (filter == 'All' || t.done == (filter == 'Completed')) t
    ];
    return Column(children: [
      TopButton('Toggle all', onPressed: () => setState(toggleAll)),
      TextField(
        controller: input,
        decoration: const InputDecoration(
            hintText: 'What needs to be done?', contentPadding: EdgeInsets.symmetric(horizontal: 16)),
        onSubmitted: (text) => setState(() {
          if (text.trim().isNotEmpty) todos.add(Todo(text.trim()));
          input.clear();
        }),
      ),
      Expanded(
        child: ListView.builder(
          padding: EdgeInsets.zero,
          itemCount: shown.length,
          itemExtent: 34,
          itemBuilder: (context, i) {
            final todo = shown[i];
            return DecoratedBox(
              decoration: const BoxDecoration(border: Border(bottom: line)),
              child: Row(children: [
                Checkbox(value: todo.done, onChanged: (on) => setState(() => todo.done = on!)),
                Expanded(
                  child: Text(todo.title,
                      style: todo.done
                          ? const TextStyle(
                              fontSize: 16, color: Color(0xff999999), decoration: TextDecoration.lineThrough)
                          : const TextStyle(fontSize: 16)),
                ),
                IconButton(
                    iconSize: 18,
                    padding: EdgeInsets.zero,
                    icon: const Icon(Icons.close),
                    onPressed: () => setState(() => todos.remove(todo))),
              ]),
            );
          },
        ),
      ),
      Padding(
        padding: const EdgeInsets.all(8),
        child: Row(children: [
          Expanded(child: Text('${todos.where((t) => !t.done).length} items left')),
          for (final name in ['All', 'Active', 'Completed'])
            TextButton(
              onPressed: () => setState(() => filter = name),
              child: Text(name, style: TextStyle(color: filter == name ? green : null)),
            ),
          TextButton(
            onPressed: () => setState(() => todos.removeWhere((t) => t.done)),
            child: const Text('Clear completed'),
          ),
        ]),
      ),
    ]);
  }
}

class Item {
  Item(int i)
      : number = '$i',
        name = 'Item $i',
        value = '${i * 37 % 1000 / 10}',
        state = i % 3 == 0 ? 'waiting' : 'ready';
  final String number, name, state;
  String value;
  bool changed = false;
}

class TablePage extends StatefulWidget {
  const TablePage({super.key});
  @override
  State<TablePage> createState() => _TablePageState();
}

class _TablePageState extends State<TablePage> {
  final rows = [for (var i = 0; i < 10000; i++) Item(i)];
  int n = 0;

  void update() {
    n++;
    for (var i = n % 10; i < rows.length; i += 10) {
      rows[i].value = '${(i * 37 + n) % 1000 / 10}';
      rows[i].changed = !rows[i].changed;
    }
  }

  @override
  Widget build(BuildContext context) => Column(children: [
        TopButton('Update every 10th row', onPressed: () => setState(update)),
        Expanded(
          child: ListView.builder(
            padding: EdgeInsets.zero,
            itemCount: rows.length,
            itemExtent: 28,
            itemBuilder: (context, i) {
              final row = rows[i];
              return DecoratedBox(
                decoration: BoxDecoration(
                    color: row.changed ? const Color(0xffe8f5e9) : null, border: const Border(bottom: line)),
                child: Row(children: [
                  for (final text in [row.number, row.name, row.value, row.state])
                    Expanded(child: Padding(padding: const EdgeInsets.only(left: 12), child: Text(text))),
                ]),
              );
            },
          ),
        ),
      ]);
}

/// The dots are drawn by one painter, as is usual for many moving shapes
class Anim extends StatefulWidget {
  const Anim({super.key});
  @override
  State<Anim> createState() => _AnimState();
}

class _AnimState extends State<Anim> with SingleTickerProviderStateMixin {
  final time = ValueNotifier(0.0);
  late final Ticker ticker = createTicker((elapsed) => time.value = elapsed.inMicroseconds / 1e6);

  @override
  void initState() {
    super.initState();
    ticker.start();
  }

  @override
  void dispose() {
    ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(painter: Dots(time), size: Size.infinite);
}

class Dots extends CustomPainter {
  Dots(this.time) : super(repaint: time);
  final ValueNotifier<double> time;

  @override
  void paint(Canvas canvas, Size size) {
    for (var i = 0; i < 500; i++) {
      // 2 s there, 2 s back, with `ease-in-out`
      final phase = (time.value + i * 0.037) % 4 / 2;
      var t = phase > 1 ? 2 - phase : phase;
      t = t * t * (3 - 2 * t);
      canvas.drawCircle(Offset(i % 25 * 30 + 8 + 60 * t, i ~/ 25 * 28 + 8 + 40 * t), 8,
          Paint()..color = green.withValues(alpha: 1 - 0.6 * t));
    }
  }

  @override
  bool shouldRepaint(Dots old) => false;
}
