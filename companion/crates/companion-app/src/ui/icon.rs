//! The icons of the app: thin lines on a grid of 16.

use gpui_kit::{Styled, Svg, px, svg};

macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident $shape:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($(#[$doc])* $name,)*
        }

        impl Icon {
            #[doc(hidden)]
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            fn svg(self) -> &'static [u8] {
                match self {
                    $(Self::$name => concat!(
                        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" "##,
                        r##"stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">"##,
                        $shape,
                        "</svg>",
                    ).as_bytes(),)*
                }
            }
        }
    };
}

icons! {
    Search r#"<circle cx="7" cy="7" r="4.3"/><path d="M10.3 10.3L13.6 13.6"/>"#,
    Edit r#"<path d="M7.5 3H4a1.5 1.5 0 00-1.5 1.5V12A1.5 1.5 0 004 13.5h7.5A1.5 1.5 0 0013 12V8.5M12.2 2.4l1.4 1.4L8.4 9l-2 .6.6-2z"/>"#,
    Plus r#"<path d="M8 3.2v9.6M3.2 8h9.6"/>"#,
    Clock r#"<circle cx="8" cy="8" r="5.7"/><path d="M8 4.9V8l2.1 1.5"/>"#,
    Grid r#"<rect x="2.3" y="2.3" width="4.6" height="4.6" rx="1"/><rect x="2.3" y="9.1" width="4.6" height="4.6" rx="1"/><rect x="9.1" y="9.1" width="4.6" height="4.6" rx="1"/><path d="M11.4 2.3v4.6M9.1 4.6h4.6"/>"#,
    Settings r#"<path d="M2 4.8h6.6M12.4 4.8H14M2 11.2h1.6M7.4 11.2H14"/><circle cx="10.5" cy="4.8" r="1.9"/><circle cx="5.5" cy="11.2" r="1.9"/>"#,
    Mic r#"<rect x="6.1" y="2" width="3.8" height="7" rx="1.9"/><path d="M3.8 7.6a4.2 4.2 0 008.4 0M8 11.8V14"/>"#,
    Send r#"<path d="M8 12.8V3.6M4.2 7.2L8 3.4l3.8 3.8" stroke-width="1.7"/>"#,
    Stop r##"<rect x="3" y="3" width="10" height="10" rx="2" fill="#000" stroke="none"/>"##,
    Right r#"<path d="M6 4l4 4-4 4"/>"#,
    Down r#"<path d="M4.5 6.3L8 9.8l3.5-3.5"/>"#,
    Check r#"<path d="M3.3 8.4l3 2.9 6.4-6.5"/>"#,
    Computer r#"<rect x="2" y="3" width="12" height="8" rx="1.2"/><path d="M5.5 13.5h5"/>"#,
    Folder r#"<path d="M2 4.4c0-.7.5-1.2 1.2-1.2h2.5l1.4 1.5h5.7c.7 0 1.2.5 1.2 1.2v5.7c0 .7-.5 1.2-1.2 1.2H3.2c-.7 0-1.2-.5-1.2-1.2z"/>"#,
    Close r#"<path d="M4.2 4.2l7.6 7.6M11.8 4.2l-7.6 7.6"/>"#,
    File r#"<path d="M4 2.5h5L12.5 6v7.5H4zM9 2.5V6h3.5"/>"#,
    More r##"<g fill="#000" stroke="none"><circle cx="3.4" cy="8" r="1.2"/><circle cx="8" cy="8" r="1.2"/><circle cx="12.6" cy="8" r="1.2"/></g>"##,
    Sidebar r#"<rect x="2" y="3" width="12" height="10" rx="1.6"/><path d="M6.4 3v10"/>"#,
    Shield r#"<path d="M8 1.9l5 1.8v3.6c0 3-2 5.5-5 6.8-3-1.3-5-3.8-5-6.8V3.7z"/>"#,
}

/// 16 px, in the colour given with `text_color`. GPUI does not draw it without one.
pub fn icon(icon: Icon) -> Svg {
    svg().flex_none().size(px(16.)).data(icon.svg())
}
