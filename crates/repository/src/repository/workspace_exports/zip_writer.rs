//! A ZIP archive written front to back as a series of parts, which can stop
//! after any part and continue in another process.
//!
//! Every entry is deflated and followed by a data descriptor, so nothing
//! written has to be changed later. Before a part is cut, the open entry's
//! compressor is fully flushed: its output then ends on a byte boundary and
//! refers to nothing before it, so a new compressor can continue the same
//! deflate stream after a restart. The CRC-32 and sizes of the open entry are
//! part of the [`ZipCheckpoint`], and the central directory is written at the
//! end from the finished entries, which callers keep between parts.
//!
//! ZIP64 records are written only where a value does not fit the classic
//! fields: entries started as `large`, offsets past 4 GiB, and more than
//! 65,535 entries.

use chrono::{DateTime, Datelike, Timelike, Utc};
use flate2::{Compress, Compression, FlushCompress, Status};
use serde::{Deserialize, Serialize};

const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const DATA_DESCRIPTOR_SIGNATURE: u32 = 0x0807_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_END_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const ZIP64_EXTRA_TAG: u16 = 0x0001;
/// Sizes and CRC follow the data; the name is UTF-8.
const FLAGS: u16 = (1 << 3) | (1 << 11);
const METHOD_DEFLATE: u16 = 8;
const VERSION_DEFLATE: u16 = 20;
const VERSION_ZIP64: u16 = 45;
/// Made on Unix, so readers there apply the file mode below.
const VERSION_MADE_BY: u16 = (3 << 8) | VERSION_ZIP64;
/// A regular file readable by everyone (`0o100644`).
const UNIX_FILE_ATTRIBUTES: u32 = 0o100_644 << 16;
const MAX_U16: u64 = 0xFFFF;
const MAX_U32: u64 = 0xFFFF_FFFF;
const ZIP64_END_RECORD_SIZE: u64 = 44;
/// The earliest year a DOS timestamp holds.
const DOS_EPOCH_YEAR: i32 = 1980;
/// Room kept free in the output buffer for one deflate call.
const DEFLATE_HEADROOM: usize = 64 * 1024;
const DEFLATE_TEXT_LEVEL: u32 = 6;

/// An entry larger than this must be started as `large`: its deflated size
/// may otherwise outgrow the classic 32-bit fields.
pub(crate) const MAX_CLASSIC_ENTRY_BYTES: u64 = 4_000_000_000;

/// How an entry's data is deflated.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EntryCompression {
    /// Text and data that shrink.
    Text,
    /// Data that is compressed already, such as images and archives: kept as
    /// deflate's stored blocks, which costs nearly nothing.
    Stored,
}

impl EntryCompression {
    fn level(self) -> Compression {
        match self {
            Self::Text => Compression::new(DEFLATE_TEXT_LEVEL),
            Self::Stored => Compression::none(),
        }
    }
}

/// The entry being written when a part was cut.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OpenEntry {
    pub name: String,
    pub header_offset: u64,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub zip64: bool,
    pub compression: EntryCompression,
}

/// A written entry, as the central directory lists it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FinishedEntry {
    pub position: u32,
    pub name: String,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub header_offset: u64,
    pub zip64: bool,
}

/// Where the archive stands after the last part that was cut.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ZipCheckpoint {
    /// Bytes of the archive in earlier parts.
    pub offset: u64,
    /// Entries finished so far; the next one takes this position.
    pub entries: u32,
    pub open: Option<OpenEntry>,
    /// Where the central directory starts, once it has.
    pub central_directory_offset: Option<u64>,
}

struct Writing {
    entry: OpenEntry,
    compressor: Compress,
    crc: crc32fast::Hasher,
}

pub(crate) struct ZipStreamWriter {
    /// The archive offset of `pending[0]`.
    offset: u64,
    pending: Vec<u8>,
    open: Option<Writing>,
    entries: u32,
    finished: Vec<FinishedEntry>,
    central_directory_offset: Option<u64>,
    dos_time: u16,
    dos_date: u16,
}

