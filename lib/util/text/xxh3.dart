/// XXH3-128（种子 0），与 Rust 侧 `xxhash_rust::xxh3::xxh3_128` 结果一致。
///
/// 下载目录名由它生成。网页里没有 Rust 库，且编译成 JS 时没有 64 位整数，所以用
/// [BigInt] 实现；输入都是短字符串，速度足够。
library;

import 'dart:typed_data';

final BigInt _mask32 = (BigInt.one << 32) - BigInt.one;
final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;

BigInt _hex(String value) => BigInt.parse(value, radix: 16);

final BigInt _prime32A = _hex('9E3779B1');
final BigInt _prime32B = _hex('85EBCA77');
final BigInt _prime32C = _hex('C2B2AE3D');
final BigInt _prime64A = _hex('9E3779B185EBCA87');
final BigInt _prime64B = _hex('C2B2AE3D27D4EB4F');
final BigInt _prime64C = _hex('165667B19E3779F9');
final BigInt _prime64D = _hex('85EBCA77C2B2AE63');
final BigInt _prime64E = _hex('27D4EB2F165667C5');
final BigInt _mixPrimeA = _hex('165667919E3779F9');
final BigInt _mixPrimeB = _hex('9FB21C651E98DF25');

final Uint8List _secret = _bytes(
  'b8fe6c3923a44bbe7c01812cf721ad1cded46de9839097db7240a4a4b7b3671f'
  'cb79e64eccc0e578825ad07dccff7221b8084674f743248ee03590e6813a264c'
  '3c2852bb91c300cb88d0658b1b532ea371644897a20df94e3819ef46a9deacd8'
  'a8fa763fe39c343ff9dcbbc7c70b4f1d8a51e04bcdb45931c89f7ec9d9787364'
  'eac5ac8334d3ebc3c581a0fffa1363eb170ddd51b7f0da49d316552629d4689e'
  '2b16be587d47a1fc8ff8b8d17ad031ce45cb3a8f95160428afd7fbcabb4b407e',
);

Uint8List _bytes(String hex) => Uint8List.fromList(<int>[
  for (var i = 0; i < hex.length; i += 2)
    int.parse(hex.substring(i, i + 2), radix: 16),
]);

/// 返回 [input] 的 128 位哈希值。
BigInt xxh3Hash128(Uint8List input) {
  final (low, high) = switch (input.length) {
    0 => (
      _avalanche64(_read64(_secret, 64) ^ _read64(_secret, 72)),
      _avalanche64(_read64(_secret, 80) ^ _read64(_secret, 88)),
    ),
    <= 3 => _hash1To3(input),
    <= 8 => _hash4To8(input),
    <= 16 => _hash9To16(input),
    <= 240 => _hash17To240(input),
    _ => _hashLong(input),
  };
  return (high << 64) | low;
}

(BigInt, BigInt) _hash1To3(Uint8List input) {
  final length = input.length;
  final low =
      (BigInt.from(input[length >> 1]) << 24) |
      BigInt.from(input[0] << 16 | length << 8 | input[length - 1]);
  final swapped = _swap(low, 4);
  final high = ((swapped << 13) | (swapped >> 19)) & _mask32;
  return (
    _avalanche64(low ^ _read32(_secret, 0) ^ _read32(_secret, 4)),
    _avalanche64(high ^ _read32(_secret, 8) ^ _read32(_secret, 12)),
  );
}

(BigInt, BigInt) _hash4To8(Uint8List input) {
  final length = input.length;
  final value = _read32(input, 0) | (_read32(input, length - 4) << 32);
  final keyed = value ^ _read64(_secret, 16) ^ _read64(_secret, 24);
  final product = keyed * ((_prime64A + BigInt.from(length << 2)) & _mask64);
  var low = product & _mask64;
  final high = ((product >> 64) + (low << 1)) & _mask64;
  low ^= high >> 3;
  low = ((low ^ (low >> 35)) * _mixPrimeB) & _mask64;
  return (low ^ (low >> 28), _avalanche(high));
}

(BigInt, BigInt) _hash9To16(Uint8List input) {
  final length = input.length;
  var high = _read64(input, length - 8);
  final mixed =
      (_read64(input, 0) ^ high ^ _read64(_secret, 32) ^ _read64(_secret, 40)) *
      _prime64A;
  var productLow =
      ((mixed & _mask64) + (BigInt.from(length - 1) << 54)) & _mask64;
  high ^= _read64(_secret, 48) ^ _read64(_secret, 56);
  final productHigh =
      ((mixed >> 64) + high + (high & _mask32) * (_prime32B - BigInt.one)) &
      _mask64;
  productLow ^= _swap(productHigh, 8);
  final product = productLow * _prime64B;
  return (
    _avalanche(product & _mask64),
    _avalanche(((product >> 64) + productHigh * _prime64B) & _mask64),
  );
}

