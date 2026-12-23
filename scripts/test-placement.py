#!/usr/bin/env python3
"""Require unit tests in their own files, never inside production source.

A `#[test]` function under `crates/*/src`, `apps/*/src` or `examples/*/src`
must live in a file that is compiled for tests only: one declared as
`#[cfg(test)] mod name;` (or `#[cfg(all(..., test, ...))]`), or a module below
such a file, and not also reached by an ordinary `mod name;`. Doctests and `#[cfg(test)]` helpers without tests are not affected.

Uses `ast-grep`, so comments, doctests and string literals never match. Runs
its self-test first. Exits 1 on a violation and 2 when the check cannot run.
"""

import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

# One argument of an attribute, with up to three levels of parentheses.
ARGUMENT = r"[^(),]+(\(([^()]|\(([^()]|\([^()]*\))*\))*\))?\s*,\s*"

RULES = r"""
id: test-function
language: rust
rule:
  kind: attribute_item
  regex: '^#\[\s*(cfg_attr\(\s*(ARGUMENT)+)?(\w+\s*::\s*)*test\b'
---
id: module
language: rust
rule:
  kind: mod_item
---
id: test-only-module
language: rust
rule:
  kind: mod_item
  follows:
    kind: attribute_item
    regex: '^#\[\s*cfg\(\s*(test\s*\)|all\(\s*(ARGUMENT)*test\s*[,)])'
    stopBy:
      not:
        kind: attribute_item
""".replace("ARGUMENT", ARGUMENT)


def scan(paths):
    """Every rule match under `paths`, grouped by file and rule."""
    run = subprocess.run(
        ["ast-grep", "scan", "--inline-rules", RULES, "--json=compact", *map(str, paths)],
        capture_output=True,
        text=True,
    )
    if run.returncode > 1 or run.stderr.strip():
        sys.exit(f"test-placement ERROR: ast-grep failed: {run.stderr.strip()}")
    files = {}
    for item in json.loads(run.stdout or "[]"):
        offsets = item["range"]["byteOffset"]
        match = (offsets["start"], offsets["end"], item["range"]["start"]["line"] + 1, item["text"])
        rules = files.setdefault(pathlib.Path(item["file"]), {})
        rules.setdefault(item["ruleId"], []).append(match)
    return files


def module_name(text):
    return re.search(r"\bmod\s+(?:r#)?(\w+)", text)[1]


def declared_files(path, rules, rule):
    """The files that `path` declares as `mod name;` in matches of `rule`."""
    is_root = path.name in ("lib.rs", "main.rs", "mod.rs") or path.parent.name == "bin"
    base = path.parent if is_root else path.with_suffix("")
    for start, end, _, text in rules.get(rule, []):
        if not text.rstrip().endswith(";"):
            continue
        # An enclosing inline module adds its name to the file's path.
        outer = sorted(m for m in rules.get("module", []) if m[0] < start and end < m[1])
        folder = base.joinpath(*(module_name(m[3]) for m in outer))
        name = module_name(text)
        yield folder / f"{name}.rs"
        yield folder / name / "mod.rs"


def violations(paths):
    files = scan(paths)
    declared = {f for p, r in files.items() for f in declared_files(p, r, "module")}
    # Follow ordinary declarations from the files nothing declares (crate roots).
    production = set()
    pending = [path for path in files if path not in declared]
    while pending:
        path = pending.pop()
        if path in production:
            continue
        production.add(path)
        rules = files.get(path, {})
        test_only = rules.get("test-only-module", [])
        ordinary = [m for m in rules.get("module", []) if m not in test_only]
        pending.extend(declared_files(path, {**rules, "ordinary": ordinary}, "ordinary"))
    return [
        (path, line)
        for path, rules in sorted(files.items())
        if path in production
        for _, _, line, _ in rules.get("test-function", [])
    ]


TEST = "#[test]\nfn works() {}\n"

