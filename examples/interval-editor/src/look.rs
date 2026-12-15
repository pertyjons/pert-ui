//! How the application's rows and intervals look: colors, depth and light.
//! Everything is mixed from the theme, so it follows light and dark, and
//! nothing here keeps time or state.
use crate::{
    grid::{Content, Header, Stage, is_dark},
    model::{Ghost, LEVEL_MAX, Row, RowId, Sheet, View},
    timebase::BAR,
};
use pert_ui::*;

type Result<T = ()> = std::result::Result<T, DrawError>;

const RADIUS: f32 = 4.0;
/// Below this height there is no room for a pattern under the name.
const PATTERN_HEIGHT: f32 = 36.0;
/// Below this width a bar's pattern would be a smear.
const PATTERN_BAR: f64 = 24.0;

/// A muted color for each lane, by identity, so that a moved lane keeps it.
/// Their notes have it too.
pub fn lane_accent(lane: RowId) -> Option<Color> {
    let (red, green, blue) = match lane {
        RowId(0) => (214, 112, 88),
        RowId(1) => (204, 154, 66),
        RowId(2) => (134, 172, 88),
        RowId(3) => (70, 168, 146),
        RowId(4) => (78, 154, 202),
        RowId(5) => (122, 132, 212),
        RowId(6) => (168, 120, 204),
        RowId(7) => (206, 108, 150),
        _ => return None,
    };
    Some(Color::from_srgb8(red, green, blue, 255))
}
/// A lane's color, or the theme's own without one. Playback elsewhere takes
/// the color away, not the contrast.
pub fn accent(painter: &mut Painter, lane: Option<RowId>, away: f32) -> Result<Color> {
    let own = lane.and_then(lane_accent);
    let own = own.unwrap_or_else(|| painter.color(ColorRole::Primary));
    Ok(own.mix(faded(own)?, 0.8 * away)?)
}
/// The gray that is as light as a color.
pub fn faded(color: Color) -> Result<Color> {
    let gray = 0.2126 * color.red() + 0.7152 * color.green() + 0.0722 * color.blue();
    Ok(Color::from_linear(gray, gray, gray, 1.0)?)
}

/// How much accent is in the upper and lower edge of an interval. Text is
/// drawn over it, so both light and selection stop where it stays readable.
pub fn strength(dark: bool, selected: bool, lit: f32) -> (f32, f32) {
    let raised = if selected { 0.06 } else { 0.0 } + 0.08 * lit;
    if dark {
        (0.25 + raised, 0.15 + raised)
    } else {
        (0.3 + raised, 0.44 + raised)
    }
}

/// Draws one stage of an interval.
pub fn interval(painter: &mut Painter, view: View, stage: Stage, content: &Content<'_>) -> Result {
    let accent = accent(painter, content.lane.or(Some(content.row)), content.away)?;
    let accent = if content.silent {
        accent.mix(faded(accent)?, 0.7)?
    } else {
        accent
    };
    let shape = Shape::rounded(Length::new(RADIUS)?);
    match stage {
        Stage::Origin => {
            let style = ShapeStyle::fill(accent.with_alpha(0.08)?)
                .with_border(Length::new(1.0)?, accent.with_alpha(0.45)?);
            painter.draw_shape(content.rect, shape, style)
        }
        Stage::Below => below(painter, content, shape, accent),
        Stage::Body => body(painter, view, content, shape, accent),
        Stage::Above => above(painter, view, content, accent),
    }
}

/// A ring that leaves a note as it is struck.
fn above(painter: &mut Painter, view: View, content: &Content<'_>, accent: Color) -> Result {
    let Some((part, shown)) = content.struck.filter(|_| view == View::Pitches) else {
        return Ok(());
    };
    // Fast at first, and gone before it stops.
    let grown = 1.0 - (1.0 - part).powi(2);
    let reach = 1.0 + 9.0 * grown;
    let [x, y, width, height] = content.rect.values();
    let ring = Rect::new(
        x - reach,
        y - reach,
        width + 2.0 * reach,
        height + 2.0 * reach,
    )?;
    let shape = Shape::rounded(Length::new(RADIUS + reach)?);
    let loud = f32::from(content.interval.level) / f32::from(LEVEL_MAX);
    let color = accent.with_alpha(0.75 * loud * shown)?;
    painter.stroke_shape(ring, shape, Length::new(1.5)?, color)
}

/// A note that another interval plays at the same time.
pub fn ghost(painter: &mut Painter, ghost: &Ghost, rect: Rect) -> Result {
    let accent = accent(painter, Some(ghost.lane), 0.0)?;
    // Light mixes in linear space, where a little goes far on a dark ground.
    let (fill, border) = if is_dark(painter) {
        (0.035, 0.1)
    } else {
        (0.12, 0.35)
    };
    let style = ShapeStyle::fill(accent.with_alpha(fill)?)
        .with_border(Length::new(1.0)?, accent.with_alpha(border)?);
    painter.draw_shape(rect, Shape::rounded(Length::new(RADIUS)?), style)
}

