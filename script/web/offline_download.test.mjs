// 离线书架的数据解析。运行：node --test script/web/offline_download.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';

import { readFrames } from '../../web/offline_download.js';

const files = [
  ['1.第一章/1.png', Buffer.from([1, 2, 3])],
  ['empty', Buffer.alloc(0)],
  ['comic_info.json', Buffer.from('{}')],
];
const encoded = Buffer.concat(
  files.flat().flatMap((part) => {
    const content = Buffer.from(part);
    const length = Buffer.alloc(4);
    length.writeUInt32BE(content.length);
    return [length, content];
  }),
);

async function decode(bytes, chunkSize) {
  const chunks = [];
  for (let at = 0; at < bytes.length; at += chunkSize) {
    chunks.push(new Uint8Array(bytes.subarray(at, at + chunkSize)));
  }
  const result = [];
  for await (const { name, data } of readFrames(ReadableStream.from(chunks))) {
    result.push([name, Buffer.from(data)]);
  }
  return result;
}

test('网络怎么分块都能还原', async () => {
  for (let size = 1; size <= encoded.length; size++) {
    assert.deepEqual(await decode(encoded, size), files);
  }
});

test('中途断开时报错，不当成下完了', async () => {
  const ends = [];
  for (let length = 1; length < encoded.length; length++) {
    await decode(encoded.subarray(0, length), 7).then(
      (result) => ends.push(result.length),
      () => {},
    );
  }
  // 只有刚好停在两个文件之间才不报错；这种由有没有收到 comic_info.json 判断。
  assert.deepEqual(ends, [1, 2]);
});