# Each case is a source tree and the files expected to be reported.
CASES = {
    "inline module": ({"a.rs": f"#[cfg(test)]\nmod tests {{\n{TEST}}}\n"}, ["a.rs"]),
    "inline module with a combined cfg": (
        {"a.rs": f"#[cfg(all(test, unix))]\nmod tests {{\n{TEST}}}\n"},
        ["a.rs"],
    ),
    "nested inline module": (
        {"a.rs": f"mod png {{\n#[cfg(test)]\nmod tests {{\n{TEST}}}\n}}\n"},
        ["a.rs"],
    ),
    "function outside a module": ({"a.rs": TEST}, ["a.rs"]),
    "qualified test attribute": ({"a.rs": "#[tokio::test]\nasync fn works() {}\n"}, ["a.rs"]),
    "conditional test attribute": (
        {"a.rs": "#[cfg_attr(all(unix, test), test)]\nfn works() {}\n"},
        ["a.rs"],
    ),
    "conditional attribute that is not a test": (
        {"a.rs": "#[cfg_attr(all(unix, test), allow(dead_code))]\nfn helper() {}\n"},
        [],
    ),
    "file shared with production source": (
        {
            "lib.rs": "#[cfg(test)]\nmod shared;\n",
            "main.rs": "mod shared;\n",
            "shared.rs": f"mod more;\n{TEST}",
            "shared/more.rs": TEST,
        },
        ["shared/more.rs", "shared.rs"],
    ),
    "test module with the condition last": (
        {"a.rs": '#[cfg(all(unix, feature = "x", test))]\nmod tests;\n', "a/tests.rs": TEST},
        [],
    ),
    "test module excluded from tests": (
        {"a.rs": "#[cfg(all(unix, not(test)))]\nmod tests;\n", "a/tests.rs": TEST},
        ["a/tests.rs"],
    ),
    "file also compiled outside tests": (
        {"a.rs": '#[cfg(any(test, feature = "x"))]\nmod tests;\n', "a/tests.rs": TEST},
        ["a/tests.rs"],
    ),
    "file compiled only outside tests": (
        {"a.rs": "#[cfg(not(test))]\nmod tests;\n", "a/tests.rs": TEST},
        ["a/tests.rs"],
    ),
    "own files": (
        {
            "lib.rs": "#[cfg(test)]\nmod tests;\nmod a;\n",
            "tests.rs": f"mod more;\n{TEST}",
            "tests/more.rs": TEST,
            "a.rs": "#[cfg(all(test, unix))]\n#[allow(dead_code)]\nmod rich_tests;\n"
            "mod png {\n#[cfg(test)]\nmod tests;\n}\n",
            "a/rich_tests.rs": TEST,
            "a/png/tests.rs": TEST,
        },
        [],
    ),
    "helpers, doctests and strings": (
        {
            "a.rs": "#[cfg(test)]\nmod faults {\npub fn fail() {}\n}\n"
            '/// ```\n/// #[test]\n/// fn works() {}\n/// ```\npub const A: &str = "#[test]";\n'
        },
        [],
    ),
}


def self_test():
    with tempfile.TemporaryDirectory() as directory:
        for number, (name, (sources, expected)) in enumerate(CASES.items()):
            root = pathlib.Path(directory, str(number))
            for file, source in sources.items():
                path = root / file
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(source, encoding="utf-8")
            found = [str(path.relative_to(root)) for path, _ in violations([root])]
            if found != expected:
                print(f"test-placement SELF-TEST FAIL [{name}]: {found}", file=sys.stderr)
                sys.exit(2)


def main():
    self_test()
    sources = [p for top in ("crates", "apps", "examples") for p in sorted(ROOT.glob(f"{top}/*/src"))]
    if not sources:
        sys.exit("test-placement ERROR: found no source directories")
    found = violations(sources)
    for path, line in found:
        print(
            f"test-placement FAIL: {path.relative_to(ROOT)}:{line}: "
            "move this test to its own file (`#[cfg(test)] mod tests;`)",
            file=sys.stderr,
        )
    if found:
        sys.exit(1)
    print("test-placement: every unit test has its own file")


if __name__ == "__main__":
    main()
