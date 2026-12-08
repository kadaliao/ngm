//! Which font file each family name lands on, as ngm lays text out.
use parley::{FontContext, FontFamily, LayoutContext, PositionedLayoutItem, StyleProperty};
use std::borrow::Cow;

fn main() {
    let mut fcx = FontContext::new();
    let mut lcx: LayoutContext<()> = LayoutContext::new();
    let files: Vec<(u64, String)> = ["/System/Library/Fonts"]
        .iter()
        .flat_map(|d| std::fs::read_dir(d).unwrap())
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.metadata().ok()?.len(), e.file_name().to_string_lossy().to_string())))
        .collect();
    for name in std::env::args().skip(1) {
        let mut b = lcx.ranged_builder(&mut fcx, "Hello", 1.0, true);
        b.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(name.clone()))));
        b.push_default(StyleProperty::FontSize(30.0));
        let mut layout = b.build("Hello");
        layout.break_all_lines(None);
        let line = layout.lines().next().unwrap();
        let m = line.metrics();
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(g) = item {
                let font = g.run().font();
                let len = font.data.data().len() as u64;
                let file = files.iter().find(|(l, _)| *l == len).map(|(_, n)| n.as_str()).unwrap_or("?");
                println!("{name:12} -> {file} #{}  line {:.1}", font.index, m.line_height);
            }
        }
    }
}
