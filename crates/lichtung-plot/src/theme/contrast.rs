//! Finite-domain sRGB contrast operands. Each table entry is the binary64
//! result for one `u8` channel; only composited encoded channels need runtime decoding.

use std::cell::OnceCell;

use crate::theme::{Color, OpaqueColor};
use crate::Error;

use super::{color_spaces::srgb_decode, resolved::TextTheme, ContrastTextRoles};

// Generated from the specified binary64 preprocessing order and independently
// compared at 120, 240 and 480 decimal digits of precision. The complete
// ordered big-endian binary64 byte stream has SHA-256
// 74731e067f75a8f96dfc099a4353f64cd42ef1fccc2e372f509c6c53c55d0cbb.
#[expect(
    clippy::unreadable_literal,
    reason = "generated 64-bit reference bit patterns are kept verbatim for audit"
)]
const SRGB_LINEAR_BITS: [u64; 256] = [
    0x0000000000000000,
    0x3f33e45677c176f7,
    0x3f43e45677c176f7,
    0x3f4dd681b3a23272,
    0x3f53e45677c176f7,
    0x3f58dd6c15b1d4b4,
    0x3f5dd681b3a23272,
    0x3f6167cba8c94818,
    0x3f63e45677c176f7,
    0x3f6660e146b9a5d5,
    0x3f68dd6c15b1d4b4,
    0x3f6b6a31b5259c99,
    0x3f6e1e31d70c99dd,
    0x3f707c38bf8583a9,
    0x3f71fcc2beed6421,
    0x3f7390ffaf95e279,
    0x3f753936cc7bc928,
    0x3f76f5addb50c915,
    0x3f78c6a94031b561,
    0x3f7aac6c0fb97351,
    0x3f7ca7381f9f602b,
    0x3f7eb74e160978d0,
    0x3f806e76bbda92b8,
    0x3f818c2a5a8a8044,
    0x3f82b4e09b3f0ae3,
    0x3f83e8b7b3bde965,
    0x3f8527cd60af8b85,
    0x3f86723eea8d3709,
    0x3f87c8292a3db6b3,
    0x3f8929a88d67b521,
    0x3f8a96d91a8016bd,
    0x3f8c0fd67499fab6,
    0x3f8d94bbdefd740e,
    0x3f8f25a44089883f,
    0x3f9061551372c694,
    0x3f9135f3e4c2cce2,
    0x3f9210bb8642b172,
    0x3f92f1b8c1ae46bd,
    0x3f93d8f839b79c0b,
    0x3f94c6866b3e9fa4,
    0x3f95ba6fae794313,
    0x3f96b4c0380d2dee,
    0x3f97b5841a1bf3ac,
    0x3f98bcc74542addb,
    0x3f99ca95898dc8b5,
    0x3f9adefa9761c020,
    0x3f9bfa0200597bd9,
    0x3f9d1bb7381aec1f,
    0x3f9e442595227bca,
    0x3f9f73585185e1b5,
    0x3fa054ad45d76878,
    0x3fa0f31ba386ff26,
    0x3fa194fcb663747b,
    0x3fa23a55e62a662a,
    0x3fa2e32c8e148d11,
    0x3fa38f85fd21eacf,
    0x3fa43f67766310ff,
    0x3fa4f2d6313fa8d0,
    0x3fa5a9d759ba5ed0,
    0x3fa6647010b254ee,
    0x3fa722a56c2239ee,
    0x3fa7e47c775d2427,
    0x3fa8a9fa33494b07,
    0x3fa973239698b9cc,
    0x3faa3ffd8e001389,
    0x3fab108cfc6b7fbc,
    0x3fabe4d6bb31d522,
    0x3facbcdf9a4616f2,
    0x3fad98ac60675833,
    0x3fae7841cb4f16df,
    0x3faf5ba48fde2048,
    0x3fb0216cad240765,
    0x3fb096f2671eb815,
    0x3fb10e65c38a5192,
    0x3fb187c90bf8bce2,
    0x3fb2031e85f5d6da,
    0x3fb28068731a1952,
    0x3fb2ffa9111cb94b,
    0x3fb380e299e53f92,
    0x3fb40417439ca10f,
    0x3fb4894940bddbfb,
    0x3fb5107ac0261e59,
    0x3fb599aded247aac,
    0x3fb624e4ef892ed4,
    0x3fb6b221ebb4817e,
    0x3fb7416702a539d1,
    0x3fb7d2b65206b527,
    0x3fb86611f43e9e6a,
    0x3fb8fb7c007a4a70,
    0x3fb992f68abbbc89,
    0x3fba2c83a3e6566d,
    0x3fbac82559cb3644,
    0x3fbb65ddb7354604,
    0x3fbc05aec3f4fe5e,
    0x3fbca79a84ebe030,
    0x3fbd4ba2fc17a6a5,
    0x3fbdf1ca289d34b8,
    0x3fbe9a1206d34003,
    0x3fbf447c904cbb4e,
    0x3fbff10bbbe302c2,
    0x3fc04fe0bedfe5f1,
    0x3fc0a84fe3b36d8f,
    0x3fc101d443dfc06f,
    0x3fc15c6ed58eefdf,
    0x3fc1b8208da5fef0,
    0x3fc214ea5fc9514a,
    0x3fc272cd3e610123,
    0x3fc2d1ca1a9d1cfb,
    0x3fc331e1e479cdf5,
    0x3fc393158ac3674e,
    0x3fc3f565fb1a5fd5,
    0x3fc458d421f735df,
    0x3fc4bd60eaae3e73,
    0x3fc5230d3f736034,
    0x3fc589da095dbaa1,
    0x3fc5f1c8306b3a3c,
    0x3fc65ad89b841a2b,
    0x3fc6c50c307e53bf,
    0x3fc73063d420fc80,
    0x3fc79ce06a279303,
    0x3fc80a82d5453b5d,
    0x3fc8794bf727eb3f,
    0x3fc8e93cb07b8679,
    0x3fc95a55e0ecec0b,
    0x3fc9cc98672cf47e,
    0x3fca400520f3619c,
    0x3fcab49ceb01c003,
    0x3fcb2a60a1263b0a,
    0x3fcba1511e3e632d,
    0x3fcc196f3c39e76f,
    0x3fcc92bbd41d41fe,
    0x3fcd0d37be045851,
    0x3fcd88e3d1250f68,
    0x3fce05c0e3d1d3e0,
    0x3fce83cfcb7c16f0,
    0x3fcf03115cb6bfd3,
    0x3fcf83866b38924d,
    0x3fd00297e4ef4553,
    0x3fd044072557177a,
    0x3fd086115f6beb3a,
    0x3fd0c8b6fb5c735e,
    0x3fd10bf860ef039a,
    0x3fd14fd5f782a5a6,
    0x3fd1945026102997,
    0x3fd1d967532b31b1,
    0x3fd21f1be50339e7,
    0x3fd2656e41649ae3,
    0x3fd2ac5ecdb988f8,
    0x3fd2f3edef0b0ed8,
    0x3fd33c1c0a020438,
    0x3fd384e982e800b1,
    0x3fd3ce56bda84a81,
    0x3fd418641dd0c1bc,
    0x3fd463120692c7af,
    0x3fd4ae60dac4229d,
    0x3fd4fa50fcdfde15,
    0x3fd546e2cf0727a9,
    0x3fd59416b3022858,
    0x3fd5e1ed0a40daab,
    0x3fd6306635dbdd7b,
    0x3fd67f82969543a2,
    0x3fd6cf428cd96079,
    0x3fd71fa678bf915d,
    0x3fd770aeba0b042a,
    0x3fd7c25bb02b7ac5,
    0x3fd814adba3e0bd9,
    0x3fd867a5370de0b1,
    0x3fd8bb428514f067,
    0x3fd90f86027cb84e,
    0x3fd964700d1ef1b1,
    0x3fd9ba0102864521,
    0x3fda10393feefafd,
    0x3fda67192247a9be,
    0x3fdabea10631e195,
    0x3fdb16d14802d5ca,
    0x3fdb6faa43c403bb,
    0x3fdbc92c5533d785,
    0x3fdc2357d7c64e5d,
    0x3fdc7e2d26a596de,
    0x3fdcd9ac9cb2aef2,
    0x3fdd35d69485ffc5,
    0x3fdd92ab686ff782,
    0x3fddf02b7279a10d,
    0x3fde4e570c6539c5,
    0x3fdead2e8faec526,
    0x3fdf0cb2558c9ea4,
    0x3fdf6ce2b6f00983,
    0x3fdfcdc00c85bec2,
    0x3fe017a5575b3cb2,
    0x3fe048c17ad3c04b,
    0x3fe07a349c9d9837,
    0x3fe0abfee888c050,
    0x3fe0de208a4444c8,
    0x3fe11099ad5e83eb,
    0x3fe1436a7d456eef,
    0x3fe176932546ca12,
    0x3fe1aa13d0906bda,
    0x3fe1ddecaa307b85,
    0x3fe2121ddd15aece,
    0x3fe246a7940f86d1,
    0x3fe27b89f9ce8c4b,
    0x3fe2b0c538e48b07,
    0x3fe2e6597bc4cca0,
    0x3fe31c46ecc4528d,
    0x3fe3528db61a0f73,
    0x3fe3892e01df1fcc,
    0x3fe3c027fa0f01eb,
    0x3fe3f77bc887cd3b,
    0x3fe42f29970a68f8,
    0x3fe467318f3ac22d,
    0x3fe49f93daa00113,
    0x3fe4d850a2a4bde1,
    0x3fe51168109734e5,
    0x3fe54ada4da97a1b,
    0x3fe584a782f1ac23,
    0x3fe5becfd96a2698,
    0x3fe5f95379f1b3ed,
    0x3fe634328d4bbe97,
    0x3fe66f6d3c2081cf,
    0x3fe6ab03aefd39aa,
    0x3fe6e6f60e5452b1,
    0x3fe72344827d98f6,
    0x3fe75fef33b6669b,
    0x3fe79cf64a21d1e2,
    0x3fe7da59edc8dab0,
    0x3fe8181a469a9787,
    0x3fe856377c6c6224,
    0x3fe894b1b6fa0377,
    0x3fe8d3891de5df49,
    0x3fe912bdd8b91f45,
    0x3fe952500ee3dda5,
    0x3fe9923fe7bd4f67,
    0x3fe9d28d8a83edfc,
    0x3fea13391e5da09f,
    0x3fea5442ca57e52e,
    0x3fea95aab567f88f,
    0x3fead771066afec2,
    0x3feb1995e4262a69,
    0x3feb5c197546e3f8,
    0x3feb9efbe062f086,
    0x3febe23d4bf8981b,
    0x3fec25ddde6ecbbb,
    0x3fec69ddbe154af1,
    0x3fecae3d1124c90b,
    0x3fecf2fbfdbf11f1,
    0x3fed381aa9ef2e82,
    0x3fed7d993ba988d4,
    0x3fedc377d8cc0fd5,
    0x3fee09b6a71e5aa6,
    0x3fee5055cc51cbb4,
    0x3fee97556e01b351,
    0x3feedeb5b1b37216,
    0x3fef2676bcd69ade,
    0x3fef6e98b4c51466,
    0x3fefb71bbec33ab2,
    0x3ff0000000000000,
];

