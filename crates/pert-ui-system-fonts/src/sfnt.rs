//! Seek-based SFNT single-face validator and `.ttc`/`.otc` extractor.
//!
//! Reads only the SFNT/TTC header and table directory before allocating or
//! copying table payloads so non-drawable bitmap-color fonts (`sbix`, `CBDT`,
//! `CBLC`) and oversized faces are rejected without reading full files into
//! memory.

use pert_ui_runtime::FontData;
use std::io::{self, Read, Seek, SeekFrom};

const MAX_NUM_TABLES: u16 = 256;
const MAX_TTC_FONTS: u32 = 4096;
const CHECKSUM_MAGIC: u32 = 0xB1B0_AFBA;

const TAG_GLYF: [u8; 4] = *b"glyf";
const TAG_CFF: [u8; 4] = *b"CFF ";
const TAG_CFF2: [u8; 4] = *b"CFF2";
const TAG_SBIX: [u8; 4] = *b"sbix";
const TAG_CBDT: [u8; 4] = *b"CBDT";
const TAG_CBLC: [u8; 4] = *b"CBLC";
const TAG_DSIG: [u8; 4] = *b"DSIG";
const TAG_HEAD: [u8; 4] = *b"head";

/// Splits a Fontconfig-style face index into `(face_index, named_instance)`.
///
/// Fontconfig encodes variable named instances in the upper 16 bits of
/// `FC_INDEX`; the lower 16 bits select the SFNT face within a `.ttc`/`.otc`.
pub(crate) const fn split_face_index(raw: u32) -> (u32, u16) {
    (raw & 0xFFFF, (raw >> 16) as u16)
}

#[derive(Clone, Copy, Debug)]
struct TableRecord {
    tag: [u8; 4],
    offset: u32,
    length: u32,
}

/// Outcome of reading or extracting one SFNT face.
#[derive(Debug)]
pub(crate) enum FaceLoad {
    /// A valid standalone single-face outline font within `max_face_bytes`.
    Loaded(FontData),
    /// The face is non-drawable (bitmap-only, missing outline tables, corrupt
    /// directory, or exceeds `max_face_bytes`) and should be skipped cleanly.
    Skipped,
}

fn read_exact_array<const N: usize>(reader: &mut impl Read) -> io::Result<Option<[u8; N]>> {
    let mut buf = [0u8; N];
    let mut filled = 0;
    while filled < N {
        let n = reader.read(&mut buf[filled..])?;
        if n == 0 {
            return Ok(None);
        }
        filled += n;
    }
    Ok(Some(buf))
}

fn valid_sfnt_version(version: [u8; 4]) -> bool {
    version == [0, 1, 0, 0] || &version == b"OTTO" || &version == b"true"
}

fn pad4(len: u64) -> Option<u64> {
    len.checked_add(3).map(|v| v & !3)
}

fn sfnt_checksum(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    let (chunks, rem) = bytes.as_chunks::<4>();
    for chunk in chunks {
        sum = sum.wrapping_add(u32::from_be_bytes(*chunk));
    }
    if !rem.is_empty() {
        let mut tail = [0u8; 4];
        tail[..rem.len()].copy_from_slice(rem);
        sum = sum.wrapping_add(u32::from_be_bytes(tail));
    }
    sum
}