/// The color stripe beside the interactive lane name.
pub fn lane(painter: &mut Painter, row: &Row, rect: Rect) -> Result {
    if let Some(color) = lane_accent(row.id) {
        let height = (rect.height() - 11.0).max(1.0);
        let band = Rect::new(rect.x() + 3.0, rect.y() + 5.0, 3.0, height)?;
        painter.fill_shape(band, Shape::rounded(Length::new(1.5)?), color)?;
    }
    Ok(())
}

/// The color of white and of black keys on a theme's ground and text.
pub fn keys(dark: bool, base: Color, ink: Color) -> Result<(Color, Color)> {
    Ok(if dark {
        (base.mix(ink, 0.62)?, base)
    } else {
        (base, base.mix(ink, 0.82)?)
    })
}
/// How much of the lane's color a key has while it is played.
pub const KEY_GLOW: f32 = 0.75;

/// A piano key, lit in the lane's color while it is played.
pub fn key(painter: &mut Painter, header: &Header<'_>, accent: Color, name: &str) -> Result {
    let &Header { row, rect, lit, .. } = header;
    let base = painter.color(ColorRole::Background);
    let ink = painter.color(ColorRole::OnSurface);
    let (white, black) = keys(is_dark(painter), base, ink)?;
    let glow = KEY_GLOW * lit;
    let light = Gradient::linear(
        Point::new(rect.x(), 0.0)?,
        Point::new(rect.x() + rect.width(), 0.0)?,
        [
            (0.0, white.mix(accent, 0.5 * glow)?),
            (1.0, white.mix(accent, glow)?),
        ],
    )?;
    let [x, y, width, height] = rect.values();
    painter.fill_rect(Rect::new(x, y, width, (height - 1.0).max(1.0))?, light);
    painter.fill_rect(
        Rect::new(x, y + height - 1.0, width, 1.0)?,
        white.mix(black, 0.35)?,
    );
    if row.shaded {
        let short = Rect::new(x, y, width * 0.58, height)?;
        let drop = Shadow::new(Length::new(2.0)?).with_offset(Point::new(0.5, 1.0)?);
        painter.with_clip(rect, |painter| {
            let shadow = painter.color(ColorRole::Shadow);
            painter.shadow_shape(short, Shape::RECTANGLE, drop, shadow);
        });
        let dark = Gradient::linear(
            Point::new(x, 0.0)?,
            Point::new(x + short.width(), 0.0)?,
            [
                (0.0, black.mix(accent, 0.5 * glow)?),
                (1.0, black.mix(white, 0.12)?.mix(accent, glow)?),
            ],
        )?;
        painter.fill_rect(short, dark);
        // A pitch between two others is not named, but an instrument is.
        if name != row.name {
            let text = painter.text(name, None, TextStyle::Micro)?;
            let down = (height - text.size().height()) / 2.0;
            text.paint(painter, Point::new(x + 4.0, y + down)?, white)?;
        }
        return Ok(());
    }
    let dark = if is_dark(painter) { base } else { ink };
    let text = painter.text(name, None, TextStyle::Micro)?;
    let at = Point::new(
        x + width - text.size().width() - 5.0,
        y + (height - text.size().height()) / 2.0,
    )?;
    text.paint(painter, at, dark)
}

/// The shadow an interval stands on, and its light.
fn below(painter: &mut Painter, content: &Content<'_>, shape: Shape, accent: Color) -> Result {
    // The narrowest are lines, which a shadow would only blur.
    if content.rect.width() < 5.0 {
        return Ok(());
    }
    let shadow = painter.color(ColorRole::Shadow);
    let small = content.rect.height() < PATTERN_HEIGHT;
    let (blur, down) = match (content.lifted, small) {
        (true, false) => (16.0, 7.0),
        (true, true) => (8.0, 4.0),
        (false, false) => (5.0, 2.0),
        (false, true) => (2.0, 1.0),
    };
    let drop = Shadow::new(Length::new(blur)?).with_offset(Point::new(0.0, down)?);
    painter.shadow_shape(content.rect, shape, drop, shadow);
    let selected = match (content.selected, is_dark(painter)) {
        (false, _) => 0.0,
        (true, true) => 0.4,
        (true, false) => 0.8,
    };
    let light = (0.5 * content.lit).max(selected);
    if light > 0.0 {
        let reach = if small { 5.0 } else { 9.0 };
        let glow = Shadow::new(Length::new(reach)?).with_spread(1.0)?;
        painter.shadow_shape(content.rect, shape, glow, accent.with_alpha(light)?);
    }
    Ok(())
}

