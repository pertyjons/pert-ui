#!/usr/bin/env bash
# Documentation and governance hygiene guard.
#
# Checks:
# 1. Root AGENTS.md stays within its byte budget so agent harnesses do not
#    silently truncate root instructions.
# 2. Relative markdown links and GitHub blob/main links in tracked markdown
#    and Rust doc comments resolve to existing paths and heading anchors.
# 3. No tracked file contains a markdown link to the git-ignored WISHLIST.md.
# 4. Top-level plan documents in plans/*.md carry a Status: header near the top.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

python3 - "$root" <<'EOF'
import pathlib
import re
import subprocess
import sys

root = pathlib.Path(sys.argv[1]).resolve()
errors: list[str] = []

# 1. Root AGENTS.md size cap (keeps clear headroom under ~24 KB client limits).
MAX_AGENTS_BYTES = 16384
agents_md = root / "AGENTS.md"
agents_size = agents_md.stat().st_size
if agents_size > MAX_AGENTS_BYTES:
    errors.append(
        f"AGENTS.md is {agents_size} bytes (limit {MAX_AGENTS_BYTES}); "
        "move area-specific details to docs/ or nested AGENTS.md files."
    )

# Collect tracked files (plus any new untracked non-ignored files in working tree).
def list_repo_files() -> list[pathlib.Path]:
    out = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=root,
        text=True,
    )
    files = []
    for rel in out.splitlines():
        p = root / rel
        if p.is_file():
            files.append(p)
    return files

repo_files = list_repo_files()

# GitHub-compatible heading anchor slugifier with duplicate suffixing (-1, -2, ...).
heading_cache: dict[pathlib.Path, set[str]] = {}

def slugify(title: str) -> str:
    s = title.strip().lower()
    s = re.sub(r"[`*_~]", "", s)
    # Strip markdown links in headings: [text](url) -> text
    s = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", s)
    s = re.sub(r"[^\w\s-]", "", s)
    s = re.sub(r"\s+", "-", s)
    return s

def anchors_for(md_path: pathlib.Path) -> set[str]:
    md_path = md_path.resolve()
    if md_path in heading_cache:
        return heading_cache[md_path]
    anchors: set[str] = set()
    counts: dict[str, int] = {}
    in_fence = False
    for line in md_path.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.lstrip().startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        m = re.match(r"^#{1,6}\s+(.*?)\s*#*\s*$", line)
        if m:
            base = slugify(m.group(1))
            if base in counts:
                counts[base] += 1
                anchors.add(f"{base}-{counts[base]}")
            else:
                counts[base] = 0
                anchors.add(base)
    heading_cache[md_path] = anchors
    return anchors

def strip_fenced_code(text: str) -> str:
    out = []
    in_fence = False
    for line in text.splitlines():
        if line.lstrip().startswith("```"):
            in_fence = not in_fence
            out.append("")
            continue
        out.append("" if in_fence else line)
    return "\n".join(out)

GITHUB_PREFIX = "https://github.com/pertyjons/pert-ui/blob/main/"
INLINE_LINK_RE = re.compile(r"(?<!!)\[[^\]]+\]\(([^)\s]+)\)")
REF_DEF_RE = re.compile(r"^\s*\[[^\]]+\]:\s*(\S+)", re.MULTILINE)

