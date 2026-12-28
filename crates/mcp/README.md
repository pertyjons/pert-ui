# pert-ui-mcp

An optional adapter that will let a Model Context Protocol (MCP) client inspect
and operate a pert-ui application. It is under construction, has no public items
and is not published. The [plan](../../plans/pert-ui-mcp.md) describes the work.

The adapter will serve stdio and open no port. Its tools will be separate from
the stdio server, so that an application can serve them over HTTP or another
transport with its own implementation.

[`tests/public_api.rs`](tests/public_api.rs) checks that the public API of
`pert-ui` is enough for the adapter.