impl ZipStreamWriter {
    /// Continues an archive from `checkpoint`, whose entries are dated
    /// `modified`.
    pub(crate) fn resume(checkpoint: ZipCheckpoint, modified: DateTime<Utc>) -> Self {
        let (dos_time, dos_date) = dos_timestamp(modified);
        let open = checkpoint.open.map(|entry| Writing {
            compressor: Compress::new(entry.compression.level(), false),
            crc: crc32fast::Hasher::new_with_initial_len(entry.crc32, entry.uncompressed_size),
            entry,
        });
        Self {
            offset: checkpoint.offset,
            pending: Vec::new(),
            open,
            entries: checkpoint.entries,
            finished: Vec::new(),
            central_directory_offset: checkpoint.central_directory_offset,
            dos_time,
            dos_date,
        }
    }

    /// Bytes written since the last part.
    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// The archive offset of the next byte.
    pub(crate) fn position(&self) -> u64 {
        self.offset + self.pending.len() as u64
    }

    pub(crate) fn has_open_entry(&self) -> bool {
        self.open.is_some()
    }

    /// Starts an entry. `large` entries carry ZIP64 sizes; an entry that may
    /// exceed [`MAX_CLASSIC_ENTRY_BYTES`] must be large.
    pub(crate) fn start_entry(&mut self, name: &str, compression: EntryCompression, large: bool) {
        assert!(self.open.is_none(), "an entry is still open");
        assert!(
            self.central_directory_offset.is_none(),
            "the central directory has started"
        );
        let header_offset = self.position();
        let name_bytes = name.as_bytes();
        let out = &mut self.pending;
        put_u32(out, LOCAL_HEADER_SIGNATURE);
        put_u16(
            out,
            if large {
                VERSION_ZIP64
            } else {
                VERSION_DEFLATE
            },
        );
        put_u16(out, FLAGS);
        put_u16(out, METHOD_DEFLATE);
        put_u16(out, self.dos_time);
        put_u16(out, self.dos_date);
        put_u32(out, 0);
        let unknown_size = if large { MAX_U32 as u32 } else { 0 };
        put_u32(out, unknown_size);
        put_u32(out, unknown_size);
        put_u16(out, name_bytes.len() as u16);
        put_u16(out, if large { 20 } else { 0 });
        out.extend_from_slice(name_bytes);
        if large {
            put_u16(out, ZIP64_EXTRA_TAG);
            put_u16(out, 16);
            put_u64(out, 0);
            put_u64(out, 0);
        }
        self.open = Some(Writing {
            entry: OpenEntry {
                name: name.to_owned(),
                header_offset,
                crc32: 0,
                compressed_size: 0,
                uncompressed_size: 0,
                zip64: large,
                compression,
            },
            compressor: Compress::new(compression.level(), false),
            crc: crc32fast::Hasher::new(),
        });
    }

    /// Adds `data` to the open entry.
    pub(crate) fn write(&mut self, data: &[u8]) {
        let writing = self.open.as_mut().expect("an entry is open");
        writing.crc.update(data);
        writing.entry.uncompressed_size += data.len() as u64;
        writing.entry.compressed_size += deflate(
            &mut writing.compressor,
            data,
            FlushCompress::None,
            &mut self.pending,
        );
    }

    /// Ends the open entry with its data descriptor.
    pub(crate) fn finish_entry(&mut self) {
        let mut writing = self.open.take().expect("an entry is open");
        writing.entry.compressed_size += deflate(
            &mut writing.compressor,
            &[],
            FlushCompress::Finish,
            &mut self.pending,
        );
        let entry = writing.entry;
        let crc32 = writing.crc.finalize();
        let out = &mut self.pending;
        put_u32(out, DATA_DESCRIPTOR_SIGNATURE);
        put_u32(out, crc32);
        if entry.zip64 {
            put_u64(out, entry.compressed_size);
            put_u64(out, entry.uncompressed_size);
        } else {
            put_u32(out, entry.compressed_size as u32);
            put_u32(out, entry.uncompressed_size as u32);
        }
        self.finished.push(FinishedEntry {
            position: self.entries,
            name: entry.name,
            crc32,
            compressed_size: entry.compressed_size,
            uncompressed_size: entry.uncompressed_size,
            header_offset: entry.header_offset,
            zip64: entry.zip64,
        });
        self.entries += 1;
    }