def check_target(src: pathlib.Path, raw_url: str, is_rustdoc: bool) -> None:
    rel_src = src.relative_to(root)
    url = raw_url.strip().strip("<>")
    if not url:
        return

    # Reject markdown links to git-ignored WISHLIST.md in any tracked file.
    if re.search(r"(^|/)WISHLIST\.md(#|$)", url):
        errors.append(f"{rel_src}: tracked file links to git-ignored WISHLIST.md ({url})")
        return

    if url.startswith(GITHUB_PREFIX):
        repo_rel = url[len(GITHUB_PREFIX):]
        path_part, _, anchor = repo_rel.partition("#")
        target = (root / path_part).resolve()
    elif "://" in url or url.startswith("mailto:"):
        return
    elif is_rustdoc:
        # In Rust doc comments and `include_str!` rustdoc guides, bare targets
        # like `crate::guide::state` or `Type::method` are intra-doc links
        # verified by rustdoc (`broken_intra_doc_links = "deny"`). Still check
        # explicit relative file paths (containing `/` or `.md`).
        if not ("/" in url or ".md" in url):
            return
        path_part, _, anchor = url.partition("#")
        target = (src.parent / path_part).resolve()
    else:
        path_part, _, anchor = url.partition("#")
        if not path_part:
            target = src.resolve()
        else:
            target = (src.parent / path_part).resolve()

    try:
        target.relative_to(root)
    except ValueError:
        errors.append(f"{rel_src}: link escapes repository root ({url})")
        return

    if not target.exists():
        errors.append(f"{rel_src}: broken link target '{url}'")
        return

    if anchor and target.is_file() and target.suffix == ".md":
        if anchor not in anchors_for(target):
            errors.append(
                f"{rel_src}: broken anchor '#{anchor}' in '{target.relative_to(root)}' (from '{url}')"
            )

# 2 & 3. Check markdown links in tracked .md and .rs files.
# Skip historical CHANGELOG.md and raw probe result dumps under plans/rendering/*/results/.
for p in repo_files:
    rel = p.relative_to(root)
    if rel.name == "CHANGELOG.md":
        continue
    if len(rel.parts) >= 4 and rel.parts[0] == "plans" and rel.parts[1] == "rendering" and "results" in rel.parts:
        continue

    if p.suffix == ".md":
        is_rustdoc_md = len(rel.parts) >= 3 and rel.parts[0] == "crates" and rel.parts[2] == "src"
        body = strip_fenced_code(p.read_text(encoding="utf-8", errors="replace"))
        # Strip inline code spans so template examples like `[text](path)` in backticks don't false-positive.
        body = re.sub(r"`[^`\n]+`", "", body)
        for m in INLINE_LINK_RE.finditer(body):
            check_target(p, m.group(1), is_rustdoc=is_rustdoc_md)
        for m in REF_DEF_RE.finditer(body):
            check_target(p, m.group(1), is_rustdoc=is_rustdoc_md)
    elif p.suffix == ".rs":
        text = p.read_text(encoding="utf-8", errors="replace")
        # Inspect doc comment lines only (`///` and `//!`).
        doc_lines = []
        for line in text.splitlines():
            stripped = line.lstrip()
            if stripped.startswith("///"):
                doc_lines.append(stripped[3:])
            elif stripped.startswith("//!"):
                doc_lines.append(stripped[3:])
        if not doc_lines:
            continue
        doc_text = strip_fenced_code("\n".join(doc_lines))
        doc_text = re.sub(r"`[^`\n]+`", "", doc_text)
        for m in INLINE_LINK_RE.finditer(doc_text):
            check_target(p, m.group(1), is_rustdoc=True)
        for m in REF_DEF_RE.finditer(doc_text):
            check_target(p, m.group(1), is_rustdoc=True)

# 4. Top-level plans/*.md must carry a `Status:` line in the first 10 lines.
plans_dir = root / "plans"
if plans_dir.is_dir():
    for p in sorted(plans_dir.glob("*.md")):
        if p.name == "README.md":
            continue
        head = p.read_text(encoding="utf-8", errors="replace").splitlines()[:10]
        if not any(re.match(r"^(?:\*\*)?Status:", line.strip()) for line in head):
            errors.append(
                f"{p.relative_to(root)}: missing 'Status:' line in the first 10 lines"
            )

if errors:
    for err in errors:
        print(f"doc-hygiene FAIL: {err}", file=sys.stderr)
    sys.exit(1)

print(
    f"doc-hygiene: passed (AGENTS.md={agents_size}/{MAX_AGENTS_BYTES} bytes, "
    f"checked {len(repo_files)} files)"
)
EOF
