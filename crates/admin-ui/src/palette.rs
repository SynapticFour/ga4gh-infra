// SPDX-License-Identifier: Apache-2.0
//! The stylesheet's palette, measured rather than asserted in a comment.
//!
//! This interface used to carry a dark of its own: a bluer surface, a blue accent and the
//! system typeface. Dark was never the difference -- the Ferrum UI is dark by default too
//! -- so the fix was not to lighten this one but to make its dark the same dark, from the
//! Synaptic Four design system's console theme.
//!
//! A note asking the next person to keep a palette in sync is not a check. These tests
//! read the stylesheet itself and measure every pair it actually creates, so a value
//! cannot drift here without the build saying so.

/// Relative luminance of an `#rrggbb` colour, per WCAG 2.1.
fn luminance(hex: &str) -> f64 {
    let channel = |i: usize| {
        let v = u8::from_str_radix(&hex[i..i + 2], 16).expect("two hex digits") as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

/// Contrast ratio between two `#rrggbb` colours.
pub fn contrast(a: &str, b: &str) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// The value of a `--name` custom property in the stylesheet's `:root` block.
pub fn token(css: &str, name: &str) -> String {
    let root = css
        .find(":root {")
        .map(|i| &css[i..])
        .expect("the stylesheet has a :root block");
    let block = &root[..root.find('}').expect("the :root block closes")];
    let needle = format!("--{name}:");
    let start = block
        .find(&needle)
        .unwrap_or_else(|| panic!("--{name} is not defined in :root"))
        + needle.len();
    let value = block[start..]
        .split(';')
        .next()
        .expect("the declaration ends")
        .trim();
    assert!(
        value.starts_with('#') && value.len() == 7,
        "--{name} is {value}, which these tests cannot measure"
    );
    value.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{contrast, token};

    const CSS: &str = include_str!("../static/admin.css");

    /// Text is readable on both of the grounds this stylesheet puts it on.
    #[test]
    fn every_text_colour_reads_on_both_grounds() {
        let bg = token(CSS, "bg");
        let surface = token(CSS, "surface");
        for name in ["text", "muted", "accent", "ok", "warn", "err"] {
            let colour = token(CSS, name);
            for (ground, label) in [(&bg, "the page"), (&surface, "a panel")] {
                let ratio = contrast(&colour, ground);
                assert!(
                    ratio >= 4.5,
                    "--{name} reads {ratio:.2}:1 on {label}, below the 4.5:1 body text needs"
                );
            }
        }
    }

    /// A keyboard user can see where they are. There was no focus style here at all before.
    #[test]
    fn the_focus_ring_can_be_seen_on_both_grounds() {
        let ring = token(CSS, "focus-ring");
        for name in ["bg", "surface"] {
            let ratio = contrast(&ring, &token(CSS, name));
            assert!(
                ratio >= 3.0,
                "the focus ring reads {ratio:.2}:1 on --{name}, below the 3:1 an indicator needs"
            );
        }
        assert!(
            CSS.contains(":focus-visible"),
            "the ring is defined but nothing uses it"
        );
    }

    /// The surfaces are the design system's console theme, not a dark of this crate's own.
    #[test]
    fn the_surfaces_are_the_shared_ones() {
        assert_eq!(token(CSS, "bg"), "#111318");
        assert_eq!(token(CSS, "surface"), "#171a21");
        assert_eq!(
            token(CSS, "accent"),
            "#4fc1b8",
            "the accent is the data path's teal"
        );
        // Pinned separately from the contrast test above, which the old blue ring also
        // passes at 4.74:1: it was visible enough, it just was not ours. Contrast says
        // whether a ring can be seen; only this says whose ring it is.
        assert_eq!(token(CSS, "focus-ring"), "#4fc1b8");
    }

    /// The faces are served by this product, not fetched from a font host: these
    /// interfaces run inside institutions whose networks do not reach one.
    #[test]
    fn the_brand_faces_are_served_from_here() {
        assert!(CSS.contains("'Instrument Sans'"));
        assert!(CSS.contains("'JetBrains Mono'"));
        assert!(!CSS.contains("fonts.googleapis"));
        assert!(!CSS.contains("fonts.gstatic"));
        for file in [
            "instrument-sans-latin-400-normal.woff2",
            "instrument-sans-latin-600-normal.woff2",
            "instrument-sans-latin-ext-400-normal.woff2",
            "instrument-sans-latin-ext-600-normal.woff2",
            "jetbrains-mono-latin-400-normal.woff2",
        ] {
            assert!(
                CSS.contains(file),
                "{file} is not referenced by the stylesheet"
            );
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("static/fonts")
                .join(file);
            assert!(path.is_file(), "{file} is referenced but not shipped");
        }
        for licence in ["instrument-sans-ofl.txt", "jetbrains-mono-ofl.txt"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("static/fonts")
                .join(licence);
            assert!(path.is_file(), "{licence} is missing beside the fonts");
        }
    }

    /// The swap had to improve the palette, not merely change it.
    #[test]
    fn no_pair_is_worse_than_the_palette_this_replaced() {
        // The weakest pair of the old palette: --err on --surface, #f2555a on #1a2332.
        let previous_weakest = contrast("#f2555a", "#1a2332");
        let bg = token(CSS, "bg");
        let surface = token(CSS, "surface");
        let weakest = ["text", "muted", "accent", "ok", "warn", "err"]
            .into_iter()
            .flat_map(|name| {
                let colour = token(CSS, name);
                [contrast(&colour, &bg), contrast(&colour, &surface)]
            })
            .fold(f64::INFINITY, f64::min);
        assert!(
            weakest >= previous_weakest,
            "the weakest pair is now {weakest:.2}:1, worse than the {previous_weakest:.2}:1 \
             this palette replaced"
        );
    }
}
