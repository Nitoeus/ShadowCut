//! Turns a fragmented MP4 file into a regular one, in place.
//!
//! A fragmented file is safe against crashes, but few editors accept it. FFmpeg
//! can convert it as well, but holds about 80 MB per hour in memory for that.
//! This needs less than a tenth, because it only keeps what the final index
//! contains.
//!
//! The media stays where it is. The final index goes to the end of the file,
//! and everything before it becomes one large media box:
//!
//! ```text
//! before: ftyp moov [moof mdat] [moof mdat] ...
//! after:  ftyp mdat........................... moov
//! ```

mod boxes;
mod fragment;
mod movie;
mod track_table;

use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::Path;

use boxes::BoxHeader;
use track_table::TrackTable;

/// An index or a fragment is never nearly as large as this.
const LARGEST_IN_MEMORY: u64 = 1 << 28;

/// Follows a file while it is being written.
pub(crate) struct Mp4Index {
    file: File,
    /// The start of the first box that was not read yet.
    position: u64,
    initial_movie: Option<InitialMovie>,
    tracks: Vec<TrackTable>,
}

/// Describes the tracks, but not their content.
struct InitialMovie {
    position: u64,
    body: Vec<u8>,
}

impl Mp4Index {
    /// Creates an empty file, which someone else then writes to.
    pub fn create(path: &Path) -> Result<Self> {
        Ok(Self {
            file: OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(path)?,
            position: 0,
            initial_movie: None,
            tracks: Vec::new(),
        })
    }

    /// Reads what was written since the last call. Doing this regularly means
    /// that Windows still has it in memory, so the disk is not used.
    pub fn catch_up(&mut self) -> Result<()> {
        let end = self.file.metadata()?.len();
        while let Some(header) = self.next_header(end)? {
            match &header.kind {
                b"moov" => {
                    self.initial_movie = Some(InitialMovie {
                        position: self.position,
                        body: self.read_body(&header)?,
                    });
                }
                b"moof" => {
                    let body = self.read_body(&header)?;
                    fragment::read(&body, self.position, &mut self.tracks)?;
                }
                _ => {}
            }
            self.position += header.size;
        }
        Ok(())
    }

    /// Completes a file that nobody writes to any more. If this fails, the file
    /// is still a playable fragmented one.
    pub fn complete(&mut self) -> Result<()> {
        self.catch_up()?;
        let initial = self
            .initial_movie
            .as_ref()
            .ok_or_else(|| invalid("the video file has no beginning"))?;
        let movie = movie::build(&initial.body, &self.tracks)?;
        self.file.seek(SeekFrom::Start(self.position))?;
        self.file.write_all(&movie)?;
        // A crash must not leave a file whose index is announced but missing.
        self.file.set_len(self.position + movie.len() as u64)?;
        self.file.sync_data()?;
        self.file.seek(SeekFrom::Start(initial.position))?;
        self.file.write_all(&boxes::large_header(
            b"mdat",
            self.position - initial.position,
        ))
    }

    /// Returns `None` if the next box is not completely written yet.
    fn next_header(&mut self, end: u64) -> Result<Option<BoxHeader>> {
        let available = end.saturating_sub(self.position);
        let mut start = [0; BoxHeader::LARGEST];
        let length = available.min(start.len() as u64) as usize;
        self.file.seek(SeekFrom::Start(self.position))?;
        self.file.read_exact(&mut start[..length])?;
        Ok(BoxHeader::read(&start[..length])?.filter(|header| header.size <= available))
    }

    fn read_body(&mut self, header: &BoxHeader) -> Result<Vec<u8>> {
        let length = header.size - header.length;
        if length > LARGEST_IN_MEMORY {
            return Err(invalid("a part of the video file is too large"));
        }
        let mut body = vec![0; length as usize];
        self.file
            .seek(SeekFrom::Start(self.position + header.length))?;
        self.file.read_exact(&mut body)?;
        Ok(body)
    }
}

fn invalid(reason: &str) -> Error {
    Error::new(ErrorKind::InvalidData, reason)
}

#[cfg(test)]
mod tests {
    use super::boxes::{child, children, write_box};
    use super::*;

