use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result};
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

/// Windows deletes the file as soon as ShadowCut closes it or crashes.
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;

/// Where the newest part of the recording is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayStorage {
    /// A temporary file in this folder.
    Disk(PathBuf),
    Memory,
}

/// A fixed amount of storage in which new data replaces the oldest.
///
/// Offsets keep growing, so an offset also tells whether its data still exists.
pub(crate) struct Ring {
    storage: Storage,
    capacity: u64,
    written: AtomicU64,
}

enum Storage {
    Disk(File),
    Memory(RwLock<Vec<u8>>),
}

impl Ring {
    pub fn new(storage: &ReplayStorage, capacity: u64) -> Result<Self> {
        let storage = match storage {
            ReplayStorage::Disk(folder) => Storage::Disk(temporary_file(folder, capacity)?),
            ReplayStorage::Memory => {
                let size = usize::try_from(capacity).map_err(Error::other)?;
                Storage::Memory(RwLock::new(vec![0; size]))
            }
        };
        Ok(Self {
            storage,
            capacity,
            written: AtomicU64::new(0),
        })
    }

    /// Offset of the oldest data that still exists.
    pub fn oldest(&self) -> u64 {
        self.written
            .load(Ordering::Acquire)
            .saturating_sub(self.capacity)
    }

    /// Stores data and returns its offset. Only one thread may append.
    pub fn append(&self, data: &[u8]) -> Result<u64> {
        if data.len() as u64 > self.capacity {
            return Err(Error::from(ErrorKind::StorageFull));
        }
        let offset = self.written.load(Ordering::Relaxed);
        // Announced first, so readers notice that old data is going away.
        self.written
            .store(offset + data.len() as u64, Ordering::Release);
        let (first, second) = data.split_at(self.contiguous(offset, data.len()));
        self.storage.write(offset % self.capacity, first)?;
        self.storage.write(0, second)?;
        Ok(offset)
    }

    /// Fills `buffer` from `offset`. Fails if the data was replaced meanwhile.
    pub fn read(&self, offset: u64, buffer: &mut [u8]) -> Result<()> {
        let split = self.contiguous(offset, buffer.len());
        let (first, second) = buffer.split_at_mut(split);
        self.storage.read(offset % self.capacity, first)?;
        self.storage.read(0, second)?;
        if offset < self.oldest() {
            return Err(Error::new(
                ErrorKind::StaleNetworkFileHandle,
                "the replay was overwritten while it was being saved",
            ));
        }
        Ok(())
    }

    /// How much of `length` fits before the storage starts over.
    fn contiguous(&self, offset: u64, length: usize) -> usize {
        let rest = self.capacity - offset % self.capacity;
        usize::try_from(rest).map_or(length, |rest| rest.min(length))
    }
}

impl Storage {
    fn write(&self, position: u64, mut data: &[u8]) -> Result<()> {
        match self {
            Self::Disk(file) => {
                let mut position = position;
                while !data.is_empty() {
                    let count = file.seek_write(data, position)?;
                    if count == 0 {
                        return Err(Error::from(ErrorKind::WriteZero));
                    }
                    data = &data[count..];
                    position += count as u64;
                }
            }
            Self::Memory(memory) => {
                let start = position as usize;
                memory.write().unwrap_or_else(PoisonError::into_inner)[start..start + data.len()]
                    .copy_from_slice(data);
            }
        }
        Ok(())
    }

    fn read(&self, position: u64, mut buffer: &mut [u8]) -> Result<()> {
        match self {
            Self::Disk(file) => {
                let mut position = position;
                while !buffer.is_empty() {
                    let count = file.seek_read(buffer, position)?;
                    if count == 0 {
                        return Err(Error::from(ErrorKind::UnexpectedEof));
                    }
                    buffer = &mut buffer[count..];
                    position += count as u64;
                }
            }
            Self::Memory(memory) => {
                let start = position as usize;
                let memory = memory.read().unwrap_or_else(PoisonError::into_inner);
                buffer.copy_from_slice(&memory[start..start + buffer.len()]);
            }
        }
        Ok(())
    }
}

/// Reserves the space at once, so a full disk is noticed when replay is turned on.
fn temporary_file(folder: &PathBuf, size: u64) -> Result<File> {
    std::fs::create_dir_all(folder)?;
    let name = format!("replay-{}.tmp", std::process::id());
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(folder.join(name))?;
    file.set_len(size)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(storage: &ReplayStorage) {
        let ring = Ring::new(storage, 10).unwrap();
        let mut buffer = [0; 4];

        let first = ring.append(b"abcd").unwrap();
        let second = ring.append(b"efgh").unwrap();
        ring.read(first, &mut buffer).unwrap();
        assert_eq!(&buffer, b"abcd");

        // This one wraps around and replaces the first.
        let third = ring.append(b"ijkl").unwrap();
        ring.read(third, &mut buffer).unwrap();
        assert_eq!(&buffer, b"ijkl");
        ring.read(second, &mut buffer).unwrap();
        assert_eq!(&buffer, b"efgh");
        assert!(ring.read(first, &mut buffer).is_err());
        assert!(ring.append(&[0; 11]).is_err());
    }

    #[test]
    fn replaces_the_oldest_data_in_memory() {
        check(&ReplayStorage::Memory);
    }

    #[test]
    fn replaces_the_oldest_data_on_disk_and_leaves_no_file() {
        let folder = std::env::temp_dir().join(format!("shadowcut-ring-{}", std::process::id()));
        check(&ReplayStorage::Disk(folder.clone()));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir(folder).unwrap();
    }
}