/// Inspects a single SFNT directory at `face_offset`, returning `(sfnt_version,
/// retained_records)` when the face is drawable (has `glyf`/`CFF `/`CFF2`,
/// lacks `sbix`/`CBDT`/`CBLC`, has no duplicate tags and stays within
/// `file_len`). `DSIG` is omitted for extracted faces.
fn read_drawable_directory(
    reader: &mut (impl Read + Seek),
    face_offset: u64,
    file_len: u64,
    drop_dsig: bool,
) -> io::Result<Option<([u8; 4], Vec<TableRecord>)>> {
    if face_offset.checked_add(12).is_none_or(|end| end > file_len) {
        return Ok(None);
    }
    reader.seek(SeekFrom::Start(face_offset))?;
    let Some(header) = read_exact_array::<12>(reader)? else {
        return Ok(None);
    };
    let sfnt_version = [header[0], header[1], header[2], header[3]];
    if !valid_sfnt_version(sfnt_version) {
        return Ok(None);
    }
    let num_tables = u16::from_be_bytes([header[4], header[5]]);
    if num_tables == 0 || num_tables > MAX_NUM_TABLES {
        return Ok(None);
    }
    let dir_bytes = u64::from(num_tables) * 16;
    if face_offset
        .checked_add(12)
        .and_then(|v| v.checked_add(dir_bytes))
        .is_none_or(|end| end > file_len)
    {
        return Ok(None);
    }
    let mut raw_dir = vec![0u8; dir_bytes as usize];
    reader.read_exact(&mut raw_dir)?;

    let mut has_outline = false;
    let mut seen_tags: Vec<[u8; 4]> = Vec::with_capacity(usize::from(num_tables));
    let mut records = Vec::with_capacity(usize::from(num_tables));
    for chunk in raw_dir.as_chunks::<16>().0 {
        let tag = [chunk[0], chunk[1], chunk[2], chunk[3]];
        let offset = u32::from_be_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
        let length = u32::from_be_bytes([chunk[12], chunk[13], chunk[14], chunk[15]]);
        if seen_tags.contains(&tag) {
            return Ok(None);
        }
        seen_tags.push(tag);
        if matches!(tag, TAG_SBIX | TAG_CBDT | TAG_CBLC) {
            return Ok(None);
        }
        if matches!(tag, TAG_GLYF | TAG_CFF | TAG_CFF2) && length > 0 {
            has_outline = true;
        }
        if u64::from(offset)
            .checked_add(u64::from(length))
            .is_none_or(|end| end > file_len)
        {
            return Ok(None);
        }
        if drop_dsig && tag == TAG_DSIG {
            continue;
        }
        records.push(TableRecord {
            tag,
            offset,
            length,
        });
    }
    if !has_outline || records.is_empty() {
        return Ok(None);
    }
    records.sort_by_key(|r| r.tag);
    Ok(Some((sfnt_version, records)))
}

