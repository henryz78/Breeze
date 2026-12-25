import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';
import 'dart:ui';

import 'package:http/http.dart' as http;
import 'package:zephyr/i18n/i18n_helper.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/src/rust/frb_generated.dart';
import 'package:zephyr/util/text/opencc_dictionary.dart';
import 'package:zephyr/util/text/xxh3.dart';

/// 浏览器能自己完成的 FRB 函数。
///
/// 没有列出的函数依赖本地文件或本地 QuickJS，调用时抛 [UnsupportedError]。
class WebRustApi implements RustLibApi {
  WebRustApi._();

  static final WebRustApi instance = WebRustApi._();

  final Map<String, OpenccConverter> _converters = <String, OpenccConverter>{};
  final Map<String, Future<String>> _dictionaries = <String, Future<String>>{};
  String? _deviceId;

  /// 预先加载 [configs] 的词典。转换函数是同步的，没加载好时原样返回。
  Future<void> loadOpencc(Iterable<String> configs) => Future.wait(
    configs.where((config) => !_converters.containsKey(config)).map((
      config,
    ) async {
      _converters[config] = await OpenccConverter.load(config, _dictionary);
    }),
  );

  Future<String> _dictionary(String name) async {
    try {
      // 静态文件的响应头不带 charset，`http.read` 会按 latin1 解码。
      return await (_dictionaries[name] ??= http
          .readBytes(Uri.base.resolve('opencc/$name.txt'))
          .then(utf8.decode));
    } catch (_) {
      // 下次再试，不缓存失败。
      unawaited(_dictionaries.remove(name));
      rethrow;
    }
  }

  @override
  String crateApiQjsOpenccConvert({
    required String text,
    required String config,
  }) => _converters[config]?.convert(text) ?? text;

  @override
  String crateApiSimpleEncodePath({required String path}) =>
      'f_${xxh3Hash128(utf8.encode(path))}';

  @override
  Future<Uint8List> crateApiSimpleDecompressExtreme({
    required List<int> data,
  }) => ServerSession.instance.requireClient.decompressBrotli(data);

  // 压缩包的读写由服务端完成，路径与 [ServerFileSystem] 一致。

  static Future<Map<String, dynamic>> _files(
    String operation,
    Map<String, Object?> body,
  ) => ServerSession.instance.requireClient.runFileOperation(operation, body);

  @override
  Future<void> crateApiComicArchiveExtractComicArchive({
    required String archivePath,
    required String extractDir,
  }) => _files('extract-comic', {'path': archivePath, 'to': extractDir});

  @override
  Future<void> crateApiDataBackupExtractDataBackupZip({
    required String zipPath,
    required String extractDir,
  }) => _files('extract-backup', {'path': zipPath, 'to': extractDir});

  @override
  Future<void> crateApiDataBackupCreateDataBackupZip({
    required String zipPath,
    required String dataDir,
    String? downloadDir,
  }) => _files('create-backup', {
    'path': zipPath,
    'dataDir': dataDir,
    'downloadDir': downloadDir,
  });

  @override
  Future<String> crateApiDataBackupReadDataBackupConfig({
    required String zipPath,
  }) async =>
      (await _files('backup-config', {'path': zipPath}))['config'] as String;

  @override
  List<String> crateApiLocalizationGetSystemLanguages() {
    final languages = PlatformDispatcher.instance.locales
        .map((locale) => _normalizeLocale(locale.toLanguageTag()))
        .toSet()
        .toList();
    return languages.isEmpty ? <String>['en-US'] : languages;
  }

  @override
  String crateApiLocalizationGetSystemLanguage() =>
      crateApiLocalizationGetSystemLanguages().first;

  @override
  String crateApiLocalizationFormatLocaleBcp47({required String locale}) =>
      _normalizeLocale(locale);

  /// 与 Rust 侧 `normalize_locale` 的约定一致：中文简化成 `zh-CN` 这类写法。
  static String _normalizeLocale(String raw) {
    final locale = I18nHelper.localeFromBcp47(
      raw.replaceAll('_', '-').split('.').first,
    );
    if (locale.languageCode != 'zh') return locale.toLanguageTag();
    return switch ((locale.scriptCode?.toLowerCase(), locale.countryCode)) {
      ('hans', 'CN' || null) || (null, null) => 'zh-CN',
      ('hant', 'TW' || null) => 'zh-TW',
      ('hant', 'HK') => 'zh-HK',
      _ => locale.toLanguageTag(),
    };
  }

  @override
  String crateApiLocalizationGetSystemTimezone() =>
      _DateTimeFormat().resolvedOptions().timeZone;

  @override
  String crateApiSimpleGetSystemTimeZone() =>
      crateApiLocalizationGetSystemTimezone();

  @override
  String crateApiLocalizationGetSystemTimezoneOffset() =>
      I18nHelper.formatTimeZoneOffset(DateTime.now().timeZoneOffset);

  @override
  void crateApiSyncDeviceSetSyncDeviceId({required String id}) =>
      _deviceId = id;

  @override
  String? crateApiSyncDeviceSyncDeviceId() => _deviceId;

  // 下面这些开关作用于本地 Rust 网络栈与 QuickJS。Web 上网络请求由服务端发出，
  // 代理、DoH 等用服务端自己的配置（`/runtime/network`），这里不需要做任何事。

  @override
  void crateApiQjsSetHttpProxy({required String proxy}) {}

  @override
  void crateApiQjsSetSocks5Proxy({required String proxy}) {}

  @override
  void crateApiQjsSetDohConfig({
    required bool enabled,
    required List<String> providers,
  }) {}

  @override
  void crateApiQjsSetAllowPrivateNetwork({required bool enabled}) {}

  @override
  void crateApiQjsSetTlsVerifyEnabled({required bool enabled}) {}

  @override
  void crateApiQjsSetHttpRequestsBlocked({required bool blocked}) {}

  @override
  void crateApiQjsSetHostCacheGcEnabled({required bool enabled}) {}

  @override
  void crateApiQjsSetLogHttpForward({required String url}) {}

  @override
  void crateApiQjsSetQjsErrorMessageLanguage({required String lang}) {}

  @override
  void crateApiQjsSetQjsErrorStackEnabled({required bool enabled}) {}

  @override
  void crateApiQjsRegisterFunction({
    required String functionName,
    required FutureOr<String> Function(String) dartCallback,
  }) {}

  @override
  void crateApiSimpleEnableRustLog({required bool enabled}) {}

  @override
  void crateApiSimpleEnableStacktrace({required bool enabled}) {}

  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnsupportedError(
    'not available in the browser: ${invocation.memberName}',
  );
}

@JS('Intl.DateTimeFormat')
extension type _DateTimeFormat._(JSObject _) implements JSObject {
  external factory _DateTimeFormat();

  external _ResolvedOptions resolvedOptions();
}

extension type _ResolvedOptions._(JSObject _) implements JSObject {
  external String get timeZone;
}
