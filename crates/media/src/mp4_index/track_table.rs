use super::boxes::write_box;

/// One encoded picture or piece of sound inside the file.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// When it is decoded, in ticks of the track.
    pub time: u64,
    pub duration: u32,
    pub size: u32,
    pub is_keyframe: bool,
}

/// Where the samples of a track are, as compact as the final index.
pub struct TrackTable {
    pub id: u32,
    /// When the track starts, in its own ticks.
    pub start: u64,
    /// Samples in a row with the same duration, as count and duration.
    durations: Vec<(u32, u32)>,
    sizes: Vec<u32>,
    chunks: Vec<Chunk>,
    /// Numbers of the keyframes, or `None` while every sample is one.
    keyframes: Option<Vec<u32>>,
    /// Its duration is only certain once the next sample is known.
    last: Option<Sample>,
}

/// Samples that lie next to each other.
struct Chunk {
    position: u64,
    samples: u32,
}

impl TrackTable {
    pub fn new(id: u32, start: u64) -> Self {
        Self {
            id,
            start,
            durations: Vec::new(),
            sizes: Vec::new(),
            chunks: Vec::new(),
            keyframes: None,
            last: None,
        }
    }

    /// The following samples start at `position` in the file.
    pub fn start_chunk(&mut self, position: u64) {
        self.chunks.push(Chunk {
            position,
            samples: 0,
        });
    }

    pub fn push(&mut self, sample: Sample) {
        if let Some(last) = self.last.replace(sample) {
            // A picture stays visible until the next one, even after a gap.
            let duration = sample.time.saturating_sub(last.time);
            self.add_duration(u32::try_from(duration).unwrap_or(u32::MAX));
        }
        if self.keyframes.is_none() && !sample.is_keyframe {
            self.keyframes = Some((1..=self.sizes.len() as u32).collect());
        }
        self.sizes.push(sample.size);
        if sample.is_keyframe
            && let Some(keyframes) = &mut self.keyframes
        {
            keyframes.push(self.sizes.len() as u32);
        }
        if let Some(chunk) = self.chunks.last_mut() {
            chunk.samples += 1;
        }
    }

    /// The length of the track in its own ticks, without the time before it.
    pub fn length(&self) -> u64 {
        self.last.map_or(0, |last| {
            last.time.saturating_sub(self.start) + u64::from(last.duration)
        })
    }

    /// Writes the boxes that tell players where each sample is.
    pub fn write(&self, out: &mut Vec<u8>) {
        let mut durations = self.durations.clone();
        if let Some(last) = self.last {
            add_run(&mut durations, last.duration);
        }
        write_list(out, b"stts", durations.len(), |out| {
            for (count, duration) in durations {
                out.extend(count.to_be_bytes());
                out.extend(duration.to_be_bytes());
            }
        });
        if let Some(keyframes) = &self.keyframes {
            write_list(out, b"stss", keyframes.len(), |out| {
                out.extend(keyframes.iter().flat_map(|number| number.to_be_bytes()));
            });
        }
        let runs = self.chunk_runs();
        write_list(out, b"stsc", runs.len(), |out| {
            for (first_chunk, samples) in runs {
                const DESCRIPTION: u32 = 1;
                for value in [first_chunk, samples, DESCRIPTION] {
                    out.extend(value.to_be_bytes());
                }
            }
        });
        write_box(out, b"stsz", |out| {
            const VERSION: u32 = 0;
            const DIFFERENT_SIZES: u32 = 0;
            for value in [VERSION, DIFFERENT_SIZES, self.sizes.len() as u32] {
                out.extend(value.to_be_bytes());
            }
            out.extend(self.sizes.iter().flat_map(|size| size.to_be_bytes()));
        });
        write_list(out, b"co64", self.chunks.len(), |out| {
            out.extend(
                self.chunks
                    .iter()
                    .flat_map(|chunk| chunk.position.to_be_bytes()),
            );
        });
    }

    fn add_duration(&mut self, duration: u32) {
        add_run(&mut self.durations, duration);
    }

    /// Lists the first of each group of chunks with the same number of samples.
    fn chunk_runs(&self) -> Vec<(u32, u32)> {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for (number, chunk) in (1..).zip(&self.chunks) {
            if runs.last().is_none_or(|run| run.1 != chunk.samples) {
                runs.push((number, chunk.samples));
            }
        }
        runs
    }
}

fn add_run(runs: &mut Vec<(u32, u32)>, duration: u32) {
    match runs.last_mut() {
        Some((count, last)) if *last == duration => *count += 1,
        _ => runs.push((1, duration)),
    }
}

/// Writes a box that starts with its version and the number of entries.
fn write_list(out: &mut Vec<u8>, kind: &[u8; 4], entries: usize, body: impl FnOnce(&mut Vec<u8>)) {
    write_box(out, kind, |out| {
        out.extend(0u32.to_be_bytes());
        out.extend((entries as u32).to_be_bytes());
        body(out);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(time: u64, is_keyframe: bool) -> Sample {
        Sample {
            time,
            duration: 10,
            size: 5,
            is_keyframe,
        }
    }

    #[test]
    fn stretches_pictures_over_gaps() {
        let mut table = TrackTable::new(1, 0);
        for time in [0, 10, 20, 50] {
            table.push(sample(time, true));
        }
        assert_eq!(table.durations, [(2, 10), (1, 30)]);
        assert_eq!(table.length(), 60);
    }

    #[test]
    fn remembers_keyframes_only_if_there_are_others() {
        let mut table = TrackTable::new(1, 0);
        table.push(sample(0, true));
        table.push(sample(10, true));
        assert_eq!(table.keyframes, None);
        table.push(sample(20, false));
        table.push(sample(30, true));
        assert_eq!(table.keyframes, Some(vec![1, 2, 4]));
    }

    #[test]
    fn groups_chunks_of_the_same_size() {
        let mut table = TrackTable::new(1, 0);
        for samples in [2, 2, 1, 2] {
            table.start_chunk(0);
            for _ in 0..samples {
                table.push(sample(0, true));
            }
        }
        assert_eq!(table.chunk_runs(), [(1, 2), (3, 1), (4, 2)]);
    }
}
