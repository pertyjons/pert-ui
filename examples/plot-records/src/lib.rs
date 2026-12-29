//! One chronological view, an independently sorted table and a shared selection.
#[cfg(feature = "native")]
use pert_ui::Viewport;
use pert_ui::{ApplicationError, prelude::*};
use pert_ui_extras::plot::{PlotData, PlotSeries, PlotSeriesId};
use std::{collections::HashMap, rc::Rc};

mod chart;
mod decoration;
#[cfg(feature = "native")]
mod dense;
#[cfg(feature = "native")]
mod linked;
#[cfg(feature = "native")]
mod session;

const HOURS: u32 = 48;
const RECENT_START: u32 = HOURS - 12;

fn failure(error: impl std::error::Error + Send + Sync + 'static) -> RuntimeError {
    ApplicationError::new(error).into()
}

#[derive(Clone)]
struct Reading {
    key: String,
    hour: u32,
    observed: i64,
    forecast: i64,
}

fn key(row: &Reading) -> String {
    row.key.clone()
}

struct Series {
    observed: PlotSeriesId,
    forecast: PlotSeriesId,
}

struct Snapshot {
    all: DataSource<Reading>,
    rows: DataSource<Reading>,
    positions: HashMap<String, usize>,
    data: PlotData,
    recent: bool,
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
    }
}

impl Snapshot {
    fn project(
        all: DataSource<Reading>,
        recent: bool,
        ids: &Series,
    ) -> Result<Rc<Self>, RuntimeError> {
        let positions = all.index_by(key)?;
        let rows = if recent {
            all.filtered(|r| r.hour >= RECENT_START)
        } else {
            all.clone()
        };
        let observed = PlotSeries::line_from(ids.observed.clone(), &rows, |r| {
            (f64::from(r.hour), r.observed as f64)
        })
        .map_err(failure)?;
        let forecast = PlotSeries::line_from(ids.forecast.clone(), &rows, |r| {
            (f64::from(r.hour), r.forecast as f64)
        })
        .map_err(failure)?;
        let data = PlotData::new([forecast, observed]).map_err(failure)?;
        Ok(Rc::new(Self {
            all,
            rows,
            positions,
            data,
            recent,
        }))
    }

    fn table_rows(&self, sort: Option<&TableSort>) -> TableSource {
        let rows = match sort {
            None => self.rows.clone(),
            Some(sort) => self
                .rows
                .sorted_by(sort.direction, |a, b| match sort.column.as_str() {
                    "observed" => a.observed.cmp(&b.observed),
                    "forecast" => a.forecast.cmp(&b.forecast),
                    _ => a.hour.cmp(&b.hour),
                }),
        };
        rows.table_rows(key, |r, column| {
            let text = match column {
                "hour" => format!("{} h", r.hour),
                "observed" => format!("{} °C", r.observed),
                "forecast" => format!("{} °C", r.forecast),
                _ => return None,
            };
            Some(Label::new(text).key("value"))
        })
    }
}

struct Model {
    ids: Series,
    current: Signal<Rc<Snapshot>>,
    table: TableController,
    list: ListController,
    only_selected: Signal<bool>,
}

impl Model {
    fn publish(&self, all: DataSource<Reading>, recent: bool) -> Result<(), RuntimeError> {
        let next = Snapshot::project(all, recent, &self.ids)?;
        self.table
            .set_source(next.table_rows(self.table.sort().get()?.as_ref()))?;
        self.current.set(next)
    }

    fn save(&self, row: &str, value: i64) -> Result<(), RuntimeError> {
        let old = self.current.get()?;
        let mut records: Vec<_> = old.all.iter().cloned().collect();
        let reading = old
            .positions
            .get(row)
            .and_then(|&i| records.get_mut(i))
            .ok_or_else(|| failure(std::io::Error::other("Missing reading")))?;
        reading.observed = value;
        self.publish(DataSource::new(records), old.recent)
    }

    fn sort(&self, order: &TableSort) -> Result<(), RuntimeError> {
        self.table
            .set_source(self.current.get()?.table_rows(Some(order)))?;
        self.table.set_sort(Some(order.clone()))
    }
}

fn panel(title: &str, description: &str, content: Element) -> Container {
    let heading = Column::new([
        Label::new(title).style(TextStyle::Heading).key("title"),
        Label::new(description)
            .style(TextStyle::Caption)
            .color_role(ColorRole::Muted)
            .key("description"),
    ])
    .gap(Length::from(2));
    Container::new(Column::new([heading.key("heading"), content.with_grow(1)]).key("content"))
        .padding(Length::from(12))
        .background_role(ColorRole::SurfaceContainer)
        .border_role(ColorRole::PanelBorder)
}

