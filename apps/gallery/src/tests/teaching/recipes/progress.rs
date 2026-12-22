// Generated from the workbenches; see tests/teaching.rs.
#![allow(dead_code, unused_imports, unused_variables)]
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;

fn progress_0(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Idle);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_1(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Indeterminate);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_2(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(0, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_3(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(1, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_4(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(2, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_5(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(3, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_6(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(4, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_7(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(5, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_8(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(6, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_9(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(7, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_10(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::of(8, 8));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_11(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Succeeded);
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_12(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(0, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_13(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(1, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_14(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(2, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_15(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(3, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_16(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(4, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_17(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(5, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_18(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(6, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_19(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(7, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_20(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Failed(ProgressStatus::of(8, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_21(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(0, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_22(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(1, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_23(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(2, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_24(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(3, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_25(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(4, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_26(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(5, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_27(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(6, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_28(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(7, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

fn progress_29(ui: &mut Runtime) -> Result<Element, AppError> {
let element = {
let status = ui.signal(ProgressStatus::Cancelled(ProgressStatus::of(8, 8).fraction()));
ProgressBar::bound(&status)
    .key("export")
    .with_label("Export")
};
Ok(element)
}

pub(super) const ALL: &[(&str, super::Build)] = &[
("progress_0", progress_0),
("progress_1", progress_1),
("progress_2", progress_2),
("progress_3", progress_3),
("progress_4", progress_4),
("progress_5", progress_5),
("progress_6", progress_6),
("progress_7", progress_7),
("progress_8", progress_8),
("progress_9", progress_9),
("progress_10", progress_10),
("progress_11", progress_11),
("progress_12", progress_12),
("progress_13", progress_13),
("progress_14", progress_14),
("progress_15", progress_15),
("progress_16", progress_16),
("progress_17", progress_17),
("progress_18", progress_18),
("progress_19", progress_19),
("progress_20", progress_20),
("progress_21", progress_21),
("progress_22", progress_22),
("progress_23", progress_23),
("progress_24", progress_24),
("progress_25", progress_25),
("progress_26", progress_26),
("progress_27", progress_27),
("progress_28", progress_28),
("progress_29", progress_29),
];
