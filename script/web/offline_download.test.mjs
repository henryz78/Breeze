// 下载到浏览器：数据解析、下载记录、导出 ZIP。运行：node --test script/web/offline_download.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';
import { crc32 } from 'node:zlib';

import { makeZip, readFrames, safeName } from '../../web/offline_download.js';

const { buildRecord, joinChapters } = globalThis.breezeStore;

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

const chapter = (id, order, name = id) => ({ id, name, order, logicalKey: id, storageChapterId: id, images: [] });

test('分几次下载的章节合在一起，重新下载的换成新的', () => {
  const joined = joinChapters([chapter('c3', 3), chapter('c1', 1, '旧')], [chapter('c1', 1, '新')]);
  assert.deepEqual(joined.map(({ id, name }) => [id, name]), [['c1', '新'], ['c3', 'c3']]);
});

test('重新下载时，用户改过的标题和编号不变', () => {
  const detail = { comicInfo: { title: '原名' }, extern: { version: 'v2' } };
  const chapters = [chapter('c1', 1)];
  const info = { source: 's', comicId: 'a', detail, chapters };
  const { record: first } = buildRecord(info);
  assert.equal(first.uniqueKey, 's:a');
  assert.equal(first.title, '原名');

  const { record, payload } = buildRecord(info, { ...first, titleOverride: '我的名字' });
  assert.equal(record.id, first.id);
  assert.equal(record.createdAt, first.createdAt);
  assert.equal(record.title, '我的名字');
  const saved = JSON.parse(payload.detailJson);
  assert.equal(saved.eps[0].id, 'c1');
  assert.deepEqual(saved.extern, { version: 'v2', downloadChapters: chapters });
});

test('ZIP 的目录、位置和校验码正确', async () => {
  const contents = files.map(([name, data]) => ({ name, blob: new Blob([data]) }));
  const zip = Buffer.from(await (await makeZip(contents)).arrayBuffer());
  const end = zip.subarray(-22);
  assert.equal(end.readUInt32LE(0), 0x06054b50);
  assert.equal(end.readUInt16LE(10), files.length);
  let at = end.readUInt32LE(16);
  for (const [name, data] of files) {
    assert.equal(zip.readUInt32LE(at), 0x02014b50);
    assert.equal(zip.readUInt32LE(at + 16), crc32(data));
    const nameLength = zip.readUInt16LE(at + 28);
    assert.equal(zip.toString('utf8', at + 46, at + 46 + nameLength), name);
    const local = zip.readUInt32LE(at + 42);
    assert.equal(zip.readUInt32LE(local), 0x04034b50);
    const start = local + 30 + zip.readUInt16LE(local + 26);
    assert.deepEqual(zip.subarray(start, start + zip.readUInt32LE(local + 18)), data);
    at += 46 + nameLength;
  }
  assert.equal(at, zip.length - 22);
});

test('文件名里不能用的字符会换掉', () => {
  assert.equal(safeName('第1话: a/b?.', 'x'), '第1话_ a_b_');
  assert.equal(safeName('...', 'x'), 'x');
});
