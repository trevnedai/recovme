// Made-up files for the Windows test. Nothing in them is real: the photos are
// painted by photos.ps1, everything else is written here.
import { crc32, deflateSync } from "node:zlib";

const u16 = (n) => { const b = Buffer.alloc(2); b.writeUInt16LE(n); return b; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
const be32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };

/** Bytes that look random and are the same in every run. */
export function noise(seed, length) {
  const out = Buffer.alloc(length);
  let x = seed * 2654435761 >>> 0 || 1;
  for (let i = 0; i < length; i++) {
    x ^= x << 13; x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5; x >>>= 0;
    out[i] = x & 255;
  }
  return out;
}

export function text(title, lines) {
  let s = `${title}\r\n\r\n`;
  for (let i = 1; i <= lines; i++) s += `Line ${i} of a made-up note, written for a test of RecovMe.\r\n`;
  return Buffer.from(s, "utf8");
}

/** An archive with the given { name: Buffer } files, not compressed. */
export function zip(files) {
  const parts = [], list = [];
  let at = 0;
  for (const [name, data] of Object.entries(files)) {
    const n = Buffer.from(name, "utf8");
    const same = [u16(20), u16(0x800), u16(0), u16(0x6000), u16(0x5a21), u32(crc32(data)), u32(data.length), u32(data.length), u16(n.length), u16(0)];
    const head = Buffer.concat([Buffer.from("PK\x03\x04", "latin1"), ...same, n]);
    list.push(Buffer.concat([Buffer.from("PK\x01\x02", "latin1"), u16(20), ...same, u16(0), u16(0), u16(0), u32(0), u32(at), n]));
    parts.push(head, data);
    at += head.length + data.length;
  }
  const contents = Buffer.concat(list);
  const count = u16(list.length);
  return Buffer.concat([...parts, contents, Buffer.from("PK\x05\x06", "latin1"), u16(0), u16(0), count, count, u32(contents.length), u32(at), u16(0)]);
}

/** A small Word document with one paragraph and an attachment that gives it some size. */
export function docx(words, seed) {
  const xml = (s) => Buffer.from(`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n${s}`, "utf8");
  return zip({
    "[Content_Types].xml": xml('<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="bin" ContentType="application/octet-stream"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'),
    "_rels/.rels": xml('<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'),
    "word/document.xml": xml(`<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>${words}</w:t></w:r></w:p></w:body></w:document>`),
    "word/embeddings/sample.bin": noise(seed, 40_000),
  });
}

/** One page with one line of text, with a correct table of contents. */
export function pdf(words) {
  const page = `BT /F1 24 Tf 60 700 Td (${words}) Tj ET`;
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    `<< /Length ${page.length} >>\nstream\n${page}\nendstream`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let s = "%PDF-1.4\n";
  const at = objects.map((o, i) => {
    const here = s.length;
    s += `${i + 1} 0 obj\n${o}\nendobj\n`;
    return here;
  });
  const table = s.length;
  s += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${at.map((n) => `${String(n).padStart(10, "0")} 00000 n \n`).join("")}`;
  s += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${table}\n%%EOF\n`;
  return Buffer.from(s, "latin1");
}

/** A video file with its index in front and noise for the pictures: whole in structure, nothing to watch. */
export function mp4(seed, length) {
  const box = (name, ...body) => {
    const b = Buffer.concat(body);
    return Buffer.concat([be32(b.length + 8), Buffer.from(name, "latin1"), b]);
  };
  const zeros = (n) => Buffer.alloc(n);
  const start = box("ftyp", Buffer.from("isom", "latin1"), be32(512), Buffer.from("isomiso2mp41", "latin1"));
  const index = (offset) => box("moov",
    box("mvhd", zeros(12), be32(1000), be32(1000), be32(0x10000), zeros(76), be32(2)),
    box("trak",
      box("tkhd", be32(3), zeros(8), be32(1), zeros(4), be32(1000), zeros(60)),
      box("mdia",
        box("mdhd", zeros(12), be32(1000), be32(1000), zeros(4)),
        box("hdlr", zeros(8), Buffer.from("vide", "latin1"), zeros(13)),
        box("minf", box("stbl",
          box("stsd", zeros(8)),
          box("stts", zeros(4), be32(1), be32(1), be32(1000)),
          box("stsc", zeros(4), be32(1), be32(1), be32(1), be32(1)),
          box("stsz", zeros(4), be32(length), be32(1)),
          box("stco", zeros(4), be32(1), be32(offset)))))));
  const offset = start.length + index(0).length + 8;
  return Buffer.concat([start, index(offset), box("mdat", noise(seed, length))]);
}

/** Two seconds of a plain tone. */
export function wav(hertz) {
  const rate = 22_050, samples = rate * 2;
  const data = Buffer.alloc(samples * 2);
  for (let i = 0; i < samples; i++) data.writeInt16LE(Math.round(9000 * Math.sin((i / rate) * hertz * 2 * Math.PI)), i * 2);
  return Buffer.concat([
    Buffer.from("RIFF", "latin1"), u32(36 + data.length), Buffer.from("WAVEfmt ", "latin1"),
    u32(16), u16(1), u16(1), u32(rate), u32(rate * 2), u16(2), u16(16), Buffer.from("data", "latin1"), u32(data.length), data,
  ]);
}

/** A small picture, only for trying this script without Windows. */
export function png(seed, side = 400) {
  const rows = [];
  for (let y = 0; y < side; y++) rows.push(Buffer.from([0]), noise(seed * 5000 + y + 1, side * 3));
  const chunk = (name, data) => {
    const body = Buffer.concat([Buffer.from(name, "latin1"), data]);
    return Buffer.concat([be32(data.length), body, be32(crc32(body))]);
  };
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10]),
    chunk("IHDR", Buffer.concat([be32(side), be32(side), Buffer.from([8, 2, 0, 0, 0])])),
    chunk("IDAT", deflateSync(Buffer.concat(rows))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
