//! ZIP files, the usual form for programs on macOS and Windows

use flate2::{Compression, Crc, write::DeflateEncoder};
use std::io::Write as _;

/// `files`: path with `/`, Unix mode, content
pub fn pack(files: &[(String, u32, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (path, mode, bytes) in files {
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::best());
        let packed = packed.write_all(bytes).and_then(|()| packed.finish());
        let packed = packed.map_err(|e| format!("{path}: {e}"))?;
        let mut crc = Crc::new();
        crc.update(bytes);
        let size = |n: usize| u32::try_from(n).map_err(|_| format!("{path} is too large"));
        let start = size(out.len())?;

        // What the entry and the list at the end have in common: version, flags (UTF-8 names),
        // deflate, 1980-01-01 00:00
        let mut common = Vec::new();
        for number in [20u16, 1 << 11, 8, 0, 1 << 5 | 1] {
            common.extend(number.to_le_bytes());
        }
        for number in [crc.sum(), size(packed.len())?, size(bytes.len())?] {
            common.extend(number.to_le_bytes());
        }
        common.extend((path.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());

        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(path.as_bytes());
        out.extend(&packed);

        list.extend(b"PK\x01\x02");
        // Made on Unix: the mode below counts
        list.extend((3u16 << 8 | 20).to_le_bytes());
        list.extend(&common);
        // Comment, disk, internal attributes
        list.extend([0; 6]);
        list.extend(((0o100000 | mode) << 16).to_le_bytes());
        list.extend(start.to_le_bytes());
        list.extend(path.as_bytes());
    }
    let (start, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}
