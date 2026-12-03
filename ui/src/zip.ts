// A ZIP file of pictures, so that a set of them is saved in one go. PNG is compressed already: the
// files are stored as they are.

const TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});

export function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const b of bytes) c = TABLE[(c ^ b) & 255]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

export function zip(files: { name: string; bytes: Uint8Array }[]): Uint8Array {
  const parts: Uint8Array[] = [];
  const index: Uint8Array[] = [];
  let at = 0;
  const put = (list: Uint8Array[], bytes: Uint8Array) => list.push(bytes);
  for (const file of files) {
    const name = new TextEncoder().encode(file.name);
    const crc = crc32(file.bytes);
    // The fields both headers share: version, flags (UTF-8 names), method, time, date, crc and sizes.
    const shared = (view: DataView, from: number) => {
      view.setUint16(from, 20, true);
      view.setUint16(from + 2, 0x0800, true);
      view.setUint16(from + 8, 0x21, true);
      view.setUint32(from + 10, crc, true);
      view.setUint32(from + 14, file.bytes.length, true);
      view.setUint32(from + 18, file.bytes.length, true);
      view.setUint16(from + 22, name.length, true);
    };
    const local = new Uint8Array(30);
    new DataView(local.buffer).setUint32(0, 0x04034b50, true);
    shared(new DataView(local.buffer), 4);
    const central = new Uint8Array(46);
    const view = new DataView(central.buffer);
    view.setUint32(0, 0x02014b50, true);
    view.setUint16(4, 20, true);
    shared(view, 6);
    view.setUint32(42, at, true);
    put(index, central);
    put(index, name);
    for (const part of [local, name, file.bytes]) {
      put(parts, part);
      at += part.length;
    }
  }
  const size = index.reduce((s, p) => s + p.length, 0);
  const end = new Uint8Array(22);
  const view = new DataView(end.buffer);
  view.setUint32(0, 0x06054b50, true);
  view.setUint16(8, files.length, true);
  view.setUint16(10, files.length, true);
  view.setUint32(12, size, true);
  view.setUint32(16, at, true);
  const all = [...parts, ...index, end];
  const out = new Uint8Array(all.reduce((s, p) => s + p.length, 0));
  let write = 0;
  for (const p of all) {
    out.set(p, write);
    write += p.length;
  }
  return out;
}
