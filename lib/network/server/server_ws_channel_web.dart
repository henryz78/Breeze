import 'package:web_socket_channel/web_socket_channel.dart';

WebSocketChannel openServerWebSocket(String baseUrl, Uri uri) =>
    WebSocketChannel.connect(uri);
