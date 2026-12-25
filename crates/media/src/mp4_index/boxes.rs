use std::io::Result;

use super::invalid;

/// Name and size of a box, which MP4 files consist of.
#[derive(Debug, PartialEq, Eq)]
pub struct BoxHeader {
    pub kind: [u8; 4],
    /// Size of the whole box.
    pub size: u64,
    /// Size of this header alone.
    pub length: u64,
}

impl BoxHeader {
    const SMALLEST: usize = 8;
    pub const LARGEST: usize = 16;

    /// Returns `None` if there are not enough bytes yet.
    pub fn read(bytes: &[u8]) -> Result<Option<Self>> {
        if bytes.len() < Self::SMALLEST {
            return Ok(None);
        }
        let mut fields = Fields(bytes);
        let size = u64::from(fields.u32()?);
        let kind = fields.u32()?.to_be_bytes();
        let (size, length) = match size {
            // The real size follows because it does not fit into 32 bits.
            1 if bytes.len() < Self::LARGEST => return Ok(None),
            1 => (fields.u64()?, Self::LARGEST as u64),
            _ => (size, Self::SMALLEST as u64),
        };
        if size < length {
            return Err(invalid("a part of the video file has no valid size"));
        }
        Ok(Some(Self { kind, size, length }))
    }
}

/// Splits the body of a box into the boxes inside.
pub fn children(mut bytes: &[u8]) -> impl Iterator<Item = Result<([u8; 4], &[u8])>> {
    std::iter::from_fn(move || {
        if bytes.is_empty() {
            return None;
        }
        let part = (|| {
            let header = BoxHeader::read(bytes)?
                .filter(|header| header.size <= bytes.len() as u64)
                .ok_or_else(|| invalid("a part of the video file is cut off"))?;
            let (part, rest) = bytes.split_at(header.size as usize);
            bytes = rest;
            Ok((header.kind, &part[header.length as usize..]))
        })();
        if part.is_err() {
            bytes = &[];
        }
        Some(part)
    })
}

/// Finds the first box of a kind inside the body of another one.
pub fn child<'a>(bytes: &'a [u8], kind: &[u8; 4]) -> Result<&'a [u8]> {
    for part in children(bytes) {
        let (found, body) = part?;
        if &found == kind {
            return Ok(body);
        }
    }
    Err(invalid("a part of the video file is missing"))
}

/// Writes a box and fills in its size once `body` is done.
pub fn write_box(out: &mut Vec<u8>, kind: &[u8; 4], body: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend([0; 4]);
    out.extend(kind);
    body(out);
    let size = u32::try_from(out.len() - start).expect("an index stays far below 4 GB");
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

/// A header for boxes of any size.
pub fn large_header(kind: &[u8; 4], size: u64) -> [u8; BoxHeader::LARGEST] {
    let mut header = [0; BoxHeader::LARGEST];
    header[..4].copy_from_slice(&1u32.to_be_bytes());
    header[4..8].copy_from_slice(kind);
    header[8..].copy_from_slice(&size.to_be_bytes());
    header
}

/// Reads numbers one after another.
pub struct Fields<'a>(pub &'a [u8]);

impl Fields<'_> {
    pub fn u32(&mut self) -> Result<u32> {
        self.take().map(u32::from_be_bytes)
    }

    pub fn u64(&mut self) -> Result<u64> {
        self.take().map(u64::from_be_bytes)
    }

    /// Reads a number whose size depends on the version of the box.
    pub fn versioned(&mut self, version: u8) -> Result<u64> {
        match version {
            0 => self.u32().map(u64::from),
            _ => self.u64(),
        }
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (value, rest) = self
            .0
            .split_first_chunk()
            .ok_or_else(|| invalid("a part of the video file is cut off"))?;
        self.0 = rest;
        Ok(*value)
    }
}

/// Splits the first field of many boxes into version and flags.
pub fn version_and_flags(value: u32) -> (u8, u32) {
    ((value >> 24) as u8, value & 0xFF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_kinds_of_headers() {
        let small = BoxHeader::read(&[0, 0, 0, 9, b'f', b'r', b'e', b'e', 1]).unwrap();
        assert_eq!(small.unwrap().size, 9);
        let large = BoxHeader::read(&large_header(b"mdat", 1 << 40)).unwrap();
        assert_eq!((large.unwrap().size, 16), (1 << 40, 16));
        assert_eq!(BoxHeader::read(&[0, 0, 0, 9]).unwrap(), None);
        assert!(BoxHeader::read(&[0, 0, 0, 3, b'f', b'r', b'e', b'e']).is_err());
    }

    #[test]
    fn reports_boxes_that_are_cut_off() {
        let mut out = Vec::new();
        write_box(&mut out, b"free", |out| out.extend([1, 2, 3]));
        assert_eq!(child(&out, b"free").unwrap(), [1, 2, 3]);
        out.pop();
        assert!(child(&out, b"free").is_err());
    }
}