pub(crate) fn linear_channel(channel: u8) -> f64 {
    f64::from_bits(SRGB_LINEAR_BITS[usize::from(channel)])
}

pub(super) fn source_over(destination: &mut [f64; 3], paint: Color) {
    let a = paint.get_alpha();
    let one_minus_a = 1.0 - a;
    for (channel, source) in [paint.red(), paint.green(), paint.blue()]
        .into_iter()
        .enumerate()
    {
        let source_term = linear_channel(source) * a;
        let destination_term = destination[channel] * one_minus_a;
        destination[channel] = source_term + destination_term;
    }
}

pub(crate) fn luminance(channels: [f64; 3]) -> f64 {
    let red = 0.2126 * channels[0];
    let green = 0.7152 * channels[1];
    let blue = 0.0722 * channels[2];
    (red + green) + blue
}

pub(crate) fn contrast(first: f64, second: f64) -> f64 {
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn channels(paint: Color) -> [u8; 3] {
    [paint.red(), paint.green(), paint.blue()]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Background {
    linear: [f64; 3],
    encoded: [f64; 3],
    mixed: bool,
}

fn normalize_zero(value: f64) -> f64 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

impl Background {
    pub(super) fn normalize(self) -> Self {
        Self {
            linear: self.linear.map(normalize_zero),
            encoded: self.encoded.map(normalize_zero),
            mixed: self.mixed,
        }
    }

    pub(super) fn cmp_canonical(self, other: Self) -> std::cmp::Ordering {
        let left = self.normalize();
        let right = other.normalize();
        left.mixed
            .cmp(&right.mixed)
            .then_with(|| {
                left.linear[0]
                    .total_cmp(&right.linear[0])
                    .then_with(|| left.linear[1].total_cmp(&right.linear[1]))
                    .then_with(|| left.linear[2].total_cmp(&right.linear[2]))
            })
            .then_with(|| {
                left.encoded[0]
                    .total_cmp(&right.encoded[0])
                    .then_with(|| left.encoded[1].total_cmp(&right.encoded[1]))
                    .then_with(|| left.encoded[2].total_cmp(&right.encoded[2]))
            })
    }

    pub(super) fn surface(backdrop: OpaqueColor, canvas: Color, panel: Color) -> Self {
        match (panel.get_alpha(), canvas.get_alpha()) {
            (1.0, _) => Self::solid(panel),
            (_, 1.0) => Self::solid(canvas).over(panel),
            _ => Self::solid(backdrop.into()).over(canvas).over(panel),
        }
    }

    pub(super) fn known_surface(canvas: Color, panel: Color) -> Option<Self> {
        match (panel.get_alpha(), canvas.get_alpha()) {
            (1.0, _) => Some(Self::solid(panel)),
            (_, 1.0) => Some(Self::solid(canvas).over(panel)),
            _ => None,
        }
    }

    pub(crate) fn solid_color(color: Color) -> Self {
        Self::solid(color)
    }

    pub(crate) fn encoded_rgb8(self) -> [u8; 3] {
        self.encoded.map(super::color_spaces::unit_to_u8)
    }

    pub(crate) fn with_cover(self, color: Color) -> Self {
        if color.get_alpha() >= 1.0 {
            Self::solid(color)
        } else {
            self.over(color)
        }
    }

    /// Compare both structural compositing models; report encoded visible RGB8
    /// separately, for observation of the resolved paint.
    pub(super) fn mark_sample(
        self,
        color: OpaqueColor,
        alpha: f64,
    ) -> Result<(f64, [u8; 3]), Error> {
        let background = self.luminances();
        let ink = self.mark(color, alpha)?;
        let visible = ink.encoded.map(super::color_spaces::unit_to_u8);
        Ok((background.contrast_with(ink.luminances()), visible))
    }

    /// Compare encoded sRGB composited mark luminance against the structural
    /// background, matching rendered SVG/PNG/PDF pixel contrast, and report the
    /// encoded visible RGB8 pixel.
    pub(super) fn encoded_mark_sample(
        self,
        color: OpaqueColor,
        alpha: f64,
    ) -> Result<(f64, [u8; 3]), Error> {
        let background = self.luminances();
        let ink = self.mark(color, alpha)?;
        let visible = ink.encoded.map(super::color_spaces::unit_to_u8);
        Ok((background.encoded_contrast(ink.luminances()), visible))
    }

    pub(super) fn mark(self, color: OpaqueColor, alpha: f64) -> Result<Self, Error> {
        Ok(self.with_cover(Color::from(color).alpha(alpha)?))
    }

    pub(super) fn position_accent(
        self,
        original: OpaqueColor,
        alpha: f64,
    ) -> Result<OpaqueColor, Error> {
        const TARGET: f64 = 3.0;
        if alpha == 0.0 {
            return Ok(original);
        }
        let background = self.luminances();
        let score = |color| {
            Ok::<_, Error>(
                background
                    .contrast_with(self.mark(color, alpha)?.luminances())
                    .min(TARGET),
            )
        };
        let mut best = original;
        let mut best_score = score(original)?;
        if best_score >= TARGET {
            return Ok(best);
        }
        let original_lab = super::color::Oklab::from_rgb(original.as_rgb())?;
        let mut best_distance = 0.0;
        for offset in [-0.08, 0.08, -0.16, 0.16, -0.24, 0.24] {
            let candidate_lab = super::color::Oklab {
                l: (original_lab.l + offset).clamp(0.05, 0.95),
                ..original_lab
            };
            let ((r, g, b), _) = candidate_lab.reduced_rgb()?;
            let candidate = OpaqueColor::rgb(r, g, b);
            let candidate_score = score(candidate)?;
            let actual = super::color::Oklab::from_rgb(candidate.as_rgb())?;
            let distance = (actual.l - original_lab.l).powi(2)
                + (actual.a - original_lab.a).powi(2)
                + (actual.b - original_lab.b).powi(2);
            if candidate_score > best_score
                || (candidate_score.to_bits() == best_score.to_bits() && distance < best_distance)
            {
                best = candidate;
                best_score = candidate_score;
                best_distance = distance;
            }
        }
        Ok(best)
    }

    fn solid(paint: Color) -> Self {
        let rgb = channels(paint);
        Self {
            linear: rgb.map(linear_channel),
            encoded: rgb.map(|channel| f64::from(channel) / 255.0),
            mixed: false,
        }
    }

    // Opaque covers are handled by the caller before compositing the visible stack.
    fn over(mut self, paint: Color) -> Self {
        let alpha = paint.get_alpha();
        if alpha == 0.0 {
            return self;
        }
        source_over(&mut self.linear, paint);
        let one_minus_alpha = 1.0 - alpha;
        for (destination, source) in self.encoded.iter_mut().zip(channels(paint)) {
            let source_term = (f64::from(source) / 255.0) * alpha;
            let destination_term = *destination * one_minus_alpha;
            *destination = source_term + destination_term;
        }
        self.mixed = true;
        self
    }

    fn luminances(self) -> BackgroundLuminance {
        let linear = luminance(self.linear);
        let encoded = self.mixed.then(|| {
            let [red, green, blue] = self.encoded;
            let r = srgb_decode(red);
            let g = if green.to_bits() == red.to_bits() {
                r
            } else {
                srgb_decode(green)
            };
            let b = if blue.to_bits() == red.to_bits() {
                r
            } else if blue.to_bits() == green.to_bits() {
                g
            } else {
                srgb_decode(blue)
            };
            luminance([r, g, b])
        });
        BackgroundLuminance { linear, encoded }
    }
}

#[derive(Clone, Copy)]
struct BackgroundLuminance {
    linear: f64,
    encoded: Option<f64>,
}

impl BackgroundLuminance {
    fn solid(rgb: [u8; 3]) -> Self {
        Self {
            linear: luminance(rgb.map(linear_channel)),
            encoded: None,
        }
    }

    fn contrast_with(self, ink: Self) -> f64 {
        contrast(self.linear, ink.linear).min(self.encoded_contrast(ink))
    }

    fn encoded_contrast(self, ink: Self) -> f64 {
        contrast(
            self.encoded.unwrap_or(self.linear),
            ink.encoded.unwrap_or(ink.linear),
        )
    }

    fn worst_contrast(self, ink: f64) -> f64 {
        let linear = contrast(self.linear, ink);
        self.encoded
            .map_or(linear, |encoded| linear.min(contrast(encoded, ink)))
    }
}

/// Reuses the calculated ink and surface operands for a pass over variable fills.
pub(crate) struct TextContrast<'a> {
    roles: &'a ContrastTextRoles,
    light_ink: f64,
    dark_ink: f64,
    backdrop: OpaqueColor,
    canvas: Color,
    panel: Color,
    surface: OnceCell<Background>,
    bare_surface: OnceCell<BackgroundLuminance>,
}

impl<'a> TextContrast<'a> {
    pub(super) fn new(
        roles: &'a ContrastTextRoles,
        backdrop: OpaqueColor,
        canvas: Color,
        panel: Color,
    ) -> Result<Self, Error> {
        let light = roles.get_light().get_color();
        let dark = roles.get_dark().get_color();
        if light.get_alpha() < 1.0 || dark.get_alpha() < 1.0 {
            return Err(Error::Render(
                "contrast candidate text must be opaque".into(),
            ));
        }
        Ok(Self {
            roles,
            light_ink: luminance(channels(light).map(linear_channel)),
            dark_ink: luminance(channels(dark).map(linear_channel)),
            backdrop,
            canvas,
            panel,
            surface: OnceCell::new(),
            bare_surface: OnceCell::new(),
        })
    }

    fn surface(&self) -> Background {
        *self
            .surface
            .get_or_init(|| Background::surface(self.backdrop, self.canvas, self.panel))
    }

    fn background(&self, fill: Color) -> BackgroundLuminance {
        match fill.get_alpha() {
            0.0 => *self
                .bare_surface
                .get_or_init(|| self.surface().luminances()),
            1.0 => BackgroundLuminance::solid(channels(fill)),
            _ => self.surface().over(fill).luminances(),
        }
    }

    pub(crate) fn select(&self, fill: Color) -> &'a TextTheme {
        let background = self.background(fill);
        if background.worst_contrast(self.light_ink) > background.worst_contrast(self.dark_ink) {
            self.roles.get_light()
        } else {
            self.roles.get_dark()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn position_accent_retains_visible_ink_and_improves_dark_surface() -> Result<(), Error> {
        let white = Color::rgb(255, 255, 255);
        let dark = Color::rgb(20, 32, 51);
        let original = OpaqueColor::rgb(40, 86, 130);
        let paper = Background::surface(OpaqueColor::rgb(255, 255, 255), white, Color::TRANSPARENT);
        assert_eq!(paper.position_accent(original, 1.0)?, original);
        let publication_blue = OpaqueColor::rgb(0, 114, 178);
        // The encoded model alone keeps this blue; linear-light compositing
        // falls below the target at this opacity.
        assert_ne!(
            paper.position_accent(publication_blue, 209.0 / 255.0)?,
            publication_blue
        );

        let surface =
            Background::surface(OpaqueColor::rgb(255, 255, 255), dark, Color::TRANSPARENT);
        assert_eq!(surface.position_accent(original, 0.0)?, original);
        let adjusted = surface.position_accent(original, 1.0)?;
        assert_eq!(adjusted, OpaqueColor::rgb(63, 109, 155));
        assert_eq!(
            Background::surface(
                OpaqueColor::rgb(20, 32, 51),
                Color::TRANSPARENT,
                Color::TRANSPARENT,
            )
            .position_accent(original, 1.0)?,
            adjusted
        );
        Ok(())
    }

    #[test]
    fn chooses_the_better_worst_case_complete_role() -> Result<(), Error> {
        let theme = Theme::publication();
        let roles = theme.typography().get_annotations().get_contrast();
        let white = OpaqueColor::rgb(255, 255, 255);
        let black = Color::rgb(0, 0, 0);
        let selector = TextContrast::new(roles, white, white.into(), white.into())?;
        let fill = black.alpha(0.75)?;
        let background = selector.background(fill);
        assert!((contrast(background.linear, selector.dark_ink) - 6.0).abs() < 1e-12);
        assert!((background.worst_contrast(selector.light_ink) - 3.5).abs() < 1e-12);
        assert!(
            (background.worst_contrast(selector.dark_ink) - 2.017_521_763_431_136).abs() < 1e-12
        );
        assert!(std::ptr::eq(selector.select(fill), roles.get_light()));
        assert!(std::ptr::eq(
            selector.select(Color::TRANSPARENT),
            roles.get_dark()
        ));

        let tied = roles
            .clone()
            .light(roles.get_light().clone().color(black)?)?;
        let tied_selector = TextContrast::new(&tied, white, white.into(), white.into())?;
        assert!(std::ptr::eq(tied_selector.select(fill), tied.get_dark()));
        Ok(())
    }

    #[test]
    fn layers_use_the_canvas_and_panel_once_even_without_a_fill() -> Result<(), Error> {
        let theme = Theme::publication();
        let roles = theme.typography().get_annotations().get_contrast();
        let backdrop = OpaqueColor::rgb(255, 255, 255);
        let canvas = Color::rgba(255, 0, 0, 0.5)?;
        let panel = Color::rgba(0, 255, 0, 0.5)?;
        let fill = Color::rgba(0, 0, 0, 0.5)?;
        let selector = TextContrast::new(roles, backdrop, canvas, panel)?;
        // White through half-red canvas and half-green panel gives [0.5, 0.75, 0.25]
        // in either space before the black fill halves all three channels.
        for (paint, rgb) in [
            (Color::TRANSPARENT, [0.5, 0.75, 0.25]),
            (fill, [0.25, 0.375, 0.125]),
        ] {
            let background = selector.background(paint);
            assert!((background.linear - luminance(rgb)).abs() < 1e-12);
            let expected = luminance(rgb.map(srgb_decode));
            assert!((background.encoded.unwrap() - expected).abs() < 1e-12);
        }
        assert!(selector
            .background(Color::rgb(65, 65, 65))
            .encoded
            .is_none());
        Ok(())
    }
}
