//! The rules a component is checked against.

use super::{
    overlap::overlap_issues,
    subject::{GEOMETRY_TOLERANCE, Rect, Subject, Subjects},
};
use crate::{
    KeyCode, Modifiers, Orientation, OverlapPolicy, ShortcutScope, ValidationCode, ValidationIssue,
};
use std::collections::BTreeMap;

/// Minimum logical extent on each axis before [`ValidationCode::SmallHitArea`]
/// advises that an interactive target is cramped.
const MIN_HIT_TARGET: f64 = 12.0;

/// A length for a message: at most two decimals, without trailing zeros.
fn pixels(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The issues of every component, in no particular order.
pub(super) fn check(subjects: &Subjects<'_>) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    for subject in subjects.0.values() {
        check_values(subject, &mut issues);
        check_hit_area(subject, &mut issues);
        issues.extend(collapsed(subjects, subject));
        issues.extend(escapes_parent(subjects, subject));
        issues.extend(unbounded_collection(subjects, subject));
        issues.extend(exceeds_parent_height(subjects, subject));
        issues.extend(exceeds_slot(subjects, subject));
    }
    overlap_issues(subjects, &mut issues);
    check_shortcuts(subjects, &mut issues);
    issues
}

/// Values no component may report, whatever its layout.
fn check_values(subject: &Subject<'_>, issues: &mut Vec<ValidationIssue>) {
    let model = &subject.node.box_model;
    let any = |sides: Option<[f32; 4]>, invalid: fn(f32) -> bool| {
        sides.is_some_and(|sides| sides.into_iter().any(invalid))
    };
    let invalid_padding = any(model.padding, |side| !side.is_finite() || side < 0.0);
    let exceeding_padding = !invalid_padding
        && model
            .padding
            .zip(subject.bounds)
            .is_some_and(|(padding, rect)| {
                let [top, right, bottom, left] = padding.map(f64::from);
                top + bottom > rect.h || right + left > rect.w
            });
    for (found, code, message) in [
        (
            subject.border_box.is_some() && subject.bounds.is_none(),
            ValidationCode::InvalidBounds,
            "bounds must be finite with nonnegative width/height.",
        ),
        (
            subject.clip.is_some_and(|clip| Rect::new(clip).is_none()),
            ValidationCode::InvalidClip,
            "effective clip must be finite with nonnegative width/height.",
        ),
        (
            any(model.margin, |side| !side.is_finite()),
            ValidationCode::InvalidMargin,
            "margin must be finite; finite negative margins are allowed.",
        ),
        (
            invalid_padding,
            ValidationCode::InvalidPadding,
            "padding must be finite and nonnegative.",
        ),
        (
            exceeding_padding,
            ValidationCode::PaddingExceedsBounds,
            "padding exceeds the measured box and leaves negative content space.",
        ),
        (
            model
                .border
                .as_ref()
                .is_some_and(|border| !border.width.is_finite() || border.width < 0.0),
            ValidationCode::InvalidBorderWidth,
            "border width must be finite and nonnegative.",
        ),
    ] {
        if found {
            issues.push(subject.issue(code, message));
        }
    }
    let background = model.background.as_ref();
    let border = model.border.as_ref().map(|border| &border.paint);
    for (name, invalid) in [
        (
            "foreground",
            any(model.foreground, |channel| !(0. ..=1.).contains(&channel)),
        ),
        ("background", background.is_some_and(|paint| !paint.valid())),
        ("border", border.is_some_and(|paint| !paint.valid())),
    ] {
        if invalid {
            issues.push(subject.issue(
                ValidationCode::InvalidColor,
                format_args!("{name} must describe a valid paint with finite unit RGBA channels."),
            ));
        }
    }
    for binding in &subject.node.hints.shortcuts {
        if binding.action.trim().is_empty() {
            issues.push(subject.issue(
                ValidationCode::InvalidShortcut,
                "shortcut action description must not be empty.",
            ));
        }
    }
}

