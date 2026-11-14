//! A zip writer that stores files without compressing them, and a reader for what it writes. It exists so
//! the developer export (A78 R6) needs no compression crate; log text is small enough to store as is.

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const DOS_DATE: u16 = (46 << 9) | (1 << 5) | 1; // 2026-01-01, so the archive is the same bytes every time
const UTF8_NAMES: u16 = 1 << 11;

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn u16le(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Zips the files, in order. Each file and the whole archive must stay under 4 GiB (the export is capped far below).
pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        u32le(&mut out, LOCAL);
        u16le(&mut out, 20);
        u16le(&mut out, UTF8_NAMES);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, DOS_DATE);
        u32le(&mut out, crc);
        u32le(&mut out, size);
        u32le(&mut out, size);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        u32le(&mut central, CENTRAL);
        u16le(&mut central, 20);
        u16le(&mut central, 20);
        u16le(&mut central, UTF8_NAMES);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, DOS_DATE);
        u32le(&mut central, crc);
        u32le(&mut central, size);
        u32le(&mut central, size);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, 0);
        u32le(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, END);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, files.len() as u16);
    u16le(&mut out, files.len() as u16);
    u32le(&mut out, central.len() as u32);
    u32le(&mut out, start);
    u16le(&mut out, 0);
    out
}

fn at16(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn at32(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// Reads an archive made by `zip`: stored entries only, checksums verified.
pub fn unzip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files = vec![];
    let mut i = 0;
    while at32(bytes, i) == Some(LOCAL as usize) {
        let method = at16(bytes, i + 8).ok_or("cut short")?;
        let crc = at32(bytes, i + 14).ok_or("cut short")?;
        let size = at32(bytes, i + 22).ok_or("cut short")?;
        let name_len = at16(bytes, i + 26).ok_or("cut short")?;
        let extra_len = at16(bytes, i + 28).ok_or("cut short")?;
        if method != 0 {
            return Err("compressed entries are not supported".into());
        }
        let name_at = i + 30;
        let data_at = name_at + name_len + extra_len;
        let name = String::from_utf8(bytes.get(name_at..name_at + name_len).ok_or("cut short")?.to_vec()).map_err(|e| e.to_string())?;
        let data = bytes.get(data_at..data_at + size).ok_or("cut short")?.to_vec();
        if crc32(&data) as usize != crc {
            return Err(format!("{name}: checksum does not match"));
        }
        files.push((name, data));
        i = data_at + size;
    }
    if at32(bytes, i) != Some(CENTRAL as usize) && at32(bytes, i) != Some(END as usize) {
        return Err("not a zip written by Moth".into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_matches_the_standard_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn files_survive_a_round_trip_in_order_with_their_names() {
        let files = vec![("report.json".to_string(), b"{\"a\":1}".to_vec()), ("logs/moth.log".to_string(), "line é\n".as_bytes().to_vec()), ("empty".to_string(), vec![])];
        assert_eq!(unzip(&zip(&files)).unwrap(), files);
    }

    #[test]
    fn a_damaged_archive_is_refused() {
        let mut bytes = zip(&[("a".to_string(), b"hello".to_vec())]);
        let at = bytes.iter().position(|b| *b == b'h').unwrap();
        bytes[at] = b'j';
        assert!(unzip(&bytes).unwrap_err().contains("checksum"));
        assert!(unzip(b"nope").is_err());
    }

    #[test]
    fn an_archive_has_the_end_record_the_standard_tools_look_for() {
        let bytes = zip(&[("a".to_string(), b"x".to_vec())]);
        assert_eq!(&bytes[bytes.len() - 22..bytes.len() - 18], &END.to_le_bytes());
    }
}
