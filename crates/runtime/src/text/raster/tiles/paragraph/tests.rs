use super::*;
use crate::{Component, Element, Runtime, TextStyle, UpdateContext};
struct Empty;
impl Component for Empty {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
}
#[test]
fn visible_clusters_follow_wrapping_and_bidi_selection() -> Result<(), RuntimeError> {
    let mut ui = Runtime::with_fonts(crate::text::fonts::test_noto_fonts());
    let id = ui.mount_tree(Element::new("root", Empty))?;
    ui.event(&id, |cx| -> Result<(), RuntimeError> {
        let text = "abc אבג abc אבג abc אבג";
        let layout = cx.paragraph(
            text,
            Some(72.),
            TextStyle::Body,
            ParagraphDirection::LeftToRight,
        )?;
        let full = Rect::from_size(layout.size());
        let boxes = layout.cluster_boxes(full)?;
        assert!(boxes.windows(2).any(|p| p[0].0.start > p[1].0.start));
        assert!(boxes.last().unwrap().1.y() > boxes[0].1.y());
        for (bytes, rect) in &boxes {
            let selection = layout.selection(bytes.start, bytes.end)?;
            let expected = layout.rectangles(selection)?[0];
            assert!((rect.x() - expected.x()).abs() < 0.001);
            assert!((rect.width() - expected.width()).abs() < 0.001);
            assert_eq!(rect.y(), expected.y());
            assert!((rect.height() - expected.height()).abs() < 0.001);
        }
        assert!(layout.cluster_boxes(Rect::new(1., 1., 0., 1.)?)?.is_empty());
        let first = boxes[0].1;
        let slice = Rect::new(first.x() + first.width() / 2., first.y(), 1., 1.)?;
        assert_eq!(layout.cluster_boxes(slice)?, boxes[..1]);
        Ok(())
    })?
}

#[test]
fn oversized_paragraph_is_selectable_and_tiles_are_cropped() -> Result<(), RuntimeError> {
    let mut ui = Runtime::with_fonts(crate::text::fonts::test_noto_fonts());
    let id = ui.mount_tree(Element::new("root", Empty))?;
    ui.event(&id, |cx| -> Result<(), RuntimeError> {
        let content = "H".repeat(TextEditError::MAX_TEXT_BYTES);
        let line = cx.paragraph(
            &content,
            None,
            TextStyle::Monospace,
            ParagraphDirection::Auto,
        )?;
        assert!(line.size().width() > 8192.);
        assert_eq!(line.raster_markers(), 0);
        let saved = line.selection_with_affinity(
            (1, crate::CaretAffinity::Downstream),
            (5, crate::CaretAffinity::Upstream),
        )?;
        assert_eq!(saved.byte_range(), 1..5);
        assert_eq!(saved.anchor_affinity(), crate::CaretAffinity::Downstream);
        assert_eq!(saved.affinity(), crate::CaretAffinity::Upstream);
        let end = line.selection(content.len(), content.len())?;
        assert!(line.caret(end)?.x() > 8192.);
        assert_eq!(
            InkCache::default()
                .tile(&line.ink, [0, 0, 320, 24], Some(0))?
                .width(),
            320
        );
        let empty = cx.paragraph(
            "",
            Some(10.),
            TextStyle::Body,
            ParagraphDirection::RightToLeft,
        )?;
        assert!(empty.size().height() > 0.);
        assert!(
            cx.paragraph("a\nb", None, TextStyle::Body, ParagraphDirection::Auto)
                .is_err()
        );
        assert!(
            cx.paragraph(
                &(content + "x"),
                None,
                TextStyle::Body,
                ParagraphDirection::Auto
            )
            .is_err()
        );
        Ok(())
    })?
}
