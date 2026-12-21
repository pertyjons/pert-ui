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
mod tests {
    use super::*;
    use skrifa::raw::TableProvider;
    use std::io::Cursor;

    fn pack_ttc(faces: &[&[u8]]) -> Vec<u8> {
        let header_len = 12 + faces.len() * 4;
        let mut out = Vec::new();
        out.extend_from_slice(b"ttcf");
        out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        out.extend_from_slice(&(faces.len() as u32).to_be_bytes());
        let mut offsets = Vec::with_capacity(faces.len());
        let mut pos = header_len;
        for face in faces {
            offsets.push(pos as u32);
            pos += (face.len() + 3) & !3;
        }
        for off in &offsets {
            out.extend_from_slice(&off.to_be_bytes());
        }
        for (face, &face_off) in faces.iter().zip(&offsets) {
            let start = out.len();
            out.extend_from_slice(face);
            let num_tables = u16::from_be_bytes([face[4], face[5]]) as usize;
            for i in 0..num_tables {
                let rec_off = start + 12 + i * 16 + 8;
                let rel = u32::from_be_bytes(out[rec_off..rec_off + 4].try_into().unwrap());
                out[rec_off..rec_off + 4].copy_from_slice(&(rel + face_off).to_be_bytes());
            }
            out.resize((out.len() + 3) & !3, 0);
        }
        out
    }