fn mount_inner(ui: &mut Runtime) -> Result<(WidgetId, Rc<Model>), RuntimeError> {
    let records = (0..HOURS)
        .map(|hour| {
            let phase = (f64::from(hour) - 8.) * std::f64::consts::TAU / 24.;
            let forecast = (17. + 6. * phase.sin()).round() as i64;
            Reading {
                key: format!("reading-{}", 1000 + hour * 13),
                hour,
                forecast,
                observed: forecast + i64::from(hour * 7 % 5) - 2,
            }
        })
        .collect::<Vec<_>>();
    let ids = Series {
        observed: PlotSeriesId::new(),
        forecast: PlotSeriesId::new(),
    };
    let initial = Snapshot::project(DataSource::new(records), false, &ids)?;
    let selection = ListSelection::new(ui, SelectionMode::Multiple);
    let table = TableController::new(
        ui,
        selection.clone(),
        [
            TableColumn::new("hour", "Hour").sortable(true),
            TableColumn::new("observed", "Observed")
                .sortable(true)
                .editable(true),
            TableColumn::new("forecast", "Forecast").sortable(true),
        ],
        initial.table_rows(None),
    )?;
    let model = Rc::new(Model {
        ids,
        current: ui.signal(initial.clone()),
        table,
        list: ListController::new(ui),
        only_selected: ui.signal(false),
    });
    let list_source = model.current.read_only().map(|view| {
        view.rows.list_rows(key, |r| {
            let fields = Row::new([
                Label::new(format!("Hour {:02}", r.hour))
                    .key("hour")
                    .with_grow(1),
                Label::new(format!("{:+} °C", r.observed - r.forecast)).key("difference"),
            ])
            .align(Align::Center);
            Container::new(
                Column::new([fields.key("fields")])
                    .justify(Justify::Center)
                    .key("row"),
            )
            .padding(Length::from(6))
        })
    })?;
    let list = VirtualList::new(list_source, 36.)?
        .controller(model.list.clone())
        .selection(selection);
    let sorting = model.clone();
    let editing = model.clone();
    let grid = Table::new(&model.table, 36.)?
        .on_sort(move |_, order| sorting.sort(order))
        .cell_editor(move |edit| {
            let row = edit.row().to_owned();
            let current = editing.current.get()?;
            let value = current
                .positions
                .get(&row)
                .and_then(|&i| current.all.get(i))
                .ok_or_else(|| failure(std::io::Error::other("Missing reading")))?
                .observed;
            let save = editing.clone();
            Ok(IntegerInput::new(edit.owner().signal(value))
                .range(0, 30)
                .map_err(failure)?
                .on_save(move |_, value| save.save(&row, value))
                .session(edit.session())
                .key("editor"))
        });
    let filter = model.clone();
    let controls = Row::new([
        Toggle::new(ui.signal(false), "Last 12 hours")
            .on_change(move |_, recent| filter.publish(filter.current.get()?.all.clone(), recent))
            .key("recent"),
        Toggle::new(model.only_selected.clone(), "Plot selected only").key("subset"),
    ])
    .gap(MetricRole::ItemGap);
    let help = "Select a point or row to highlight it in all views. Press Enter in Observed to edit (0–30 °C).";
    let content = Column::new([
        controls.key("options"),
        chart::Chart::new(model.clone(), initial)
            .key("chart")
            .with_label("Temperature by hour")
            .with_grow(1),
        Label::new(help).key("help"),
        Row::new([
            panel(
                "Hourly readings",
                "Table · Click a column heading to sort.",
                grid.key("table").with_label("Hourly readings"),
            )
            .key("readings")
            .with_grow(2),
            panel(
                "Forecast difference",
                "List · Always in hour order.",
                list.key("list").with_label("Differences"),
            )
            .key("differences")
            .with_grow(1),
        ])
        .align(Align::Stretch)
        .gap(MetricRole::SectionGap)
        .key("collections")
        .with_grow(1),
    ])
    .gap(MetricRole::ItemGap);
    let root = ui.mount_tree(
        Container::new(content.key("content"))
            .padding(Length::from(16))
            .key("root"),
    )?;
    Ok((root, model))
}

/// Mounted plot-records state kept alive for the lifetime of a host runtime.
pub struct MountedPlotRecords {
    _root: WidgetId,
    _model: Rc<Model>,
}

impl std::fmt::Debug for MountedPlotRecords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedPlotRecords").finish_non_exhaustive()
    }
}

/// Mounts the hourly temperature plot, editable table and list into `ui`.
///
/// # Errors
/// Returns a [`RuntimeError`] if creating the series, controllers or widget
/// tree fails.
pub fn mount(ui: &mut Runtime) -> Result<MountedPlotRecords, RuntimeError> {
    let (root, model) = mount_inner(ui)?;
    Ok(MountedPlotRecords {
        _root: root,
        _model: model,
    })
}

#[cfg(feature = "native")]
fn noto_runtime() -> Result<Runtime, Box<dyn std::error::Error>> {
    Ok(Runtime::with_fonts(pert_ui::FontSource::fixed(
        pert_ui::FontData::from_static(pert_ui_noto::SANS),
        pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
    )?))
}

/// Runs the native CLI entry point (`--dense`, `--linked`, `--frequency`,
/// `--headless` or desktop window).
///
/// # Errors
/// Returns an error if arguments conflict or running the session fails.
#[cfg(feature = "native")]
pub fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    enum Mode {
        Dense,
        Linked(linked::View),
    }
    let mut mode = None;
    let mut headless = false;
    for arg in std::env::args().skip(1) {
        let choice = match arg.as_str() {
            "--headless" => {
                headless = true;
                continue;
            }
            "--dense" => Mode::Dense,
            "--linked" => Mode::Linked(linked::View::Comparison),
            "--frequency" => Mode::Linked(linked::View::Frequency),
            _ => continue,
        };
        if mode.replace(choice).is_some() {
            return Err("Choose only one of --dense, --linked and --frequency".into());
        }
    }
    match mode {
        Some(Mode::Dense) => dense::run(headless),
        Some(Mode::Linked(view)) => linked::run(view, headless),
        None if headless => session::run(),
        None => {
            App::new("Hourly temperature", |ui| Ok(mount_inner(ui)?))
                .size(Size::from([920, 720]))?
                .run()?;
            Ok(())
        }
    }
}
