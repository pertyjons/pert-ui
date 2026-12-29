//! The gallery as an MCP server on standard input and output, in a window or
//! without one. Only the protocol is written to standard output.
use crate::{MountedGallery, catalogue, noto_fonts, reveal_page};
use pert_ui::{ApplicationError, Runtime, Viewport, WidgetId, host::HostIntegration};
use pert_ui_mcp::{
    ApplicationTool, HostKind, OnDisconnect, StdioServer, ToolGrants, ToolHost, ToolOptions,
    run_headless, serve_stdio,
};
use serde_json::json;
use std::{error::Error, ffi::OsString, process::ExitCode};

const USAGE: &str = "\
usage: pert-ui-gallery-mcp [--page KEY] [--size WIDTHxHEIGHT]

Runs the component gallery without a window for the MCP client that started it,
with the Noto fonts and CPU rendering.

  --page KEY            open a page, e.g. gradients
  --size WIDTHxHEIGHT   the size of the interface (default 1280x800)
  --help                print this help";

/// Tells which pages there are, without opening them.
fn list_pages() -> ApplicationTool {
    let description = "\
Lists the gallery's pages: the key that opens a page, the title, the category, \
what the page is for and the components it shows.";
    ApplicationTool::new("gallery_pages", description, |_, _| {
        let pages = catalogue::pages().map(|(category, page)| {
            json!({
                "key": page.key,
                "title": page.title,
                "category": category.title,
                "purpose": page.purpose,
                "components": page.components,
            })
        });
        Ok(json!({ "pages": pages.collect::<Vec<_>>() }))
    })
    .read_only(true)
}

/// Opens a page of the gallery mounted at `root`. The history that Back and
/// Forward follow does not count it as a visit.
fn show_page(root: WidgetId) -> ApplicationTool {
    let description = "\
Opens a page without adding a history entry. `gallery_pages` lists the keys. \
In the desktop app, a detached page stays in its own window. \
Use `ui_inspect` afterwards to see what the page holds.";
    let schema = json!({
        "type": "object",
        "properties": { "page": { "type": "string", "description": "The key of the page." } },
        "required": ["page"],
        "additionalProperties": false,
    });
    ApplicationTool::new("gallery_open_page", description, move |ui, arguments| {
        let refused = |message: &str| ApplicationError::from(message);
        let key = arguments["page"].as_str();
        let key = key.ok_or_else(|| refused("`page` must be the key of a page"))?;
        let (category, page) = catalogue::by_key(key)
            .ok_or_else(|| refused("there is no page with that key; `gallery_pages` lists them"))?;
        if !reveal_page(ui, &root, category, page).map_err(ApplicationError::new)? {
            return Err(refused("the page cannot be shown now; a dialog may be open").into());
        }
        Ok(json!({ "page": page.key, "title": page.title }))
    })
    .input_schema(schema)
}

/// Offers the mounted gallery to the client. What it shows is made up, so
/// everything is granted.
fn serve(
    ui: &mut Runtime,
    root: &WidgetId,
    kind: HostKind,
) -> Result<(ToolHost, StdioServer), Box<dyn Error>> {
    let grants = ToolGrants::new().images(true).input(true);
    let options = ToolOptions::new("pert-ui component gallery", kind).grants(grants);
    let host = ToolHost::attach(ui, root, options)?;
    host.add_tool(list_pages())?;
    host.add_tool(show_page(root.clone()))?;
    let server = serve_stdio(&host.client(), grants, OnDisconnect::CloseApplication)?;
    Ok((host, server))
}

#[cfg(feature = "native")]
type Attach = Box<dyn FnOnce(&mut Runtime, &WidgetId) -> Result<(), pert_ui::ApplicationError>>;

/// Runs the gallery with `run`, which opens it in a window and calls what it is
/// given once the gallery is mounted.
#[cfg(feature = "native")]
pub(crate) fn serve_native(
    run: impl FnOnce(Attach) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    use std::{cell::RefCell, rc::Rc};
    let server = Rc::new(RefCell::new(None));
    let started = server.clone();
    let result = run(Box::new(move |ui, root| {
        let (host, server) = serve(ui, root, HostKind::Native)
            .map_err(|error| pert_ui::ApplicationError::from(error.to_string().as_str()))?;
        ui.keep_alive(host);
        started.replace(Some(server));
        Ok(())
    }));
    // The runtime is gone and the host with it, so the server has been told.
    let server = server.take().map_or(Ok(()), StdioServer::join);
    result?;
    Ok(server?)
}

#[derive(Debug, PartialEq)]
struct Options {
    page: Option<String>,
    size: (f32, f32),
}

/// Reads the arguments after the program name; `None` asks for help.
fn options(arguments: impl IntoIterator<Item = OsString>) -> Result<Option<Options>, String> {
    let (mut page, mut size) = (None, None);
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        let mut value = |what: &str| {
            let value = arguments.next().and_then(|value| value.into_string().ok());
            let value = value.filter(|value| !value.is_empty() && !value.starts_with("--"));
            value.ok_or_else(|| format!("{what} is missing"))
        };
        match argument.to_str() {
            Some("--help" | "-h") => return Ok(None),
            Some("--page") if page.is_none() => page = Some(value("the page")?),
            Some("--size") if size.is_none() => {
                let text = value("the size")?;
                let parsed = text.split_once('x').and_then(|(width, height)| {
                    let side = |text: &str| text.parse::<u16>().ok().filter(|side| *side > 0);
                    Some((f32::from(side(width)?), f32::from(side(height)?)))
                });
                size = Some(parsed.ok_or("--size needs a size such as 1280x800")?);
            }
            Some("--page" | "--size") => return Err(format!("{argument:?} is given twice")),
            _ => return Err(format!("unknown argument {argument:?}")),
        }
    }
    Ok(Some(Options {
        page,
        size: size.unwrap_or((1280.0, 800.0)),
    }))
}

fn run(options: &Options) -> Result<(), Box<dyn Error>> {
    let mut ui = Runtime::with_fonts(noto_fonts());
    ui.set_viewport(Viewport::new(options.size.0, options.size.1, 1.0)?)?;
    let gallery = MountedGallery::mount_for_host(&mut ui, None, false)?;
    if let Some(page) = &options.page
        && !gallery.open_page(&mut ui, page)?
    {
        return Err(format!("there is no page {page}").into());
    }
    let (host, server) = serve(&mut ui, gallery.root(), HostKind::Headless)?;
    let result = run_headless(&mut ui, &host);
    drop(host);
    let served = server.join();
    ui.shutdown();
    let failures = ui.take_shutdown_errors();
    let produced = gallery.producer.join();
    result?;
    served?;
    produced?;
    failures
        .into_iter()
        .next()
        .map_or(Ok(()), |error| Err(error.into()))
}

pub(crate) fn run_cli() -> ExitCode {
    let options = match options(std::env::args_os().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("pert-ui-gallery-mcp: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pert-ui-gallery-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
