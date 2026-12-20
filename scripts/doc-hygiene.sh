#!/usr/bin/env bash
# Documentation and governance hygiene guard.
#
# Checks:
# 1. Root AGENTS.md stays within its repository byte budget to prevent silent
#    client truncation and keep always-loaded instructions concise.
# 2. Every nested AGENTS.md has a sibling CLAUDE.md containing `@AGENTS.md`.
# 3. Relative markdown links, local image links and GitHub blob/main links in
#    tracked markdown and Rust doc comments resolve to existing paths and
#    GitHub-compatible heading anchors.
# 4. No tracked markdown or Rust doc comment links to git-ignored WISHLIST.md.
# 5. Top-level plan documents in plans/*.md carry a valid Status: header
#    (`Active`, `Draft`, `Handover`, `Superseded`, or `Done`) in the first 10 lines.
#
# Pass `--self-test` to run built-in regression checks for the parser and guards.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

mode="check"
if [ "${1:-}" = "--self-test" ]; then
    mode="self-test"
elif [ "$#" -gt 0 ]; then
    echo "Usage: scripts/doc-hygiene.sh [--self-test]" >&2
    exit 2
fi

python3 - "$root" "$mode" <<'EOF'
import pathlib
import re
import subprocess
import sys
import tempfile

root = pathlib.Path(sys.argv[1]).resolve()
mode = sys.argv[2]

MAX_AGENTS_BYTES = 16384
GITHUB_PREFIX = "https://github.com/pertyjons/pert-ui/blob/main/"
# Match inline links and images, including empty alt `![](img.png)` and optional titles `[a](b "t")`.
INLINE_LINK_RE = re.compile(
    r"!?\[[^\]]*\]\(([^)\s]+)(?:\s+(?:\"[^\"]*\"|'[^']*'))?\)"
)
REF_DEF_RE = re.compile(r"^\s*\[[^\]]+\]:\s*(\S+)", re.MULTILINE)
INLINE_CODE_RE = re.compile(r"(`+)[^`\n]+?\1")
FENCE_RE = re.compile(r"^\s*(`{3,}|~{3,})")
PLAN_STATUS_RE = re.compile(
    r"^(?:\*\*)?Status:\s*(Active|Draft|Handover|Superseded|Done)(?:$|\s|[.(,:—])"
)
WISHLIST_RE = re.compile(r"(^|/)WISHLIST\.md(#|$)")


def slugify(title: str) -> str:
    """GitHub-compatible heading slugifier.

    Keeps underscores (`foo_bar` -> `foo_bar`) and maps each space to `-`
    without collapsing multiple spaces left by removed punctuation
    (`Input & focus` -> `input--focus`).
    """
    s = title.strip().lower()
    # Unwrap markdown links in headings: [text](url) -> text
    s = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", s)
    # Strip backticks and emphasis markers, preserving underscores inside identifiers.
    s = re.sub(r"[`*~]", "", s)
    # Remove punctuation other than word chars (including `_`), spaces and `-`.
    s = re.sub(r"[^\w -]", "", s)
    return s.replace(" ", "-")


def strip_fenced_code(text: str) -> str:
    out = []
    fence_char = None
    fence_len = 0
    for line in text.splitlines():
        m = FENCE_RE.match(line)
        if m:
            marker = m.group(1)
            if fence_char is None:
                fence_char = marker[0]
                fence_len = len(marker)
                out.append("")
                continue
            elif marker[0] == fence_char and len(marker) >= fence_len and line.strip() == marker:
                fence_char = None
                fence_len = 0
                out.append("")
                continue
        out.append("" if fence_char is not None else line)
    return "\n".join(out)


def mask_inline_code(text: str) -> str:
    """Replace inline code spans with a non-empty placeholder `CODE`.

    Literal markdown examples inside backticks (e.g. `` `[a](missing.md)` ``)
    become `CODE` and do not false-positive, while backtick-wrapped link labels
    (e.g. `` [`WISHLIST.md`](WISHLIST.md) ``) become `[CODE](WISHLIST.md)` and
    are still validated.
    """
    return INLINE_CODE_RE.sub("CODE", text)


def extract_anchors(text: str) -> set[str]:
    anchors: set[str] = set()
    counts: dict[str, int] = {}
    for line in strip_fenced_code(text).splitlines():
        m = re.match(r"^#{1,6}\s+(.*?)\s*#*\s*$", line)
        if m:
            base = slugify(m.group(1))
            if base in counts:
                counts[base] += 1
                anchors.add(f"{base}-{counts[base]}")
            else:
                counts[base] = 0
                anchors.add(base)
    return anchors


def extract_markdown_links(text: str) -> list[str]:
    cleaned = mask_inline_code(strip_fenced_code(text))
    urls = [m.group(1) for m in INLINE_LINK_RE.finditer(cleaned)]
    urls.extend(m.group(1) for m in REF_DEF_RE.finditer(cleaned))
    return urls


