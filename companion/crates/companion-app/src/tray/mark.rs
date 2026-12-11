//! The companion mark as pixels, for the icon in the notification area. Its shapes are those of `ui/logo.rs`.

/// The view box of the logo: x, y, width, height.
const VIEW: [f32; 4] = [222., 216., 580., 586.];
/// The four round corners of the body: start, two control points, end. Straight sides join them.
const CORNERS: [[[f32; 2]; 4]; 4] = [
    [[560., 227.], [718., 227.], [790., 295.], [790., 453.]],
    [[790., 564.], [790., 721.], [721., 790.], [560., 790.]],
    [[464., 790.], [305., 790.], [234., 721.], [234., 564.]],
    [[234., 453.], [234., 295.], [305., 227.], [464., 227.]],
];
/// Centre, radii, all turned 5 degrees to the left.
const EYES: [[f32; 4]; 2] = [[455.5, 474.5, 46., 72.], [642.5, 436.5, 46., 72.]];
/// Samples per pixel along each side.
const SAMPLES: usize = 4;

/// `size` by `size` pixels, top row first, as blue, green, red and alpha with the colour times its alpha.
pub fn pixels(size: usize, body: [u8; 3]) -> Vec<u8> {
    let outline = outline();
    let mut out = Vec::with_capacity(size * size * 4);
    for row in 0..size {
        for column in 0..size {
            let (mut inside, mut eye) = (0, 0);
            for sample in 0..SAMPLES * SAMPLES {
                let u = (column as f32 + (sample % SAMPLES) as f32 / SAMPLES as f32 + 0.125) / size as f32;
                let v = (row as f32 + (sample / SAMPLES) as f32 / SAMPLES as f32 + 0.125) / size as f32;
                let (x, y) = (VIEW[0] + u * VIEW[2], VIEW[1] + v * VIEW[3]);
                if contains(&outline, x, y) {
                    inside += 1;
                    eye += usize::from(EYES.iter().any(|eye| in_eye(eye, x, y)));
                }
            }
            let all = (SAMPLES * SAMPLES) as f32;
            let alpha = inside as f32 / all;
            let white = eye as f32 / all;
            let channel = |color: u8| (color as f32 * (alpha - white) + 255. * white).round() as u8;
            out.extend([channel(body[2]), channel(body[1]), channel(body[0]), (alpha * 255.).round() as u8]);
        }
    }
    out
}

/// The outline as points, closed, the lines between them straight.
fn outline() -> Vec<[f32; 2]> {
    let mut points: Vec<_> =
        CORNERS.iter().flat_map(|corner| (0..=16).map(|step| bezier(*corner, step as f32 / 16.))).collect();
    points.push(points[0]);
    points
}

fn bezier([a, b, c, d]: [[f32; 2]; 4], t: f32) -> [f32; 2] {
    let s = 1. - t;
    let at = |i: usize| s * s * s * a[i] + 3. * s * s * t * b[i] + 3. * s * t * t * c[i] + t * t * t * d[i];
    [at(0), at(1)]
}

/// Even and odd crossings of a line to the right.
fn contains(points: &[[f32; 2]], x: f32, y: f32) -> bool {
    let mut inside = false;
    for pair in points.windows(2) {
        let ([x1, y1], [x2, y2]) = (pair[0], pair[1]);
        if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
            inside = !inside;
        }
    }
    inside
}

fn in_eye([cx, cy, rx, ry]: &[f32; 4], x: f32, y: f32) -> bool {
    let (sin, cos) = 5f32.to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    let (along, across) = (dx * cos + dy * sin, -dx * sin + dy * cos);
    (along / rx).powi(2) + (across / ry).powi(2) <= 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: [u8; 3] = [0x1f, 0x3f, 0xe0];

    fn at(pixels: &[u8], size: usize, x: f32, y: f32) -> [u8; 4] {
        let column = ((x - VIEW[0]) / VIEW[2] * size as f32) as usize;
        let row = ((y - VIEW[1]) / VIEW[3] * size as f32) as usize;
        let start = (row * size + column) * 4;
        pixels[start..start + 4].try_into().unwrap()
    }

    #[test]
    fn the_body_is_the_colour_with_white_eyes_and_clear_corners() {
        let size = 64;
        let pixels = pixels(size, BLUE);
        assert_eq!(pixels.len(), size * size * 4);
        assert_eq!(at(&pixels, size, 560., 650.), [0xe0, 0x3f, 0x1f, 255], "the body");
        assert_eq!(at(&pixels, size, 455.5, 474.5), [255; 4], "an eye");
        assert_eq!(at(&pixels, size, 642.5, 436.5), [255; 4], "the other eye");
        assert_eq!(at(&pixels, size, 226., 220.), [0; 4], "a corner");
        assert_eq!(at(&pixels, size, 240., 235.)[3], 0, "the round corner of the body");
    }

    #[test]
    fn a_small_icon_still_has_its_shape() {
        let pixels = pixels(16, BLUE);
        let alpha = |index: usize| pixels[index * 4 + 3];
        assert_eq!(alpha(0), 0);
        assert_eq!(alpha(8 * 16 + 8), 255);
        assert!((0..256).any(|index| pixels[index * 4..index * 4 + 3] == [255, 255, 255]), "eyes");
    }
}
