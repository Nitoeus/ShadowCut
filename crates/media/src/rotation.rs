use ffmpeg_sys_next as ff;

/// Tells players where each position of the picture belongs.
type Matrix = [i32; 9];

/// How many quarter turns to the right bring the pictures of a track upright.
/// Phones store them the way their camera is built in, and only note how they
/// were held.
///
/// # Safety
/// `parameters` must be valid.
pub(crate) unsafe fn quarter_turns(parameters: *const ff::AVCodecParameters) -> u8 {
    // SAFETY: the list belongs to the parameters, and its entries know their size.
    unsafe {
        let entry = ff::av_packet_side_data_get(
            (*parameters).coded_side_data,
            (*parameters).nb_coded_side_data,
            ff::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
        );
        match entry.as_ref() {
            Some(entry) if entry.size >= size_of::<Matrix>() => {
                turns_of(entry.data.cast::<Matrix>().read_unaligned())
            }
            _ => 0,
        }
    }
}

/// Only looks at which side comes to the top. Pictures that shall also be
/// mirrored are just turned, and nothing else than quarter turns is in use.
fn turns_of(matrix: Matrix) -> u8 {
    /// These numbers have 16 bits behind the point.
    const HALF: i32 = 1 << 15;
    let [_, x, _, _, y, ..] = matrix.map(|number| (number / HALF).signum());
    match (x, y) {
        (1, 0) => 1,
        (0, -1) => 2,
        (-1, 0) => 3,
        _ => 0,
    }
}

/// Width and height after some quarter turns.
pub(crate) fn turned((width, height): (u32, u32), turns: u8) -> (u32, u32) {
    if turns % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::MediaReader;
    use crate::testing::{Folder, TestVideo};

    /// Turns to the right by an angle, and may exchange left and right then.
    fn matrix(degrees: f64, is_mirrored: bool) -> Matrix {
        let mut matrix = [0; 9];
        // SAFETY: both functions write the nine numbers.
        unsafe {
            ff::av_display_rotation_set(matrix.as_mut_ptr(), degrees);
            ff::av_display_matrix_flip(matrix.as_mut_ptr(), is_mirrored.into(), 0);
        }
        matrix
    }

    #[test]
    fn finds_the_side_that_comes_to_the_top() {
        for turns in 0..4 {
            for is_mirrored in [false, true] {
                let matrix = matrix(f64::from(turns) * 90.0, is_mirrored);
                assert_eq!(turns_of(matrix), turns, "{matrix:?}");
            }
        }
        assert_eq!(turns_of(matrix(45.0, false)), 0);
        assert_eq!(turns_of([i32::MIN; 9]), 0);
    }

    #[test]
    fn copies_stay_upright() {
        let folder = Folder::new("rotation");
        let video = TestVideo::encode(0).turned(1);
        let (phone, copy) = (folder.file("phone.mp4"), folder.file("copy.mp4"));
        video.save_with_ffmpeg(&phone);
        video.save(&copy);
        let (width, height) = video.size();
        for path in [phone, copy] {
            let reader = MediaReader::open(&path).unwrap();
            assert_eq!(reader.format(0).unwrap().turns(), 1);
            assert_eq!(reader.size(0), (height, width));
        }
    }
}