    /// A fragment with one sample per entry, all of the same track.
    fn fragment(time: u32, sizes: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        write_box(&mut out, b"moof", |out| {
            write_box(out, b"traf", |out| {
                write_box(out, b"tfhd", |out| {
                    // Default duration, relative to this fragment.
                    out.extend(0x02_0008u32.to_be_bytes());
                    out.extend(1u32.to_be_bytes());
                    out.extend(10u32.to_be_bytes());
                });
                write_box(out, b"tfdt", |out| {
                    out.extend(0u32.to_be_bytes());
                    out.extend(time.to_be_bytes());
                });
                write_box(out, b"trun", |out| {
                    // Data offset and sizes.
                    out.extend(0x201u32.to_be_bytes());
                    out.extend((sizes.len() as u32).to_be_bytes());
                    out.extend(100u32.to_be_bytes());
                    for size in sizes {
                        out.extend(size.to_be_bytes());
                    }
                });
            });
        });
        write_box(&mut out, b"mdat", |out| {
            out.extend(vec![7; sizes.iter().sum::<u32>() as usize]);
        });
        out
    }

    fn initial_movie(out: &mut Vec<u8>) {
        let times = |out: &mut Vec<u8>, before_duration: &[u32]| {
            for value in [0, 0, 0].iter().chain(before_duration).chain(&[0]) {
                out.extend(value.to_be_bytes());
            }
        };
        write_box(out, b"moov", |out| {
            write_box(out, b"mvhd", |out| times(out, &[1000]));
            write_box(out, b"trak", |out| {
                write_box(out, b"tkhd", |out| times(out, &[1, 0]));
                write_box(out, b"mdia", |out| {
                    write_box(out, b"mdhd", |out| times(out, &[100]));
                    write_box(out, b"minf", |out| {
                        write_box(out, b"stbl", |out| {
                            write_box(out, b"stsd", |out| out.extend(b"codec"));
                            write_box(out, b"stsz", |out| out.extend([0; 12]));
                        });
                    });
                });
            });
            write_box(out, b"mvex", |out| out.extend([0; 4]));
        });
    }

    fn kinds(bytes: &[u8]) -> Vec<String> {
        children(bytes)
            .map(|part| String::from_utf8(part.unwrap().0.to_vec()).unwrap())
            .collect()
    }

    #[test]
    fn completes_a_file_that_grew_in_steps() {
        let path = std::env::temp_dir().join(format!("shadowcut-index-{}.mp4", std::process::id()));
        let mut start = Vec::new();
        write_box(&mut start, b"ftyp", |out| out.extend(b"isom"));
        initial_movie(&mut start);

        let mut index = Mp4Index::create(&path).unwrap();
        index.catch_up().unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&start).unwrap();
        let (first, second) = (fragment(0, &[5, 6]), fragment(20, &[7]));
        file.write_all(&first).unwrap();
        // Only a part of the second fragment has reached the disk.
        file.write_all(&second[..9]).unwrap();
        index.catch_up().unwrap();
        assert_eq!(index.position, (start.len() + first.len()) as u64);
        file.write_all(&second[9..]).unwrap();
        drop(file);
        index.complete().unwrap();

        let result = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(kinds(&result), ["ftyp", "mdat", "moov"]);
        // The media itself did not move.
        let end = start.len() + first.len();
        assert_eq!(result[end - 11..end], [7; 11]);
    }

    #[test]
    fn delays_a_track_that_starts_late() {
        let mut start = Vec::new();
        initial_movie(&mut start);
        let late = fragment(50, &[5, 6]);
        let mut tracks = Vec::new();
        fragment::read(child(&late, b"moof").unwrap(), 0, &mut tracks).unwrap();
        let movie = movie::build(child(&start, b"moov").unwrap(), &tracks).unwrap();

        let list = [b"moov", b"trak", b"edts", b"elst"]
            .iter()
            .fold(&movie[..], |part, kind| child(part, kind).unwrap());
        // Version, entries, and then length, start and speed of each of them:
        // half a second of nothing and the two samples.
        let expected = [0, 2, 500, u32::MAX, 1 << 16, 200, 0, 1 << 16];
        assert_eq!(list, expected.map(u32::to_be_bytes).concat());
    }
}
