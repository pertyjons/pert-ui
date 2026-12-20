# Plans

Working plans, design evaluations and handovers live here. Historical completed
standalone plans move to [`archive/`](archive/) once their results are captured
in the codebase and [`docs/`](../docs/).

## Lifecycle convention

Every top-level plan file in `plans/*.md` carries a `Status:` line near the top
of the file (checked by `scripts/doc-hygiene.sh`):

- `Active` — ongoing plan with open slices.
- `Draft` — proposal not yet approved or implemented.
- `Handover` — session transfer note summarizing completed steps, evidence and
  next work.
- `Superseded` — input proposal or earlier plan tracked elsewhere (names the
  current document).
- `Done` — completed plan or evaluation; move standalone finished files into
  [`archive/`](archive/) so active work stays scannable.

Reference kits and probe studies with embedded scripts (such as
[`usability/`](usability/) and [`rendering/`](rendering/)) keep their directory
paths so probe commands remain reproducible.
