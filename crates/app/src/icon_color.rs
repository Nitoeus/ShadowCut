//! Finds the color that people connect with an icon.

use slint::Rgb8Pixel;

const HUES: usize = 24;
/// Paler or darker pixels are background, outlines and shadows.
const LEAST_SATURATION: f32 = 0.3;
const LEAST_BRIGHTNESS: f32 = 0.3;
/// A gray icon with a colorful dot has no color of its own.
const LEAST_SHARE: f32 = 0.03;

#[derive(Clone, Copy, Default)]
struct Bin {
    weight: f32,
    sum: [f32; 3],
}

/// Returns `0xRRGGBB`, or `None` for icons without a clear color.
pub fn main_color(pixels: &[Rgb8Pixel]) -> Option<u32> {
    let mut bins = [Bin::default(); HUES];
    let mut colorful = 0;
    for pixel in pixels {
        let rgb = [pixel.r, pixel.g, pixel.b].map(f32::from);
        let most = rgb.into_iter().fold(0.0, f32::max);
        let least = rgb.into_iter().fold(255.0, f32::min);
        let saturation = (most - least) / most.max(1.0);
        if saturation < LEAST_SATURATION || most / 255.0 < LEAST_BRIGHTNESS {
            continue;
        }
        colorful += 1;
        let bin = &mut bins[hue(rgb, most, most - least)];
        let weight = saturation * most / 255.0;
        bin.weight += weight;
        for (sum, value) in bin.sum.iter_mut().zip(rgb) {
            *sum += value * weight;
        }
    }
    if (colorful as f32) < pixels.len() as f32 * LEAST_SHARE {
        return None;
    }
    // Shades of one color may lie on both sides of a border between two bins.
    let around = |index: usize| [HUES - 1, 0, 1].map(|offset| bins[(index + offset) % HUES]);
    let total = |bins: [Bin; 3]| bins.iter().map(|bin| bin.weight).sum::<f32>();
    let best = (0..HUES).max_by(|&a, &b| total(around(a)).total_cmp(&total(around(b))))?;
    let bins = around(best);
    let weight = total(bins);
    let channel = |index: usize| {
        let sum: f32 = bins.iter().map(|bin| bin.sum[index]).sum();
        (sum / weight).round() as u32
    };
    (weight > 0.0).then(|| channel(0) << 16 | channel(1) << 8 | channel(2))
}

/// The place on the color wheel.
fn hue([red, green, blue]: [f32; 3], most: f32, range: f32) -> usize {
    let sixth = if most == red {
        ((green - blue) / range).rem_euclid(6.0)
    } else if most == green {
        (blue - red) / range + 2.0
    } else {
        (red - green) / range + 4.0
    };
    (sixth / 6.0 * HUES as f32) as usize % HUES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(parts: &[(usize, [u8; 3])]) -> Vec<Rgb8Pixel> {
        parts
            .iter()
            .flat_map(|&(count, [r, g, b])| vec![Rgb8Pixel::new(r, g, b); count])
            .collect()
    }

    #[test]
    fn prefers_the_color_over_the_background() {
        let pixels = icon(&[(70, [0, 0, 0]), (20, [255, 255, 255]), (10, [240, 120, 20])]);
        assert_eq!(main_color(&pixels), Some(0xF0_78_14));
    }

    #[test]
    fn takes_the_largest_of_several_colors() {
        let pixels = icon(&[(30, [20, 60, 220]), (10, [220, 30, 30]), (60, [0, 0, 0])]);
        assert_eq!(main_color(&pixels), Some(0x14_3C_DC));
    }

    #[test]
    fn joins_shades_of_red_around_the_start_of_the_wheel() {
        let pixels = icon(&[(6, [230, 20, 30]), (6, [230, 30, 20]), (10, [20, 200, 60])]);
        let color = main_color(&pixels).unwrap();
        assert!(color >> 16 > 200, "{color:06x}");
    }

    #[test]
    fn gray_icons_have_no_color() {
        assert_eq!(main_color(&icon(&[(100, [128, 128, 128])])), None);
        assert_eq!(
            main_color(&icon(&[(99, [40, 40, 40]), (1, [255, 0, 0])])),
            None
        );
        assert_eq!(main_color(&[]), None);
    }
}