(BigInt, BigInt) _hash17To240(Uint8List input) {
  final length = input.length;
  final size = BigInt.from(length);
  var low = (size * _prime64A) & _mask64;
  var high = BigInt.zero;

  void mix(int first, int second, int secret) {
    low = (low + _mix16(input, first, secret)) & _mask64;
    low ^= (_read64(input, second) + _read64(input, second + 8)) & _mask64;
    high = (high + _mix16(input, second, secret + 16)) & _mask64;
    high ^= (_read64(input, first) + _read64(input, first + 8)) & _mask64;
  }

  if (length <= 128) {
    for (var i = (length - 1) ~/ 32; i >= 0; i--) {
      mix(16 * i, length - 16 * (i + 1), 32 * i);
    }
  } else {
    for (var i = 0; i < 4; i++) {
      mix(32 * i, 32 * i + 16, 32 * i);
    }
    low = _avalanche(low);
    high = _avalanche(high);
    for (var i = 4; i < length ~/ 32; i++) {
      mix(32 * i, 32 * i + 16, 3 + 32 * (i - 4));
    }
    mix(length - 16, length - 32, 103);
  }

  final tail =
      (low * _prime64A + high * _prime64D + size * _prime64B) & _mask64;
  return (_avalanche((low + high) & _mask64), (-_avalanche(tail)) & _mask64);
}

(BigInt, BigInt) _hashLong(Uint8List input) {
  const stripe = 64;
  final length = input.length;
  final size = BigInt.from(length);
  final lanes = <BigInt>[
    _prime32C,
    _prime64A,
    _prime64B,
    _prime64C,
    _prime64D,
    _prime32B,
    _prime64E,
    _prime32A,
  ];

  void accumulate(int offset, int secret) {
    for (var i = 0; i < 8; i++) {
      final value = _read64(input, offset + 8 * i);
      final keyed = value ^ _read64(_secret, secret + 8 * i);
      lanes[i ^ 1] = (lanes[i ^ 1] + value) & _mask64;
      lanes[i] = (lanes[i] + (keyed & _mask32) * (keyed >> 32)) & _mask64;
    }
  }

  final stripesPerBlock = (_secret.length - stripe) ~/ 8;
  final stripes = (length - 1) ~/ stripe;
  for (var i = 0; i < stripes; i++) {
    accumulate(i * stripe, i % stripesPerBlock * 8);
    if ((i + 1) % stripesPerBlock != 0) continue;
    for (var lane = 0; lane < 8; lane++) {
      final value = lanes[lane];
      final key = _read64(_secret, _secret.length - stripe + 8 * lane);
      lanes[lane] = ((value ^ (value >> 47) ^ key) * _prime32A) & _mask64;
    }
  }
  accumulate(length - stripe, _secret.length - stripe - 7);

  BigInt merge(int secret, BigInt start) {
    var result = start;
    for (var i = 0; i < 4; i++) {
      result += _foldMultiply(
        lanes[2 * i] ^ _read64(_secret, secret + 16 * i),
        lanes[2 * i + 1] ^ _read64(_secret, secret + 16 * i + 8),
      );
    }
    return _avalanche(result & _mask64);
  }

  return (
    merge(11, (size * _prime64A) & _mask64),
    merge(_secret.length - stripe - 11, _mask64 ^ (size * _prime64B & _mask64)),
  );
}

BigInt _mix16(Uint8List input, int offset, int secret) => _foldMultiply(
  _read64(input, offset) ^ _read64(_secret, secret),
  _read64(input, offset + 8) ^ _read64(_secret, secret + 8),
);

BigInt _foldMultiply(BigInt left, BigInt right) {
  final product = left * right;
  return (product & _mask64) ^ (product >> 64);
}

BigInt _avalanche(BigInt value) {
  final mixed = ((value ^ (value >> 37)) * _mixPrimeA) & _mask64;
  return mixed ^ (mixed >> 32);
}

/// XXH64 的收尾混淆，短输入使用。
BigInt _avalanche64(BigInt value) {
  var mixed = ((value ^ (value >> 33)) * _prime64B) & _mask64;
  mixed = ((mixed ^ (mixed >> 29)) * _prime64C) & _mask64;
  return mixed ^ (mixed >> 32);
}

BigInt _read32(Uint8List bytes, int offset) => BigInt.from(
  ByteData.sublistView(bytes, offset, offset + 4).getUint32(0, Endian.little),
);

BigInt _read64(Uint8List bytes, int offset) =>
    _read32(bytes, offset) | (_read32(bytes, offset + 4) << 32);

BigInt _swap(BigInt value, int byteCount) {
  var result = BigInt.zero;
  for (var i = 0; i < byteCount; i++) {
    result = (result << 8) | ((value >> (8 * i)) & BigInt.from(255));
  }
  return result;
}