/// Loads or extracts one standalone SFNT outline face from `reader` at
/// `face_index` (already masked to 16 bits), enforcing `max_face_bytes` before
/// allocating table payloads.
pub(crate) fn load_face_from_reader(
    reader: &mut (impl Read + Seek),
    file_len: u64,
    face_index: u32,
    max_face_bytes: usize,
) -> io::Result<FaceLoad> {
    if file_len < 12 {
        return Ok(FaceLoad::Skipped);
    }
    reader.seek(SeekFrom::Start(0))?;
    let Some(magic) = read_exact_array::<4>(reader)? else {
        return Ok(FaceLoad::Skipped);
    };

    if magic == *b"ttcf" {
        let Some(ttc_rest) = read_exact_array::<8>(reader)? else {
            return Ok(FaceLoad::Skipped);
        };
        let ttc_version = u32::from_be_bytes([ttc_rest[0], ttc_rest[1], ttc_rest[2], ttc_rest[3]]);
        if ttc_version != 0x0001_0000 && ttc_version != 0x0002_0000 {
            return Ok(FaceLoad::Skipped);
        }
        let num_fonts = u32::from_be_bytes([ttc_rest[4], ttc_rest[5], ttc_rest[6], ttc_rest[7]]);
        if num_fonts == 0 || num_fonts > MAX_TTC_FONTS || face_index >= num_fonts {
            return Ok(FaceLoad::Skipped);
        }
        // Validate that the entire declared TTC offset directory fits in the file.
        let dir_end = 12u64.saturating_add(u64::from(num_fonts).saturating_mul(4));
        if dir_end > file_len {
            return Ok(FaceLoad::Skipped);
        }
        let table_entry_pos = 12u64.saturating_add(u64::from(face_index).saturating_mul(4));
        reader.seek(SeekFrom::Start(table_entry_pos))?;
        let Some(offset_bytes) = read_exact_array::<4>(reader)? else {
            return Ok(FaceLoad::Skipped);
        };
        let face_offset = u64::from(u32::from_be_bytes(offset_bytes));
        let Some((sfnt_version, records)) =
            read_drawable_directory(reader, face_offset, file_len, true)?
        else {
            return Ok(FaceLoad::Skipped);
        };
        return extract_standalone_sfnt(reader, sfnt_version, &records, max_face_bytes);
    }

    if !valid_sfnt_version(magic) || face_index != 0 {
        return Ok(FaceLoad::Skipped);
    }
    if file_len > max_face_bytes as u64 {
        return Ok(FaceLoad::Skipped);
    }
    if read_drawable_directory(reader, 0, file_len, false)?.is_none() {
        return Ok(FaceLoad::Skipped);
    }
    reader.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::with_capacity(file_len as usize);
    let mut limited = reader.take(max_face_bytes as u64 + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() > max_face_bytes || bytes.len() as u64 != file_len {
        return Ok(FaceLoad::Skipped);
    }
    Ok(FaceLoad::Loaded(FontData::from_owned(bytes)))
}

fn extract_standalone_sfnt(
    reader: &mut (impl Read + Seek),
    sfnt_version: [u8; 4],
    records: &[TableRecord],
    max_face_bytes: usize,
) -> io::Result<FaceLoad> {
    let num_tables = u16::try_from(records.len()).map_err(|_| io::ErrorKind::InvalidData)?;
    if num_tables == 0 {
        return Ok(FaceLoad::Skipped);
    }
    if !records.iter().any(|r| r.tag == TAG_HEAD && r.length >= 54) {
        return Ok(FaceLoad::Skipped);
    }
    let header_and_dir = 12u64
        .checked_add(u64::from(num_tables) * 16)
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut total_size = header_and_dir;
    let mut padded_sizes = Vec::with_capacity(records.len());
    for rec in records {
        let Some(padded) = pad4(u64::from(rec.length)) else {
            return Ok(FaceLoad::Skipped);
        };
        let Some(next) = total_size.checked_add(padded) else {
            return Ok(FaceLoad::Skipped);
        };
        if next > max_face_bytes as u64 {
            return Ok(FaceLoad::Skipped);
        }
        let Ok(padded_usize) = usize::try_from(padded) else {
            return Ok(FaceLoad::Skipped);
        };
        padded_sizes.push(padded_usize);
        total_size = next;
    }
    let Ok(total_usize) = usize::try_from(total_size) else {
        return Ok(FaceLoad::Skipped);
    };
    if total_usize > max_face_bytes {
        return Ok(FaceLoad::Skipped);
    }

    let max_pow2 = 1u16 << (15 - num_tables.leading_zeros());
    let search_range = max_pow2 * 16;
    let entry_selector = max_pow2.trailing_zeros() as u16;
    let range_shift = num_tables * 16 - search_range;

    let mut out = vec![0u8; total_usize];
    out[0..4].copy_from_slice(&sfnt_version);
    out[4..6].copy_from_slice(&num_tables.to_be_bytes());
    out[6..8].copy_from_slice(&search_range.to_be_bytes());
    out[8..10].copy_from_slice(&entry_selector.to_be_bytes());
    out[10..12].copy_from_slice(&range_shift.to_be_bytes());

    let mut write_pos = header_and_dir as usize;
    let mut head_offset: Option<usize> = None;
    for (idx, (rec, padded)) in records.iter().zip(padded_sizes).enumerate() {
        let len = rec.length as usize;
        let table_start = write_pos;
        let table_end = table_start + len;
        reader.seek(SeekFrom::Start(u64::from(rec.offset)))?;
        reader.read_exact(&mut out[table_start..table_end])?;
        if rec.tag == TAG_HEAD && len >= 12 {
            out[table_start + 8..table_start + 12].fill(0);
            head_offset = Some(table_start);
        }
        let checksum = sfnt_checksum(&out[table_start..table_start + padded]);
        let dir_pos = 12 + idx * 16;
        out[dir_pos..dir_pos + 4].copy_from_slice(&rec.tag);
        out[dir_pos + 4..dir_pos + 8].copy_from_slice(&checksum.to_be_bytes());
        out[dir_pos + 8..dir_pos + 12].copy_from_slice(&(table_start as u32).to_be_bytes());
        out[dir_pos + 12..dir_pos + 16].copy_from_slice(&rec.length.to_be_bytes());
        write_pos += padded;
    }

    if let Some(head_start) = head_offset {
        let whole = sfnt_checksum(&out);
        let adjustment = CHECKSUM_MAGIC.wrapping_sub(whole);
        out[head_start + 8..head_start + 12].copy_from_slice(&adjustment.to_be_bytes());
    }

    Ok(FaceLoad::Loaded(FontData::from_owned(out)))
}

#[cfg(test)]
mod tests;
