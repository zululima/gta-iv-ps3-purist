// SPDX-License-Identifier: AGPL-3.0-or-later
// Renders the SVG that make-images and make-trigger-effects draw, in Noto Sans from the system's fonts.
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, fontdb};

pub const FONT: &str = "Noto Sans";

pub struct Renderer {
    options: usvg::Options,
    fonts: usvg::FontdbResolver,
}

impl Default for Renderer {
    fn default() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        // usvg would draw the text in a serif font instead.
        if !db
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| name == FONT))
        {
            eprintln!(
                "{FONT} is not installed: fonts-noto-core on Debian, noto-fonts on Arch Linux."
            );
            std::process::exit(1);
        }
        Renderer {
            options: usvg::Options::default(),
            fonts: usvg::FontdbResolver::new(move || db),
        }
    }
}

impl Renderer {
    pub fn render(&self, svg: &str, zoom: f32) -> Pixmap {
        let resolvers = usvg::Resolvers {
            font: &self.fonts,
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(svg, &self.options, &resolvers).expect("the SVG parses");
        let size = tree.size();
        let mut pixmap = Pixmap::new(
            (size.width() * zoom).ceil() as u32,
            (size.height() * zoom).ceil() as u32,
        )
        .unwrap();
        resvg::render(
            &tree,
            Transform::from_scale(zoom, zoom),
            &mut pixmap.as_mut(),
        );
        pixmap
    }
}