    /// A whole entry at once.
    pub(crate) fn write_entry(&mut self, name: &str, compression: EntryCompression, data: &[u8]) {
        self.start_entry(name, compression, false);
        self.write(data);
        self.finish_entry();
    }

    /// The uncompressed size of the open entry so far.
    pub(crate) fn open_entry_size(&self) -> Option<u64> {
        self.open
            .as_ref()
            .map(|writing| writing.entry.uncompressed_size)
    }

    /// Cuts a part: the bytes written since the last one, the entries
    /// finished since then, and the checkpoint to continue after them.
    pub(crate) fn cut_part(&mut self) -> (Vec<u8>, Vec<FinishedEntry>, ZipCheckpoint) {
        let open = self.open.as_mut().map(|writing| {
            writing.entry.compressed_size += deflate(
                &mut writing.compressor,
                &[],
                FlushCompress::Full,
                &mut self.pending,
            );
            OpenEntry {
                crc32: writing.crc.clone().finalize(),
                ..writing.entry.clone()
            }
        });
        let part = std::mem::take(&mut self.pending);
        self.offset += part.len() as u64;
        let checkpoint = ZipCheckpoint {
            offset: self.offset,
            entries: self.entries,
            open,
            central_directory_offset: self.central_directory_offset,
        };
        (part, std::mem::take(&mut self.finished), checkpoint)
    }

    /// Entries finished since the last part, which no checkpoint holds yet.
    pub(crate) fn unsaved_entries(&self) -> &[FinishedEntry] {
        &self.finished
    }

    /// Starts the central directory after the last entry.
    pub(crate) fn start_central_directory(&mut self) {
        assert!(self.open.is_none(), "an entry is still open");
        if self.central_directory_offset.is_none() {
            self.central_directory_offset = Some(self.position());
        }
    }

    /// Lists one entry in the central directory, in position order.
    pub(crate) fn write_central_header(&mut self, entry: &FinishedEntry) {
        assert!(
            self.central_directory_offset.is_some(),
            "the central directory has not started"
        );
        let large_sizes = entry.zip64;
        let large_offset = entry.header_offset >= MAX_U32;
        let mut extra = Vec::new();
        if large_sizes {
            put_u64(&mut extra, entry.uncompressed_size);
            put_u64(&mut extra, entry.compressed_size);
        }
        if large_offset {
            put_u64(&mut extra, entry.header_offset);
        }
        let name = entry.name.as_bytes();
        let out = &mut self.pending;
        put_u32(out, CENTRAL_HEADER_SIGNATURE);
        put_u16(out, VERSION_MADE_BY);
        put_u16(
            out,
            if extra.is_empty() {
                VERSION_DEFLATE
            } else {
                VERSION_ZIP64
            },
        );
        put_u16(out, FLAGS);
        put_u16(out, METHOD_DEFLATE);
        put_u16(out, self.dos_time);
        put_u16(out, self.dos_date);
        put_u32(out, entry.crc32);
        put_u32(out, capped(entry.compressed_size, large_sizes));
        put_u32(out, capped(entry.uncompressed_size, large_sizes));
        put_u16(out, name.len() as u16);
        put_u16(
            out,
            if extra.is_empty() {
                0
            } else {
                4 + extra.len() as u16
            },
        );
        put_u16(out, 0);
        put_u16(out, 0);
        put_u16(out, 0);
        put_u32(out, UNIX_FILE_ATTRIBUTES);
        put_u32(out, capped(entry.header_offset, large_offset));
        out.extend_from_slice(name);
        if !extra.is_empty() {
            put_u16(out, ZIP64_EXTRA_TAG);
            put_u16(out, extra.len() as u16);
            out.extend_from_slice(&extra);
        }
    }

