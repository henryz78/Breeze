import 'package:web_socket_channel/io.dart';
import 'package:web_socket_channel/web_socket_channel.dart';
import 'package:zephyr/network/server/server_auth.dart';

WebSocketChannel openServerWebSocket(String baseUrl, Uri uri) =>
    IOWebSocketChannel.connect(
      uri,
      headers: ServerAuthTokens.headersOf(baseUrl),
    );
