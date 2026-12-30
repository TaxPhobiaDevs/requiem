//! What the tray icon says about capture.
//!
//! - Idle: the mark alone, on nothing: white on a dark taskbar and near black on
//!   a light one (Windows), a warm grey where the bar's colour can't be known
//!   (Linux).
//! - Clipping (the replay buffer is on): green. Recording: red. Streaming:
//!   purple. Windows and Linux show these as ready-made images, one per state
//!   and size trays use (`assets/tray/`, made by `scripts/icons.sh`).
//! - macOS: idle, a template image, which macOS tints to suit the menu bar,
//!   as its own icons. Capturing, the mark in the state's colour, redrawn by
//!   macOS when the bar changes (`tray.rs`).

#[cfg(any(target_os = "macos", test))]
use image::{Rgba, RgbaImage};

/// What the icon shows. What's on, the most important first: streaming wins
/// over recording, recording over clipping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Clipping,
    Recording,
    Streaming,
}

impl Status {
    pub fn of(clipping: bool, recording: bool, streaming: bool) -> Self {
        if streaming {
            Self::Streaming
        } else if recording {
            Self::Recording
        } else if clipping {
            Self::Clipping
        } else {
            Self::Idle
        }
    }

    /// The tray's tooltip.
    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Idle => "Requiem: not capturing",
            Self::Clipping => "Requiem: clipping (replay buffer on)",
            Self::Recording => "Requiem: recording",
            Self::Streaming => "Requiem: streaming",
        }
    }
}

/// The glyph's PNGs for `status`, at the sizes trays show (16, 20, 24, 28,
/// 32, 40, 48 and 64 px). `light_bar`: the bar is light (Windows; Linux's
/// idle one reads on both).
#[cfg(any(windows, target_os = "linux"))]
pub fn glyph_pngs(status: Status, light_bar: bool) -> [&'static [u8]; 8] {
    macro_rules! sizes {
        ($name:literal) => {
            [
                include_bytes!(concat!("../assets/tray/", $name, "-16.png")).as_slice(),
                include_bytes!(concat!("../assets/tray/", $name, "-20.png")),
                include_bytes!(concat!("../assets/tray/", $name, "-24.png")),
                include_bytes!(concat!("../assets/tray/", $name, "-28.png")),
                include_bytes!(concat!("../assets/tray/", $name, "-32.png")),
                include_bytes!(concat!("../assets/tray/", $name, "-40.png")),
                include_bytes!(concat!("../assets/tray/", $name, "-48.png")),
                include_bytes!(concat!("../assets/tray/", $name, "-64.png")),
            ]
        };
    }
    match status {
        Status::Idle if cfg!(target_os = "linux") => sizes!("glyph-any"),
        Status::Idle if light_bar => sizes!("glyph-light"),
        Status::Idle => sizes!("glyph"),
        Status::Clipping => sizes!("clipping"),
        Status::Recording => sizes!("recording"),
        Status::Streaming => sizes!("streaming"),
    }
}

/// macOS, while capturing: the mark in `status`'s colour. `glyph` is a mask
/// (its alpha counts). `dark_bar` picks the app's dark-look colours, else its
/// light-look ones, which keep their contrast on a light bar (`theme.rs`).
#[cfg(any(target_os = "macos", test))]
pub fn mac_coloured(glyph: &RgbaImage, status: Status, dark_bar: bool) -> RgbaImage {
    let pal = if dark_bar { &crate::theme::DARK } else { &crate::theme::LIGHT };
    let colour = match status {
        Status::Idle => return glyph.clone(),
        Status::Clipping => pal.live,
        Status::Recording => pal.rec,
        Status::Streaming => pal.stream,
    };
    let mut img = glyph.clone();
    for p in img.pixels_mut().filter(|p| p[3] > 0) {
        *p = Rgba([colour.r(), colour.g(), colour.b(), p[3]]);
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_picks_the_most_important() {
        assert_eq!(Status::of(false, false, false), Status::Idle);
        assert_eq!(Status::of(true, false, false), Status::Clipping);
        assert_eq!(Status::of(true, true, false), Status::Recording);
        assert_eq!(Status::of(true, true, true), Status::Streaming);
        assert_eq!(Status::of(true, false, true), Status::Streaming);
    }

    /// Every state has its images at every size, the size they say, in its
    /// colour, on nothing.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn state_images_are_there() {
        for light in [false, true] {
            let idle = match () {
                _ if cfg!(target_os = "linux") => [0x9A, 0x85, 0x80],
                _ if light => [0x1F, 0x1F, 0x1F],
                _ => [0xFF, 0xFF, 0xFF],
            };
            let want = [(Status::Idle, idle), (Status::Clipping, [0x1D, 0xB8, 0x74]), (Status::Recording, [0xF0, 0x44, 0x3F]), (Status::Streaming, [0x9B, 0x5C, 0xF6])];
            for (status, rgb) in want {
                for (png, size) in glyph_pngs(status, light).iter().zip([16, 20, 24, 28, 32, 40, 48, 64]) {
                    let img = image::load_from_memory(png).unwrap().to_rgba8();
                    assert_eq!(img.dimensions(), (size, size), "{status:?}");
                    let near = |p: &Rgba<u8>| p[3] == 255 && (0..3).all(|i| p[i].abs_diff(rgb[i]) <= 3);
                    assert!(img.pixels().filter(|p| near(p)).count() > (size * size / 5) as usize, "{status:?} at {size}: too little {rgb:?}");
                    assert_eq!(img.get_pixel(0, size - 1)[3], 0, "{status:?} at {size}: not transparent");
                }
            }
        }
    }

    /// macOS: the mark in the state's colour, its shape kept.
    #[test]
    fn mac_states_are_coloured() {
        let glyph = image::load_from_memory(include_bytes!("../assets/tray-mac.png")).unwrap().to_rgba8();
        for dark in [false, true] {
            let pal = if dark { &crate::theme::DARK } else { &crate::theme::LIGHT };
            for (status, c) in [(Status::Clipping, pal.live), (Status::Recording, pal.rec), (Status::Streaming, pal.stream)] {
                let img = mac_coloured(&glyph, status, dark);
                let solid = img.pixels().filter(|p| p[3] == 255 && p.0[..3] == [c.r(), c.g(), c.b()]).count();
                assert!(solid > 200, "{status:?} dark {dark}: too little colour");
                assert!(img.pixels().zip(glyph.pixels()).all(|(a, b)| a[3] == b[3]), "{status:?}: shape changed");
            }
        }
    }
}