fn body(
    painter: &mut Painter,
    view: View,
    content: &Content<'_>,
    shape: Shape,
    accent: Color,
) -> Result {
    let rect = content.rect;
    let base = painter.color(ColorRole::Background);
    let ink = painter.color(ColorRole::OnSurface);
    let dark = is_dark(painter);
    // A soft note has less of the color.
    let loud = 0.45 + 0.55 * f32::from(content.interval.level) / f32::from(LEVEL_MAX);
    let (upper, lower) = strength(dark, content.selected, content.lit);
    // No name needs to be read on a note, so it can be brighter than a lane's.
    let (upper, lower) = match view {
        View::Lanes => (upper, lower),
        View::Pitches => ((upper + 0.35) * loud, (lower + 0.3) * loud),
    };
    let fill = Gradient::linear(
        Point::new(0.0, rect.y())?,
        Point::new(0.0, rect.y() + rect.height())?,
        [
            (0.0, base.mix(accent, upper)?),
            (1.0, base.mix(accent, lower)?),
        ],
    )?;
    let border = match (content.selected, dark) {
        (true, true) => accent.mix(ink, 0.6)?,
        (true, false) => accent.mix(ink, 0.45)?,
        (false, true) => base.mix(accent, 0.6)?,
        (false, false) => accent,
    };
    let style = ShapeStyle::fill(fill).with_border(Length::new(1.0)?, border);
    painter.draw_shape(rect, shape, style)?;
    if rect.width() > 4.0 * RADIUS {
        // Reserve the rim on dense note rows for the current edit.
        // Paint before labels and miniatures so the shade stays behind them.
        if view == View::Lanes || content.selected || content.lifted {
            let rim = Shadow::new(Length::from(3)).with_offset(Point::new(0., -1.)?);
            painter.inner_shadow_shape(
                rect,
                shape,
                rim,
                painter.color(ColorRole::Shadow).scale_alpha(0.7)?,
            );
        }
        // Light from above catches the upper edge inside the border.
        let edge = Rect::new(
            rect.x() + RADIUS,
            rect.y() + 1.0,
            rect.width() - 2.0 * RADIUS,
            1.0,
        )?;
        let shine = Color::WHITE.with_alpha(if dark { 0.14 } else { 0.55 })?;
        painter.fill_rect(edge, shine);
    }

    if content.marked {
        // The open interval rests on a line of its own color.
        let line = Rect::new(
            rect.x() + 1.0,
            rect.y() + rect.height() - 4.0,
            rect.width() - 2.0,
            3.0,
        )?;
        painter.fill_shape(
            line,
            Shape::rounded(Length::new(1.5)?),
            accent.mix(ink, 0.45)?,
        )?;
    }

    let notes = content.interval.inner.as_ref().filter(|_| {
        view == View::Lanes
            && rect.height() >= PATTERN_HEIGHT
            && content.scale * BAR as f64 >= PATTERN_BAR
    });
    let drawn = notes.is_some();
    if let Some(sheet) = notes {
        // Dark on light and light on dark, between the accent and the text.
        let notes = accent
            .mix(ink, 0.35)?
            .with_alpha(0.55 + 0.35 * content.lit)?;
        painter.with_clip(rect, |painter| miniature(painter, content, sheet, notes))?;
    }
    let text = painter.text(&content.interval.label, None, TextStyle::Caption)?;
    let visible = content.visible;
    // At the visible left edge, but clear of where the view fades there.
    let cut = (visible.x() - rect.x()).clamp(0.0, 12.0);
    if text.size().width() + 10.0 + cut > visible.width() {
        return Ok(());
    }
    let room = if drawn { 18.0 } else { rect.height() };
    let y = rect.y() + (room - text.size().height()) / 2.0;
    text.paint(painter, Point::new(visible.x() + 5.0 + cut, y)?, ink)
}

/// The notes of an interval in little, as high as their range allows.
fn miniature(painter: &mut Painter, content: &Content<'_>, sheet: &Sheet, color: Color) -> Result {
    let (rect, visible) = (content.rect, content.visible);
    let (top, height) = (rect.y() + 18.0, rect.height() - 24.0);
    let length = content.end - content.start;
    let notes = || sheet.intervals.iter().filter(|note| note.start < length);
    let keys = || notes().map(|note| note.row.0);
    let (Some(low), Some(high)) = (keys().min(), keys().max()) else {
        return Ok(());
    };
    // A few notes close together stay close, in the middle.
    let span = (high - low).max(12) as f32;
    let middle = (high + low) as f32 / 2.0;
    let x = |tick: i64| content.origin + tick as f64 * content.scale;
    let (left, right) = (
        f64::from(visible.x()),
        f64::from(visible.x() + visible.width()),
    );
    for note in notes() {
        let (start, end) = (x(note.start), x(note.end.min(length)));
        if end < left || start > right {
            continue;
        }
        // A gap keeps repeated notes apart.
        let wide = (end.min(right) - start.max(left - 8.0) - 1.0).max(1.0);
        let part = 0.5 - (note.row.0 as f32 - middle) / span;
        let loud = f32::from(note.level) / f32::from(LEVEL_MAX);
        let place = Rect::new(
            start.max(left - 8.0) as f32,
            top + part * (height - 2.0),
            wide as f32,
            2.0,
        )?;
        painter.fill_rect(place, color.scale_alpha(0.4 + 0.6 * loud)?);
    }
    Ok(())
}