    fn append_table(font: &[u8], tag: [u8; 4], payload: &[u8]) -> Vec<u8> {
        let num_tables = u16::from_be_bytes([font[4], font[5]]) as usize;
        let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::with_capacity(num_tables + 1);
        for i in 0..num_tables {
            let p = 12 + i * 16;
            let t = [font[p], font[p + 1], font[p + 2], font[p + 3]];
            let off = u32::from_be_bytes(font[p + 8..p + 12].try_into().unwrap()) as usize;
            let len = u32::from_be_bytes(font[p + 12..p + 16].try_into().unwrap()) as usize;
            tables.push((t, font[off..off + len].to_vec()));
        }
        tables.push((tag, payload.to_vec()));
        tables.sort_by_key(|(t, _)| *t);
        let n = tables.len() as u16;
        let max_pow2 = 1u16 << (15 - n.leading_zeros());
        let sr = max_pow2 * 16;
        let es = max_pow2.trailing_zeros() as u16;
        let rs = n * 16 - sr;
        let mut out = Vec::new();
        out.extend_from_slice(&font[0..4]);
        out.extend_from_slice(&n.to_be_bytes());
        out.extend_from_slice(&sr.to_be_bytes());
        out.extend_from_slice(&es.to_be_bytes());
        out.extend_from_slice(&rs.to_be_bytes());
        let mut offset = (12 + tables.len() * 16) as u32;
        for (t, data) in &tables {
            out.extend_from_slice(t);
            out.extend_from_slice(&sfnt_checksum(data).to_be_bytes());
            out.extend_from_slice(&offset.to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            offset += (data.len() as u32 + 3) & !3;
        }
        for (_, data) in &tables {
            out.extend_from_slice(data);
            out.resize((out.len() + 3) & !3, 0);
        }
        out
    }

    #[test]
    fn extracts_ttc_faces_strips_dsig_and_sets_head_checksum_adjustment() {
        let with_dsig = append_table(pert_ui_noto::SANS, TAG_DSIG, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let ttc = pack_ttc(&[&with_dsig, pert_ui_noto::SANS_MONO]);
        for (index, expected_glyph_char) in [(0u32, 'A'), (1u32, 'M')] {
            let mut cursor = Cursor::new(&ttc);
            let FaceLoad::Loaded(data) =
                load_face_from_reader(&mut cursor, ttc.len() as u64, index, 64 * 1024 * 1024)
                    .unwrap()
            else {
                panic!("expected face {index} to extract cleanly");
            };
            let bytes = data.as_bytes();
            // Whole-font checksum must equal OpenType magic 0xB1B0AFBA, and
            // every individual table record checksum must match its payload
            // (with `head.checkSumAdjustment` zeroed).
            assert_eq!(sfnt_checksum(bytes), CHECKSUM_MAGIC);
            let n = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
            for i in 0..n {
                let p = 12 + i * 16;
                let tag = &bytes[p..p + 4];
                let expected = u32::from_be_bytes(bytes[p + 4..p + 8].try_into().unwrap());
                let off = u32::from_be_bytes(bytes[p + 8..p + 12].try_into().unwrap()) as usize;
                let len = u32::from_be_bytes(bytes[p + 12..p + 16].try_into().unwrap()) as usize;
                let mut payload = bytes[off..off + len].to_vec();
                if tag == b"head" {
                    payload[8..12].fill(0);
                }
                assert_eq!(
                    sfnt_checksum(&payload),
                    expected,
                    "checksum mismatch for {tag:?}"
                );
            }
            let parsed = skrifa::FontRef::from_index(bytes, 0).unwrap();
            assert!(parsed.data_for_tag(skrifa::Tag::new(b"DSIG")).is_none());
            assert!(
                skrifa::MetadataProvider::charmap(&parsed)
                    .map(expected_glyph_char)
                    .is_some()
            );
            // Extracted blob must be accepted by `FontSource::fixed`.
            let valid = pert_ui_runtime::FontSource::fixed(data.clone(), data);
            assert!(valid.is_ok(), "extracted face {index} must pass validation");
        }
    }

    #[test]
    fn rejects_bitmap_color_duplicate_tags_aliased_amplification_and_oversized() {
        // 1. Bitmap-color tables (`sbix`, `CBDT`, `CBLC`) are skipped before reading payload.
        for bad_tag in [TAG_SBIX, TAG_CBDT, TAG_CBLC] {
            let bad = append_table(pert_ui_noto::SANS, bad_tag, &[0u8; 32]);
            let mut cursor = Cursor::new(&bad);
            assert!(matches!(
                load_face_from_reader(&mut cursor, bad.len() as u64, 0, 64 * 1024 * 1024).unwrap(),
                FaceLoad::Skipped
            ));
        }

        // 2. Hostile aliased records pointing at one range whose sum exceeds cap are skipped.
        let mut hostile = Vec::new();
        hostile.extend_from_slice(b"ttcf");
        hostile.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        hostile.extend_from_slice(&1u32.to_be_bytes());
        hostile.extend_from_slice(&16u32.to_be_bytes());
        // SFNT with 3 tables (`glyf`, `head`, `maxp`) all aliasing bytes [64..1064] (1000 each -> 3000 > cap 2000).
        hostile.extend_from_slice(&[0, 1, 0, 0]);
        hostile.extend_from_slice(&3u16.to_be_bytes());
        hostile.extend_from_slice(&32u16.to_be_bytes());
        hostile.extend_from_slice(&1u16.to_be_bytes());
        hostile.extend_from_slice(&16u16.to_be_bytes());
        for tag in [TAG_GLYF, TAG_HEAD, *b"maxp"] {
            hostile.extend_from_slice(&tag);
            hostile.extend_from_slice(&0u32.to_be_bytes());
            hostile.extend_from_slice(&64u32.to_be_bytes());
            hostile.extend_from_slice(&1000u32.to_be_bytes());
        }
        hostile.resize(1100, 0);
        let mut cursor = Cursor::new(&hostile);
        assert!(matches!(
            load_face_from_reader(&mut cursor, hostile.len() as u64, 0, 2000).unwrap(),
            FaceLoad::Skipped
        ));

        // 3. Duplicate tags in a TTC face are rejected.
        let mut dup = hostile.clone();
        dup[16 + 12 + 16..16 + 12 + 20].copy_from_slice(&TAG_GLYF);
        let mut cursor = Cursor::new(&dup);
        assert!(matches!(
            load_face_from_reader(&mut cursor, dup.len() as u64, 0, 64 * 1024).unwrap(),
            FaceLoad::Skipped
        ));

        // 4. FC_INDEX bit-splitting extracts lower 16 bits.
        assert_eq!(split_face_index((3 << 16) | 2), (2, 3));

        // 5. Out-of-range face index, non-zero index on single face, bad TTC
        //    version, truncated EOF and OTTO flavor extraction.
        let ttc = pack_ttc(&[pert_ui_noto::SANS]);
        let mut cursor = Cursor::new(&ttc);
        assert!(matches!(
            load_face_from_reader(&mut cursor, ttc.len() as u64, 1, 64 * 1024 * 1024).unwrap(),
            FaceLoad::Skipped
        ));
        let mut bad_ver = ttc.clone();
        bad_ver[4..8].copy_from_slice(&0x0003_0000u32.to_be_bytes());
        let mut cursor = Cursor::new(&bad_ver);
        assert!(matches!(
            load_face_from_reader(&mut cursor, bad_ver.len() as u64, 0, 64 * 1024 * 1024).unwrap(),
            FaceLoad::Skipped
        ));
        let mut cursor = Cursor::new(pert_ui_noto::SANS);
        assert!(matches!(
            load_face_from_reader(
                &mut cursor,
                pert_ui_noto::SANS.len() as u64,
                1,
                64 * 1024 * 1024
            )
            .unwrap(),
            FaceLoad::Skipped
        ));
        // Truncated reader shorter than declared `file_len` is rejected cleanly.
        let truncated = &pert_ui_noto::SANS[..pert_ui_noto::SANS.len() - 64];
        let mut cursor = Cursor::new(truncated);
        assert!(matches!(
            load_face_from_reader(
                &mut cursor,
                pert_ui_noto::SANS.len() as u64,
                0,
                64 * 1024 * 1024
            )
            .unwrap(),
            FaceLoad::Skipped
        ));
        // OTTO flavor (CFF OpenType) preserves its sfntVersion across TTC extraction.
        let mut otto = vec![0u8; 0];
        let mut head_payload = vec![0u8; 54];
        head_payload[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        let cff_payload = vec![1, 0, 4, 1];
        otto.extend_from_slice(b"OTTO");
        otto.extend_from_slice(&2u16.to_be_bytes());
        otto.extend_from_slice(&32u16.to_be_bytes());
        otto.extend_from_slice(&1u16.to_be_bytes());
        otto.extend_from_slice(&0u16.to_be_bytes());
        let off_cff = 12 + 32u32;
        let off_head = off_cff + 4;
        for (tag, off, len) in [(TAG_CFF, off_cff, 4u32), (TAG_HEAD, off_head, 54u32)] {
            otto.extend_from_slice(&tag);
            otto.extend_from_slice(&0u32.to_be_bytes());
            otto.extend_from_slice(&off.to_be_bytes());
            otto.extend_from_slice(&len.to_be_bytes());
        }
        otto.extend_from_slice(&cff_payload);
        otto.extend_from_slice(&head_payload);
        otto.resize((otto.len() + 3) & !3, 0);
        let otto_ttc = pack_ttc(&[&otto]);
        let mut cursor = Cursor::new(&otto_ttc);
        let FaceLoad::Loaded(extracted) =
            load_face_from_reader(&mut cursor, otto_ttc.len() as u64, 0, 64 * 1024 * 1024).unwrap()
        else {
            panic!("expected OTTO TTC face to extract cleanly");
        };
        assert_eq!(&extracted.as_bytes()[0..4], b"OTTO");
        assert_eq!(sfnt_checksum(extracted.as_bytes()), CHECKSUM_MAGIC);
    }
}