    /// Ends the archive after the central directory lists every entry.
    pub(crate) fn finish_archive(&mut self) {
        let start = self
            .central_directory_offset
            .expect("the central directory has started");
        let size = self.position() - start;
        let count = u64::from(self.entries);
        let zip64 = count >= MAX_U16 || size >= MAX_U32 || start >= MAX_U32;
        if zip64 {
            let record = self.position();
            let out = &mut self.pending;
            put_u32(out, ZIP64_END_SIGNATURE);
            put_u64(out, ZIP64_END_RECORD_SIZE);
            put_u16(out, VERSION_MADE_BY);
            put_u16(out, VERSION_ZIP64);
            put_u32(out, 0);
            put_u32(out, 0);
            put_u64(out, count);
            put_u64(out, count);
            put_u64(out, size);
            put_u64(out, start);
            put_u32(out, ZIP64_LOCATOR_SIGNATURE);
            put_u32(out, 0);
            put_u64(out, record);
            put_u32(out, 1);
        }
        let out = &mut self.pending;
        put_u32(out, END_SIGNATURE);
        put_u16(out, 0);
        put_u16(out, 0);
        let count = count.min(MAX_U16) as u16;
        put_u16(out, count);
        put_u16(out, count);
        put_u32(out, size.min(MAX_U32) as u32);
        put_u32(out, start.min(MAX_U32) as u32);
        put_u16(out, 0);
    }
}

/// `value`, or the marker that sends readers to the ZIP64 field.
fn capped(value: u64, large: bool) -> u32 {
    if large { MAX_U32 as u32 } else { value as u32 }
}

/// Deflates `input` into `out` and returns how many bytes it added.
fn deflate(
    compressor: &mut Compress,
    mut input: &[u8],
    flush: FlushCompress,
    out: &mut Vec<u8>,
) -> u64 {
    let start = out.len();
    loop {
        if out.capacity() - out.len() < DEFLATE_HEADROOM {
            out.reserve(DEFLATE_HEADROOM.max(input.len() / 2));
        }
        let before = compressor.total_in();
        let status = compressor
            .compress_vec(input, out, flush)
            .expect("deflate accepts any input");
        input = &input[(compressor.total_in() - before) as usize..];
        let room_left = out.len() < out.capacity();
        let done = match flush {
            FlushCompress::Finish => status == Status::StreamEnd,
            _ => input.is_empty() && room_left,
        };
        if done {
            return (out.len() - start) as u64;
        }
    }
}

