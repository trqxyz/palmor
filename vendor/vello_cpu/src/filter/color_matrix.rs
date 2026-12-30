// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `feColorMatrix` filter primitive implementation.

use vello_common::peniko::color::PremulRgba8;
use vello_common::pixmap::Pixmap;

/// Apply a color matrix, whose rows are the output channels, to unpremultiplied sRGB colors.
pub(crate) fn apply(pixmap: &mut Pixmap, matrix: &[f32; 20]) {
    // What transparent pixels turn into. Most matrices leave them transparent.
    let empty = transform([0.; 4], matrix);
    // Neighboring pixels often have the same color
    let mut last = (PremulRgba8::from_u32(0), empty);
    for pixel in pixmap.data_mut() {
        if *pixel != last.0 {
            last = (*pixel, transform_premultiplied(*pixel, matrix));
        }
        *pixel = last.1;
    }
}

fn transform_premultiplied(pixel: PremulRgba8, matrix: &[f32; 20]) -> PremulRgba8 {
    if pixel.a == 0 {
        return transform([0.; 4], matrix);
    }
    let alpha = f32::from(pixel.a);
    let color = [pixel.r, pixel.g, pixel.b].map(|channel| f32::from(channel) / alpha);
    transform([color[0], color[1], color[2], alpha / 255.], matrix)
}

fn transform(color: [f32; 4], matrix: &[f32; 20]) -> PremulRgba8 {
    let channel = |row: usize| {
        let m = &matrix[row * 5..row * 5 + 5];
        let sum = color[0] * m[0] + color[1] * m[1] + color[2] * m[2] + color[3] * m[3] + m[4];
        sum.clamp(0., 1.)
    };
    let alpha = channel(3);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is between 0 and 255"
    )]
    let to_u8 = |value: f32| (value * 255. + 0.5) as u8;
    PremulRgba8 {
        r: to_u8(channel(0) * alpha),
        g: to_u8(channel(1) * alpha),
        b: to_u8(channel(2) * alpha),
        a: to_u8(alpha),
    }
}

#[cfg(test)]
mod tests {
    use super::apply;
    use vello_common::peniko::color::PremulRgba8;
    use vello_common::pixmap::Pixmap;

    const INVERT: [f32; 20] = [
        -1., 0., 0., 0., 1., 0., -1., 0., 0., 1., 0., 0., -1., 0., 1., 0., 0., 0., 1., 0.,
    ];

    #[test]
    fn colors_are_unpremultiplied() {
        let mut pixmap = Pixmap::new(3, 1);
        let rgba = |r, g, b, a| PremulRgba8 { r, g, b, a };
        pixmap.set_pixel(0, 0, rgba(255, 0, 0, 255));
        pixmap.set_pixel(1, 0, rgba(128, 0, 0, 128));
        apply(&mut pixmap, &INVERT);
        assert_eq!(pixmap.sample(0, 0), rgba(0, 255, 255, 255));
        assert_eq!(pixmap.sample(1, 0), rgba(0, 128, 128, 128));
        assert_eq!(pixmap.sample(2, 0), rgba(0, 0, 0, 0));
    }
}