def extract_rustdoc_links(text: str) -> list[str]:
    doc_lines = []
    for line in text.splitlines():
        stripped = line.lstrip()
        if stripped.startswith("///"):
            doc_lines.append(stripped[3:])
        elif stripped.startswith("//!"):
            doc_lines.append(stripped[3:])
    if not doc_lines:
        return []
    return extract_markdown_links("\n".join(doc_lines))


def check_repo(repo_root: pathlib.Path, files: list[pathlib.Path]) -> list[str]:
    errors: list[str] = []
    heading_cache: dict[pathlib.Path, set[str]] = {}

    def anchors_for(md_path: pathlib.Path) -> set[str]:
        md_path = md_path.resolve()
        if md_path not in heading_cache:
            heading_cache[md_path] = extract_anchors(
                md_path.read_text(encoding="utf-8", errors="replace")
            )
        return heading_cache[md_path]

    # 1. Root AGENTS.md size cap.
    agents_md = repo_root / "AGENTS.md"
    if not agents_md.is_file():
        errors.append("Missing root AGENTS.md")
    else:
        agents_size = agents_md.stat().st_size
        if agents_size > MAX_AGENTS_BYTES:
            errors.append(
                f"AGENTS.md is {agents_size} bytes (limit {MAX_AGENTS_BYTES}); "
                "move area-specific details to docs/ or nested AGENTS.md files."
            )

    # 2. Every AGENTS.md has a sibling CLAUDE.md importing `@AGENTS.md`.
    for p in files:
        if p.name == "AGENTS.md":
            claude_md = p.parent / "CLAUDE.md"
            rel = p.relative_to(repo_root)
            if not claude_md.is_file():
                errors.append(f"{rel}: missing sibling CLAUDE.md with '@AGENTS.md'")
            elif claude_md.read_text(encoding="utf-8").strip() != "@AGENTS.md":
                errors.append(
                    f"{claude_md.relative_to(repo_root)}: must contain only '@AGENTS.md'"
                )

    def check_target(
        src: pathlib.Path, raw_url: str, is_rustdoc: bool, wishlist_only: bool = False
    ) -> None:
        rel_src = src.relative_to(repo_root)
        url = raw_url.strip().strip("<>")
        if not url:
            return

        # Reject markdown links to git-ignored WISHLIST.md in all tracked files.
        if WISHLIST_RE.search(url):
            errors.append(
                f"{rel_src}: tracked file links to git-ignored WISHLIST.md ({url})"
            )
            return

        if wishlist_only:
            return

        if url.startswith(GITHUB_PREFIX):
            repo_rel = url[len(GITHUB_PREFIX):]
            path_part, _, anchor = repo_rel.partition("#")
            target = (repo_root / path_part).resolve()
        elif "://" in url or url.startswith("mailto:"):
            return
        elif is_rustdoc:
            # Bare targets like `crate::guide::state` or `Type::method` are
            # rustdoc intra-doc links verified by `broken_intra_doc_links`.
            if not ("/" in url or ".md" in url):
                return
            path_part, _, anchor = url.partition("#")
            target = (src.parent / path_part).resolve()
        else:
            path_part, _, anchor = url.partition("#")
            target = src.resolve() if not path_part else (src.parent / path_part).resolve()

        try:
            target.relative_to(repo_root)
        except ValueError:
            errors.append(f"{rel_src}: link escapes repository root ({url})")
            return

        if not target.exists():
            errors.append(f"{rel_src}: broken link target '{url}'")
            return

        if anchor and target.is_file() and target.suffix == ".md":
            if anchor not in anchors_for(target):
                errors.append(
                    f"{rel_src}: broken anchor '#{anchor}' in "
                    f"'{target.relative_to(repo_root)}' (from '{url}')"
                )

    # 3 & 4. Validate links in markdown and Rust doc comments.
    for p in files:
        rel = p.relative_to(repo_root)
        is_historical = rel.name == "CHANGELOG.md" or (
            len(rel.parts) >= 4
            and rel.parts[0] == "plans"
            and rel.parts[1] == "rendering"
            and "results" in rel.parts
        )

        if p.suffix == ".md":
            is_rustdoc_md = (
                len(rel.parts) >= 3 and rel.parts[0] == "crates" and rel.parts[2] == "src"
            )
            text = p.read_text(encoding="utf-8", errors="replace")
            for url in extract_markdown_links(text):
                check_target(p, url, is_rustdoc=is_rustdoc_md, wishlist_only=is_historical)
        elif p.suffix == ".rs":
            text = p.read_text(encoding="utf-8", errors="replace")
            for url in extract_rustdoc_links(text):
                check_target(p, url, is_rustdoc=True, wishlist_only=is_historical)

    # 5. Top-level plans/*.md must start with a valid lifecycle Status: token
    #    outside fenced code blocks.
    plans_dir = repo_root / "plans"
    if plans_dir.is_dir():
        for p in sorted(plans_dir.glob("*.md")):
            if p.name == "README.md":
                continue
            stripped = strip_fenced_code(p.read_text(encoding="utf-8", errors="replace"))
            head = stripped.splitlines()[:10]
            if not any(PLAN_STATUS_RE.match(line.strip()) for line in head):
                errors.append(
                    f"{p.relative_to(repo_root)}: missing valid "
                    "'Status: Active|Draft|Handover|Superseded|Done' line in first 10 lines"
                )

    return errors