/// Whether an interactive component can be hit, and by whom it can be known.
fn check_hit_area(subject: &Subject<'_>, issues: &mut Vec<ValidationIssue>) {
    if !subject.node.visible || !subject.node.hints.interactive {
        return;
    }
    let Some(rect) = subject.bounds else {
        return;
    };
    if !rect.has_area() {
        issues.push(subject.issue(
            ValidationCode::EmptyHitArea,
            "visible interactive component has zero measured width or height.",
        ));
    }
    if subject.shown.is_none() {
        return;
    }
    if !subject.node.has_semantics {
        issues.push(subject.issue(
            ValidationCode::MissingSemanticRole,
            "visible interactive component reports no Semantics role; report ComponentDetails::semantics so tooling and tests can identify it.",
        ));
    }
    if rect.w < MIN_HIT_TARGET || rect.h < MIN_HIT_TARGET {
        // The message is constant (marker bounds carry the size), so that
        // dragging a resize does not log a new line per pixel.
        issues.push(subject.issue(
            ValidationCode::SmallHitArea,
            "visible interactive component has a hit area smaller than 12 logical pixels on at least one axis.",
        ));
    }
}

fn collapsed(subjects: &Subjects<'_>, subject: &Subject<'_>) -> Option<ValidationIssue> {
    let empty = subject.node.visible && subject.bounds.is_some_and(|rect| !rect.has_area());
    let shows_child = || {
        let mut others = subjects.0.values();
        others.any(|child| child.node.parent == Some(subject.id) && child.shown.is_some())
    };
    (empty && shows_child()).then(|| {
        subject.issue(
            ValidationCode::CollapsedParent,
            "has zero measured width or height but visible children; its layout must reserve their space.",
        )
    })
}

/// The parent that lays `subject` out in its window, with the area it has there.
fn parent_area<'a>(
    subjects: &'a Subjects<'a>,
    subject: &Subject<'_>,
) -> Option<(&'a Subject<'a>, Rect)> {
    let parent = subjects.parent(subject)?;
    let area = parent.bounds.filter(|rect| rect.has_area())?;
    (parent.node.visible && parent.node.window == subject.node.window).then_some((parent, area))
}

fn escapes_parent(subjects: &Subjects<'_>, subject: &Subject<'_>) -> Option<ValidationIssue> {
    if subject.node.hints.overlap == OverlapPolicy::Allow {
        return None;
    }
    let (parent, outer) = parent_area(subjects, subject)?;
    let inner = subject.shown?;
    let escapes = inner.x < outer.x - GEOMETRY_TOLERANCE
        || inner.y < outer.y - GEOMETRY_TOLERANCE
        || inner.right() > outer.right() + GEOMETRY_TOLERANCE
        || inner.bottom() > outer.bottom() + GEOMETRY_TOLERANCE;
    escapes.then(|| {
        subject.issue(
            ValidationCode::EscapesParent,
            format_args!(
                "visible bounds leave its parent {:?} without a clip; correct the parent's arrangement, clip its children, or allow an intentional overlay: report OverlapPolicy::Allow in the component's ComponentDetails::validation.",
                parent.node.key
            ),
        )
    })
}

fn unbounded_collection(subjects: &Subjects<'_>, subject: &Subject<'_>) -> Option<ValidationIssue> {
    let collection = subject.node.collection.filter(|collection| {
        collection.rows >= 100
            && collection.allocated > 0.0
            && collection.content <= collection.allocated + GEOMETRY_TOLERANCE
    })?;
    // Both in window coordinates, so a scaling ancestor cancels out.
    let along = |rect: Option<Rect>| {
        rect.map_or(0.0, |rect| {
            if collection.horizontal {
                rect.w
            } else {
                rect.h
            }
        })
    };
    let (shown, whole) = (along(subject.shown), along(subject.bounds));
    if !subject.node.visible || whole <= 0.0 || shown >= whole / 2.0 {
        return None;
    }
    let owner = subjects
        .parent(subject)
        .map_or(String::new(), |parent| format!(" in {:?}", parent.node.key));
    Some(subject.issue(
        ValidationCode::UnboundedCollection,
        format_args!(
            "this collection{owner} was given its whole content extent ({:.0} px), so it mounts all {} rows and cannot scroll itself, while only {:.0}% of it is visible; give it a bounded extent (a SplitPane pane, Tab::fixed, RegionLayout::fixed, View::fixed or a grown child of a bounded Column, or of a bounded Row for a horizontal collection) instead of a scrolling ancestor; see VirtualList's bounded extent.",
            collection.allocated,
            collection.rows,
            100.0 * shown / whole
        ),
    ))
}

