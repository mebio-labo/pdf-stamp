#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::fonts::FontData;

pub(crate) const DIRECTORY: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/fonts");
pub(crate) const POSTSCRIPT_NAME: &str = "PdfStampTestJP-Regular";
pub(crate) const BYTES: &[u8] =
    include_bytes!("../../../tests/fixtures/fonts/PdfStampTestJP-Regular.ttf");

pub(crate) fn instance() -> FontData {
    FontData {
        bytes: Arc::new(BYTES.to_vec()),
        index: 0,
    }
}

pub(crate) fn with_permissions(version: u16, flags: u16) -> Vec<u8> {
    let mut bytes = BYTES.to_vec();
    let os2 = records(BYTES)
        .find(|record| &record[..4] == b"OS/2")
        .unwrap();
    let offset = read_u32(&os2[8..12]);
    bytes[offset..offset + 2].copy_from_slice(&version.to_be_bytes());
    bytes[offset + 8..offset + 10].copy_from_slice(&flags.to_be_bytes());
    bytes
}

pub(crate) fn collection(faces: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"ttcf\0\x01\0\0".to_vec();
    bytes.extend((faces.len() as u32).to_be_bytes());
    bytes.resize(12 + faces.len() * 4, 0);
    for (index, face) in faces.iter().enumerate() {
        let offset = bytes.len();
        bytes[12 + index * 4..16 + index * 4].copy_from_slice(&(offset as u32).to_be_bytes());
        bytes.extend(face);
        for (record_index, record) in records(face).enumerate() {
            let offset_field = offset + 12 + record_index * 16 + 8;
            let table_offset = offset + read_u32(&record[8..12]);
            bytes[offset_field..offset_field + 4]
                .copy_from_slice(&(table_offset as u32).to_be_bytes());
        }
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    }
    bytes
}

pub(crate) fn with_tables(remove: &[[u8; 4]], extra: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let mut tables = BTreeMap::new();
    for record in records(BYTES) {
        let tag: [u8; 4] = record[..4].try_into().unwrap();
        if !remove.contains(&tag) {
            let start = read_u32(&record[8..12]);
            let end = start + read_u32(&record[12..16]);
            tables.insert(tag, &BYTES[start..end]);
        }
    }
    tables.extend(extra.iter().copied());
    let mut bytes = BYTES[..12].to_vec();
    bytes[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
    bytes.resize(12 + tables.len() * 16, 0);
    // The parsers under test do not require checksums for these in-memory fixtures.
    for (index, (tag, table)) in tables.into_iter().enumerate() {
        let record = 12 + index * 16;
        let offset = bytes.len() as u32;
        bytes[record..record + 4].copy_from_slice(&tag);
        bytes[record + 8..record + 12].copy_from_slice(&offset.to_be_bytes());
        bytes[record + 12..record + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
        bytes.extend(table);
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    }
    bytes
}

fn records(bytes: &[u8]) -> impl Iterator<Item = &[u8; 16]> {
    let count = u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
    bytes[12..12 + count * 16].as_chunks::<16>().0.iter()
}

fn read_u32(bytes: &[u8]) -> usize {
    u32::from_be_bytes(bytes.try_into().unwrap()) as usize
}
