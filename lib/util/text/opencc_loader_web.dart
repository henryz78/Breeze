import 'package:zephyr/util/rust/web_rust_api.dart';

Future<void> loadOpenccDictionaries(Iterable<String> configs) =>
    WebRustApi.instance.loadOpencc(configs);