fn dos_timestamp(at: DateTime<Utc>) -> (u16, u16) {
    let year = (at.year() - DOS_EPOCH_YEAR).clamp(0, 127) as u16;
    let time = ((at.hour() as u16) << 11) | ((at.minute() as u16) << 5) | (at.second() as u16 / 2);
    let date = (year << 9) | ((at.month() as u16) << 5) | at.day() as u16;
    (time, date)
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use super::*;

    fn now() -> DateTime<Utc> {
        "2026-12-18T10:30:00Z".parse().unwrap()
    }

    /// Writes the central directory from every entry and ends the archive.
    fn finish(writer: &mut ZipStreamWriter, saved: &mut Vec<FinishedEntry>, archive: &mut Vec<u8>) {
        writer.start_central_directory();
        let entries: Vec<_> = saved
            .iter()
            .chain(writer.unsaved_entries())
            .cloned()
            .collect();
        for entry in &entries {
            writer.write_central_header(entry);
        }
        writer.finish_archive();
        let (part, finished, _) = writer.cut_part();
        saved.extend(finished);
        archive.extend(part);
    }

    fn read_all(archive: Vec<u8>) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
        (0..zip.len())
            .map(|index| {
                let mut file = zip.by_index(index).unwrap();
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes).unwrap();
                (file.name().unwrap().into_owned(), bytes)
            })
            .collect()
    }

    #[test]
    fn entries_read_back_whole() {
        let mut writer = ZipStreamWriter::resume(ZipCheckpoint::default(), now());
        let mut saved = Vec::new();
        let mut archive = Vec::new();
        writer.write_entry("README.md", EntryCompression::Text, b"# Export\n");
        writer.write_entry("empty.jsonl", EntryCompression::Text, b"");
        writer.write_entry("files/a/b.bin", EntryCompression::Stored, &[7; 100_000]);
        finish(&mut writer, &mut saved, &mut archive);
        let entries = read_all(archive);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], ("README.md".to_owned(), b"# Export\n".to_vec()));
        assert_eq!(entries[1].1, b"");
        assert_eq!(entries[2].1, vec![7; 100_000]);
    }

    /// Cuts a part after every chunk and continues each time with a new
    /// writer, as a worker that restarts after every part would.
    #[test]
    fn a_writer_resumed_after_every_part_writes_the_same_entries() {
        let text: Vec<u8> = (0..200_000u32)
            .flat_map(|n| format!("{{\"n\":{n}}}\n").into_bytes())
            .collect();
        let noise: Vec<u8> = (0..300_000u32)
            .map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let mut archive = Vec::new();
        let mut saved = Vec::new();
        let mut checkpoint = ZipCheckpoint::default();
        let mut writer = ZipStreamWriter::resume(checkpoint.clone(), now());
        writer.start_entry("records.jsonl", EntryCompression::Text, false);
        for chunk in text.chunks(70_001) {
            writer.write(chunk);
            let (part, finished, next) = writer.cut_part();
            archive.extend(part);
            saved.extend(finished);
            checkpoint = next;
            assert_eq!(checkpoint.offset, archive.len() as u64);
            writer = ZipStreamWriter::resume(checkpoint.clone(), now());
        }
        writer.finish_entry();
        writer.start_entry("photo.jpg", EntryCompression::Stored, true);
        for chunk in noise.chunks(65_537) {
            writer.write(chunk);
            let (part, finished, next) = writer.cut_part();
            archive.extend(part);
            saved.extend(finished);
            writer = ZipStreamWriter::resume(next, now());
        }
        writer.finish_entry();
        finish(&mut writer, &mut saved, &mut archive);
        let entries = read_all(archive);
        assert_eq!(entries[0].1, text);
        assert_eq!(entries[1].1, noise);
    }

    #[test]
    fn more_than_65535_entries_use_a_zip64_end_record() {
        let mut writer = ZipStreamWriter::resume(ZipCheckpoint::default(), now());
        let mut saved = Vec::new();
        let mut archive = Vec::new();
        for index in 0..70_000 {
            writer.write_entry(&format!("{index}.txt"), EntryCompression::Text, b"x");
        }
        finish(&mut writer, &mut saved, &mut archive);
        let zip = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
        assert_eq!(zip.len(), 70_000);
    }

    #[test]
    fn central_headers_carry_large_offsets_in_zip64_fields() {
        let mut writer = ZipStreamWriter::resume(ZipCheckpoint::default(), now());
        writer.start_central_directory();
        writer.write_central_header(&FinishedEntry {
            position: 0,
            name: "big".into(),
            crc32: 1,
            compressed_size: 5_000_000_000,
            uncompressed_size: 6_000_000_000,
            header_offset: 7_000_000_000,
            zip64: true,
        });
        let (part, _, _) = writer.cut_part();
        // Sizes and offset are capped and repeated in a 24-byte extra field.
        assert_eq!(&part[20..28], &[0xFF; 8]);
        assert_eq!(&part[42..46], &[0xFF; 4]);
        assert_eq!(u16::from_le_bytes([part[30], part[31]]), 28);
        let extra = &part[46 + 3..];
        assert_eq!(u16::from_le_bytes([extra[0], extra[1]]), ZIP64_EXTRA_TAG);
        assert_eq!(
            u64::from_le_bytes(extra[4..12].try_into().unwrap()),
            6_000_000_000
        );
        assert_eq!(
            u64::from_le_bytes(extra[20..28].try_into().unwrap()),
            7_000_000_000
        );
    }
}