def run_self_test() -> None:
    # Slugifier edge cases.
    assert slugify("Input & focus") == "input--focus", slugify("Input & focus")
    assert slugify("foo_bar and `baz_qux`") == "foo_bar-and-baz_qux"
    assert slugify("Drag & drop") == "drag--drop"
    assert slugify("API: v1.0") == "api-v10"

    # Inline-code link masking, titles, empty-alt images and tilde fences.
    sample = (
        "Literal example: `[ignored](missing.md)`.\n"
        "Real backtick link: [`Example`](real_missing.md).\n"
        'Titled wishlist bypass: [x](WISHLIST.md "details").\n'
        "Empty alt image: ![](missing.png).\n"
        "~~~\n"
        "[inside tilde fence](ignored_fence.md)\n"
        "~~~\n"
    )
    urls = extract_markdown_links(sample)
    assert "missing.md" not in urls, urls
    assert "ignored_fence.md" not in urls, urls
    assert "real_missing.md" in urls, urls
    assert "WISHLIST.md" in urls, urls
    assert "missing.png" in urls, urls

    # End-to-end fixture check in a temporary directory.
    with tempfile.TemporaryDirectory() as tmp:
        troot = pathlib.Path(tmp).resolve()
        (troot / "AGENTS.md").write_text("# Root\n")
        (troot / "CLAUDE.md").write_text("@AGENTS.md\n")
        (troot / "CHANGELOG.md").write_text(
            "Historical [old](gone.md) ok, but [bad](WISHLIST.md) fails.\n"
        )
        (troot / "sub").mkdir()
        (troot / "sub/AGENTS.md").write_text("# Sub without CLAUDE\n")
        (troot / "docs").mkdir()
        (troot / "docs/a.md").write_text("# Input & focus\n\n## foo_bar\n")
        (troot / "docs/b.md").write_text(
            "[ok](a.md#input--focus)\n"
            "[ok2](a.md#foo_bar)\n"
            "[bad_anchor](a.md#input-focus)\n"
            "[`broken`](nope.md)\n"
            '[titled](../WISHLIST.md "info")\n'
            "![](missing.png)\n"
        )
        (troot / "plans").mkdir()
        (troot / "plans/good.md").write_text("# Good\n\nStatus: Active (ok).\n")
        (troot / "plans/bad1.md").write_text("# Bad1\n\nStatus: reviewed yesterday.\n")
        (troot / "plans/bad2.md").write_text("# Bad2\n\nStatus: Active-invalid.\n")
        (troot / "plans/bad3.md").write_text("# Bad3\n\n```\nStatus: Active\n```\n")

        all_files = sorted(p for p in troot.rglob("*") if p.is_file())
        errs = check_repo(troot, all_files)
        joined = "\n".join(errs)
        assert "CHANGELOG.md: tracked file links to git-ignored WISHLIST.md" in joined, joined
        assert "gone.md" not in joined, joined
        assert "sub/AGENTS.md: missing sibling CLAUDE.md" in joined, joined
        assert "broken anchor '#input-focus'" in joined, joined
        assert "broken link target 'nope.md'" in joined, joined
        assert "docs/b.md: tracked file links to git-ignored WISHLIST.md" in joined, joined
        assert "broken link target 'missing.png'" in joined, joined
        assert "plans/bad1.md: missing valid" in joined, joined
        assert "plans/bad2.md: missing valid" in joined, joined
        assert "plans/bad3.md: missing valid" in joined, joined
        assert "plans/good.md" not in joined, joined
        assert len(errs) == 9, f"Expected 9 errors, got {len(errs)}:\n{joined}"

    print("doc-hygiene: self-test passed")


if mode == "self-test":
    run_self_test()
    sys.exit(0)

# Collect tracked + untracked non-ignored files with NUL separation.
raw = subprocess.check_output(
    ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
    cwd=root,
)
repo_files = []
for entry in raw.split(b"\0"):
    if not entry:
        continue
    p = root / entry.decode("utf-8", errors="surrogateescape")
    if p.is_file():
        repo_files.append(p)

errors = check_repo(root, repo_files)
if errors:
    for err in errors:
        print(f"doc-hygiene FAIL: {err}", file=sys.stderr)
    sys.exit(1)

agents_size = (root / "AGENTS.md").stat().st_size
print(
    f"doc-hygiene: passed (AGENTS.md={agents_size}/{MAX_AGENTS_BYTES} bytes, "
    f"checked {len(repo_files)} files)"
)
EOF
