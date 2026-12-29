# Architecture and direction

This document records the project's scope, package boundaries and design decisions.
[Contracts](contracts.md) defines state and interaction rules,
[rendering and platform](rendering-platform.md) defines display behavior,
[verification](verification.md) records evidence, and the [manual](manual.md)
points to the guide that shows how to build applications. The public Rust API and its examples are
authoritative for exact constructors and errors.

## Product scope

pert-ui is an opinionated desktop and web GUI library with general widgets.
Applications provide content, stable identities, bindings and actions. The
library provides layout, standard interactions, visual defaults, invalidation,
scheduling and rendering. Application meaning stays in the host: the library
does not own an application data model, background processor or undo history.
Unit-specific formatting can be composed over general parameter APIs; base
controls do not encode application units.

The default facade starts a native application with operating-system typography
and a coherent dark or light theme. Normal applications need no renderer selection,
repaint timer, executor, theme file or cache key. A custom host can use the
runtime without native startup through the `host` module, whose
`HostIntegration` trait holds the methods only a host calls; [`pert-ui-web`](../crates/web/)
builds an experimental WebAssembly browser host (WebGPU with automatic CPU
fallback) on top of that contract (see [web-guide.md](web-guide.md)).
Accessibility adapters and plugin hosting are outside the current delivery.
Native support has been exercised on one Linux desktop configuration, and
browser presentation locally in Chrome and Firefox on Linux; the rest of the
[platform matrix](verification.md#native-evidence) still needs execution evidence.

## Package boundaries

| Package | Responsibility |
|---|---|
| `pert-ui-core` | Validated values and identities, parameter specifications, edit transitions and bounded live-data primitives. |
| `pert-ui-noto` | Optional standalone asset crate exporting the unmodified Noto Sans and Noto Sans Mono variable font bytes and SIL OFL 1.1 notices. It has no dependencies; neither `pert-ui-runtime` nor `pert-ui` depends on it at runtime. |
| `pert-ui-scene` | Backend-independent retained `DisplayList`, validated geometry, colors, analytic shapes, strokes, shadows, gradients, vector scenes, resources and `FrameImage` encoding. |
| `pert-ui-runtime` | UI-local state, retained component lifecycle, layout, input, scheduling, text, `Painter`, inspection, capture and testing driver. It has no window, GPU or OS-service dependency, exposes an OS-free `host::FontDiscovery` contract, and bundles only a minimal built-in subset of icon glyphs for standard `Icon` roles. |
| `pert-ui-system-fonts` | Optional operating-system font discovery adapter (`system_fonts()`) built on `pert-ui-runtime::host::FontDiscovery` and `fontique` (`fontconfig-dlopen` on Linux), with seek-based `.ttc`/`.otc` face extraction and in-memory pinning. Re-exported by `pert-ui` under the `system-fonts` feature (implied by `native`). |
| `pert-ui-widgets` | Built-in desktop widgets, layout containers and controllers, implemented on the public `pert-ui-runtime` component contract. |
| `pert-ui-wgpu` | GPU interpretation of `pert-ui-scene`'s public display list and an explicit backend interop boundary: surface-owning `Renderer` (`surface` feature on `wgpu` 31; Vulkan on Linux, DX12 on Windows, Metal on macOS, WebGPU on `wasm32`) and surface-free embedded `SceneShared`/`SceneRenderer` (`wgpu31` at crate root, plus an additive `v30` module on `wgpu` 30 under the `wgpu30` feature). |
| `pert-ui-cpu` | CPU interpretation of `pert-ui-scene`'s public display list into `FrameImage` pixels, for rendering and serving captures without a window or GPU. The facade's optional `cpu` feature exposes it headlessly; the `desktop-cpu` feature adds native window presentation through softbuffer (`App::software_rendering` when `desktop` is also enabled, or building `App` without wgpu when `default-features = false`). |
| `pert-ui` | Public facade re-exporting runtime and built-in widgets alongside native startup, platform event translation and optional image/SVG loaders. |
| `pert-ui-web` | Experimental WebAssembly browser host built on `HostIntegration`, presenting with `pert-ui-wgpu` (WebGPU) and automatically falling back to `pert-ui-cpu` over Canvas 2D. Kept in root `exclude` while web support matures. |
| `pert-ui-extras` | Optional specialized, domain-independent controls such as `Knob` and `Fader`. |
| `pert-ui-mcp` | Optional Model Context Protocol adapter, unpublished and under construction: tools that read and operate the interface, tools that the application adds, a stdio server for them behind the `stdio` feature, and an event loop without windows. Applications can serve the tools over a transport of their own. |

Keep broadly useful desktop widgets in the base library. A specialized control
belongs in extras when unrelated applications can share its behavior and supply
their own meaning. Domain-specific editors belong in the host. Applications add
extras as a direct dependency. No base package depends on it or re-exports it.
Extras uses only the public facade with default features disabled, leaving
presentation to the application. It shares the workspace version, theme,
interaction contracts and verification requirements. Extras owns its specific
measurements and defaults outside the base theme roles. Any missing extension
point must be useful to third-party components too.

The MCP adapter is the only package that knows a tooling protocol. It uses the
public facade with default features disabled, serves stdio and opens no port. Its
tools are separate from the stdio server, so that an application can serve them
over HTTP or another transport with its own implementation. No other library
package depends on it or re-exports it.

Dependencies point toward the core. Renderer and platform types stay behind
their boundaries; widgets draw through `Painter`. Public facade APIs use
pert-ui-owned types except the renderer crate's explicit interop boundary.
The gallery consumes both the facade and extras and includes a custom widget to exercise public
extension points.

![The pert-ui packages: applications can add pert-ui-extras and the unpublished pert-ui-mcp adapter alongside the pert-ui facade, the optional OS font discovery adapter (pert-ui-system-fonts) and the optional standalone font asset crate (pert-ui-noto); the facade depends on pert-ui-widgets, pert-ui-runtime and, through optional features, on pert-ui-system-fonts, pert-ui-wgpu and pert-ui-cpu; pert-ui-widgets depends on pert-ui-runtime; both renderers and the runtime depend on pert-ui-scene's DisplayList, and the runtime depends on pert-ui-core.](diagrams/packages.svg)

The diagrams in this document are hand-written SVG in [diagrams/](diagrams/).
Update them in the same change as the boundaries or flows they show.

## Retained component model

An `Element` describes a component with a sibling-scoped stable key. Mounting
creates a retained instance; a compatible keyed update reconciles its properties
without discarding local state. Changing structure is explicit work, not a
per-frame rebuild. Runtime owns identity, input and subscriptions. Unmounting
releases subscriptions and held actions. Hidden and fully clipped views suspend
presentation work; reveal refreshes stale dependencies.

Signals record reads during component work. A changed binding invalidates only
its readers. `Invalidation::Paint` re-records drawing without remeasuring;
`Invalidation::Layout` reruns measure and arrangement. The runtime retains text,
layout and drawing data that did not change. Animation and live sources request
shared deadlines only while visible and active. A settled application waits for
an input, state or operating-system event.

Components use a two-phase layout contract: `measure` reports a size within
constraints, and `arrange` places children. The renderer receives an ordered
display list with explicit clipping, not component callbacks. A custom widget
uses the same public lifecycle, `Painter` and event contexts as built-in widgets.

![One UI thread turns an event into a frame: the App translates the event, a
component writes state that invalidates its readers, a flush updates, measures
and arranges, paint records a DisplayList, the chosen presenter draws it, and the
event loop waits for the next event or deadline.](diagrams/frame-pipeline.svg)

## Ownership and failure rules

The UI runtime is owned by its UI thread. Worker results enter through bounded
or explicit UI delivery contracts. Local state, authoritative edits and lossy
telemetry are separate paths. A telemetry gap is observable; a committed edit or
terminal gesture outcome must not silently disappear. Callback-safe producer
endpoints have narrower guarantees than ordinary senders. Consult
[contracts](contracts/data-ownership.md#data-and-edit-ownership) before connecting a producer.

![Data paths and threads: a real-time producer publishes into a lossy series
drained on the UI thread, workers send owned values to a Mailbox, tooling queries
an InspectionService, and on the UI thread components read Signals and edit
Parameters whose application-owned host accepts or rejects the
edits.](diagrams/data-paths.svg)

Invalid external numbers and identities are rejected. Control-limit clamping is
used only where documented. Persisted workspace state has its own schema version
and remains separate from application project data. Failures are typed and
propagated; a fallback has defined behavior. Public examples compile without a
sibling checkout or application-specific dependency.

## Direction and limits

The implemented foundation includes native startup, standard controls,
virtualized collections, typed parameters, workspace capture and restore,
inspection, images, vector drawing and experimental retained native windows.
Further work is driven by measured responsibilities: stable visual identities,
more incremental renderer updates, selective parallel preparation and broader
native platform evidence. These are proposals until implemented and verified.
The [verification record](verification.md) separates current evidence from
outstanding checks; [TODO.md](../TODO.md) holds verified open deviations.

Before publication, package and isolated-consumer checks must show that the
facade, assets and documented examples work outside the workspace. An actual
registry publication requires a separate instruction.
