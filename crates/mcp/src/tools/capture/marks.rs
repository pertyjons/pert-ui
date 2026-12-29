//! Draws numbered frames on an image.

use pert_ui::{FrameError, FrameImage};

/// `x, y, width, height` in the image's pixels.
type Area = [u32; 4];

/// Colours that white digits can be read on.
const COLORS: [[u8; 3]; 6] = [
    [215, 0, 95],
    [0, 105, 215],
    [0, 130, 65],
    [180, 75, 0],
    [140, 40, 220],
    [0, 125, 135],
];

/// The digits, three pixels wide and five high, a row in three bits.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

pub(super) struct Canvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    /// Pixels per logical pixel, across and down.
    scale: [f64; 2],
    /// The pixels of the window before the first one of the image.
    before: [f64; 2],
    /// The size of a digit's pixel, and the thickness of a frame.
    unit: u32,
    framed: Vec<(Area, u64)>,
}

impl Canvas {
    /// An image that begins at `corner` in the window's logical pixels.
    pub(super) fn new(image: &FrameImage, scale: [f64; 2], corner: [f32; 2]) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            rgba: image.pixels().to_vec(),
            scale,
            // An image begins with a whole pixel.
            before: [0, 1].map(|axis| (f64::from(corner[axis]) * scale[axis]).floor()),
            unit: ((2.0 * scale[0]).round() as u32).max(2),
            framed: Vec::new(),
        }
    }

    /// The part of the image that shows an area in the window's logical pixels.
    pub(super) fn place(&self, [x, y, width, height]: [f32; 4]) -> Area {
        // `as` keeps what is outside at the nearest edge.
        let edge = |value: f32, axis: usize, most: u32| {
            let pixel = (f64::from(value) * self.scale[axis]).round();
            ((pixel - self.before[axis]) as u32).min(most)
        };
        let across = |value| edge(value, 0, self.width);
        let down = |value| edge(value, 1, self.height);
        let (left, top) = (across(x), down(y));
        let (right, bottom) = (across(x + width), down(y + height));
        [left, top, right - left, bottom - top]
    }

    fn fill(&mut self, [x, y, width, height]: Area, color: [u8; 3]) {
        let right = x.saturating_add(width).min(self.width);
        for row in y..y.saturating_add(height).min(self.height) {
            for column in x..right {
                let at = (row as usize * self.width as usize + column as usize) * 4;
                self.rgba[at..at + 3].copy_from_slice(&color);
                self.rgba[at + 3] = u8::MAX;
            }
        }
    }

    pub(super) fn frame(&mut self, area: Area, number: u64) {
        let color = COLORS[self.framed.len() % COLORS.len()];
        let [x, y, width, height] = area;
        let (across, down) = (self.unit.min(width), self.unit.min(height));
        let (right, bottom) = (x + width, y + height);
        self.fill([x, y, width, down], color);
        self.fill([x, bottom - down, width, down], color);
        self.fill([x, y, across, height], color);
        self.fill([right - across, y, across, height], color);
        self.framed.push((area, number));
    }

    /// Writes the number of each frame, above it if there is room, and not over
    /// another number unless there is no other place.
    pub(super) fn label(&mut self) {
        let mut used: Vec<Area> = Vec::new();
        for (index, (area, number)) in std::mem::take(&mut self.framed).into_iter().enumerate() {
            let digits: Vec<_> = number.to_string().bytes().collect();
            let count = u32::try_from(digits.len()).unwrap_or(u32::MAX);
            let (width, height) = ((count * 4 + 1) * self.unit, 7 * self.unit);
            let [left, top, wide, high] = area;
            let (right, bottom) = (left + wide, top + high);
            let places = [
                (Some(left), top.checked_sub(height)),
                (Some(left), Some(bottom)),
                (right.checked_sub(width), top.checked_sub(height)),
                (right.checked_sub(width), Some(bottom)),
                (Some(right), Some(top)),
                (left.checked_sub(width), Some(top)),
                (Some(left), Some(top)),
            ];
            let inside = |[x, y, ..]: Area| x + width <= self.width && y + height <= self.height;
            let mut places = places
                .into_iter()
                .filter_map(|(x, y)| Some([x?, y?, width, height]))
                .filter(|&place| inside(place));
            let free = |place: &Area| !used.iter().any(|used| overlap(*used, *place));
            let place = places.clone().find(free).or_else(|| places.next_back());
            let place = place.unwrap_or([left, top, width, height]);
            used.push(place);
            self.fill(place, COLORS[index % COLORS.len()]);
            for (position, digit) in (0..).zip(digits) {
                let x = place[0] + (position * 4 + 1) * self.unit;
                self.digit(x, place[1] + self.unit, digit - b'0');
            }
        }
    }

    fn digit(&mut self, x: u32, y: u32, digit: u8) {
        for (row, bits) in (0..).zip(DIGITS[usize::from(digit)]) {
            for column in (0..3).filter(|column| bits & (0b100 >> column) != 0) {
                let (left, top) = (x + column * self.unit, y + row * self.unit);
                self.fill([left, top, self.unit, self.unit], [u8::MAX; 3]);
            }
        }
    }

    pub(super) fn finish(self) -> Result<FrameImage, FrameError> {
        FrameImage::new(self.width, self.height, self.rgba)
    }
}

fn overlap(one: Area, other: Area) -> bool {
    let apart = |start: usize| {
        let size = start + 2;
        one[start] + one[size] <= other[start] || other[start] + other[size] <= one[start]
    };
    !apart(0) && !apart(1)
}

#[cfg(test)]
mod tests;