/// A child that needs more than the fixed height its parent gives its children.
fn exceeds_parent_height(
    subjects: &Subjects<'_>,
    subject: &Subject<'_>,
) -> Option<ValidationIssue> {
    let (parent, outer) = parent_area(subjects, subject)?;
    let inner = subject.bounds?;
    if !subject.node.visible || !parent.node.hints.fixed_height {
        return None;
    }
    // The parent compresses or cuts its children to its height, so
    // the child's own measurement tells what it needed.
    let measured = subject.node.measured.map(|[_, height]| height);
    let measured = measured.filter(|height| height.is_finite());
    let height = measured.map_or(inner.h, |measured| inner.h.max(measured));
    let exceeds = inner.y + height > outer.bottom() + GEOMETRY_TOLERANCE
        || inner.y < outer.y - GEOMETRY_TOLERANCE;
    exceeds.then(|| {
        let mut issue = subject.issue(
            ValidationCode::ExceedsFixedHeight,
            format_args!(
                "measured {} px tall in {parent}, which gives its children a fixed {} px height, so it is compressed or cut off; give the parent more height, such as a taller Table row, or use smaller content",
                pixels(height),
                pixels(outer.h),
            ),
        );
        issue.components.push(parent.id);
        issue
    })
}

/// A component measured larger than the fixed slot its parent declared for it,
/// as a fixed-extent list does for its rows.
fn exceeds_slot(subjects: &Subjects<'_>, subject: &Subject<'_>) -> Option<ValidationIssue> {
    // Judged like the rest only with committed geometry in a measured window.
    subject.border_box.filter(|_| subject.node.visible)?;
    let (axis, slot) = subject.node.slot.filter(|(_, slot)| slot.is_finite())?;
    let [width, height] = subject.node.measured?;
    let (measured, code, extent, advice) = match axis {
        Orientation::Vertical => (
            height,
            ValidationCode::ExceedsFixedHeight,
            "tall",
            "give the rows more height, such as a larger list row extent",
        ),
        Orientation::Horizontal => (
            width,
            ValidationCode::ExceedsFixedWidth,
            "wide",
            "give the items more width, such as a larger list item extent",
        ),
    };
    if !measured.is_finite() || measured <= slot + GEOMETRY_TOLERANCE {
        return None;
    }
    let parent = subjects.parent(subject);
    let parent = parent.map_or("its parent".to_owned(), ToString::to_string);
    let mut issue = subject.issue(
        code,
        format_args!(
            "measured {} px {extent} in a fixed {} px slot of {parent}, so it is cut off; {advice}, or use smaller content",
            pixels(measured),
            pixels(slot),
        ),
    );
    issue.components.extend(subject.node.parent);
    Some(issue)
}

/// Bindings of one window that answer to the same keys at once.
fn check_shortcuts(subjects: &Subjects<'_>, issues: &mut Vec<ValidationIssue>) {
    type Chord = (u64, KeyCode, bool, bool, bool, bool);
    let mut chords: BTreeMap<Chord, Vec<(&Subject<'_>, &str)>> = BTreeMap::new();
    for subject in subjects.0.values().filter(|subject| subject.node.visible) {
        let node = subject.node;
        let active = node.hints.shortcuts.iter().filter(|binding| {
            binding.enabled && (binding.scope == ShortcutScope::Window || node.focused)
        });
        for binding in active {
            let Modifiers {
                shift,
                control,
                alt,
                super_key,
            } = binding.modifiers;
            let chord = (node.window, binding.key, shift, control, alt, super_key);
            let previous = chords.entry(chord).or_default();
            for (other, action) in previous.iter() {
                let mut components = vec![other.id, subject.id];
                components.dedup();
                issues.push(ValidationIssue {
                    code: ValidationCode::ShortcutConflict,
                    components,
                    message: format!(
                        "Shortcut {:?} {:?} is active for both {action:?} on {other} and {:?} on {subject}; change the binding or its active scope.",
                        binding.key, binding.modifiers, binding.action
                    ),
                });
            }
            previous.push((subject, &binding.action));
        }
    }
}
