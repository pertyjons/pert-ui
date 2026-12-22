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
            load_face_from_reader(&mut cursor, ttc.len() as u64, index, 64 * 1024 * 1024).unwrap()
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
