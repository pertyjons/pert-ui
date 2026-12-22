#!/usr/bin/env bash
# Structural consistency guard for pert-ui-runtime component modules.
#
# Checks that built-in components keep using the shared primitives
# (`ControlBox`, `Painter::focus_ring`, paired `ColorRole::OnButton`, and
# `Shadow::POPUP`/`DIALOG`) rather than introducing new raw metric
# arithmetic, unpaired `OnButton` usage, ad-hoc focus strokes or custom shadow
# literals outside the explicit allowlists below.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if ! command -v ast-grep >/dev/null 2>&1; then
    echo "scripts/consistency-guard.sh: ast-grep is not installed" >&2
    exit 1
fi

scene_src="crates/pert-ui-scene/src"
runtime_src="crates/pert-ui-runtime/src"
widgets_src="crates/pert-ui-widgets/src"
extras_src="crates/pert-ui-extras/src"
srcs=("$scene_src" "$runtime_src" "$widgets_src" "$extras_src")
wgpu_src="crates/pert-ui-wgpu/src"
cpu_src="crates/pert-ui-cpu/src"
no_sys_font_srcs=("$runtime_src" "$wgpu_src" "$cpu_src")
status=0
err_file="$(mktemp)"
selftest_dir="$(mktemp -d)"
trap 'rm -f "$err_file"; rm -rf "$selftest_dir"' EXIT

# run_pattern <ast-grep-pattern>
# Prints matching files; fails immediately if ast-grep reports an error
# (exit code > 1 or non-empty stderr). Exit code 1 with empty stderr means
# zero matches.
run_pattern() {
    local pattern="$1"
    local out rc
    : >"$err_file"
    set +e
    out="$(ast-grep run --lang rust --pattern "$pattern" --files-with-matches "${srcs[@]}" 2>"$err_file")"
    rc=$?
    set -e
    if [ "$rc" -gt 1 ] || [ -s "$err_file" ]; then
        echo "consistency-guard ERROR running pattern '$pattern' (rc=$rc):" >&2
        cat "$err_file" >&2
        exit 2
    fi
    printf '%s\n' "$out"
}

# check_allowlist <rule-name> <pattern-count> <patterns...> -- <allowed-files...>
check_allowlist() {
    local name="$1"
    shift
    local patterns=()
    while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do
        patterns+=("$1")
        shift
    done
    shift # consume --
    local allowed=("$@")

    local all_matches=""
    for pattern in "${patterns[@]}"; do
        local m
        m="$(run_pattern "$pattern")"
        if [ -n "$m" ]; then
            all_matches="${all_matches}${m}"$'\n'
        fi
    done

    local unique_matches
    unique_matches="$(printf '%s' "$all_matches" | sort -u)"
    [ -z "$unique_matches" ] && return 0

    while IFS= read -r file; do
        [ -z "$file" ] && continue
        local ok=0
        for allow in "${allowed[@]}"; do
            if [ "$file" = "$allow" ]; then
                ok=1
                break
            fi
        done
        if [ "$ok" -eq 0 ]; then
            echo "consistency-guard FAIL [$name]: unexpected match in $file" >&2
            status=1
        fi
    done <<< "$unique_matches"
}

# 1. No new two-sided ControlPaddingY height arithmetic outside ControlBox and
#    OptionList's wrapped caption footer.
check_allowlist \
    "raw-control-padding-y-height" \
    '2.0 * $C.metric(MetricRole::ControlPaddingY)' \
    '$C.metric(MetricRole::ControlPaddingY) * 2.0' \
    -- \
    "$runtime_src/painting/control_box.rs" \
    "$widgets_src/overlays/option_list.rs"

# 2. No new direct FocusRing references outside the shared focus primitives,
#    border-replacing controls, thin divider marks and theme table.
check_allowlist \
    "raw-focus-ring" \
    'ColorRole::FocusRing' \
    'crate::ColorRole::FocusRing' \
    -- \
    "$runtime_src/painting/shapes.rs" \
    "$runtime_src/painting/shapes/tests.rs" \
    "$widgets_src/shared/chrome.rs" \
    "$widgets_src/controls/link.rs" \
    "$widgets_src/controls/chip.rs" \
    "$widgets_src/controls/select/paint_failure_tests.rs" \
    "$widgets_src/layout/split.rs" \
    "$widgets_src/windows/tool_windows/divider.rs" \
    "$widgets_src/collections/property_grid.rs" \
    "$runtime_src/theme/palette.rs"

# Inner contrast strokes are opt-in artwork. Shared controls and examples
# must never add one, even when the background resembles the focus color.
check_focus_outline() {
    local srcs=("$widgets_src" "$extras_src" "apps/gallery/src" "examples")
    check_allowlist "single-focus-outline" \
        '$P.focus_contrast($$$)' '$P.focus_contrast_on($$$)' \
        --
    srcs=("$widgets_src" "$extras_src")
    check_allowlist "no-inner-focus-color" \
        'ColorRole::FocusRingContrast' 'crate::ColorRole::FocusRingContrast' --
}
check_focus_outline

# 3. No new OnButton references outside button/trigger/hover-button controls,
#    ControlState and the theme table.
check_allowlist \
    "paired-on-button" \
    'ColorRole::OnButton' \
    'crate::ColorRole::OnButton' \
    -- \
    "$runtime_src/painting/control_box.rs" \
    "$widgets_src/overlays/notifications.rs" \
    "$widgets_src/controls/select/anchor.rs" \
    "$widgets_src/controls/multi_select.rs" \
    "$widgets_src/text/text_fields/view.rs" \
    "$widgets_src/text/text_fields/search.rs" \
    "$widgets_src/text/text_fields/inline.rs" \
    "$runtime_src/theme/palette.rs"

# 4. No new ad-hoc Shadow::new(...) elevation literals in runtime/widget components
#    outside Shadow's own definition module (`Shadow::POPUP`/`DIALOG`) and its tests.
check_allowlist \
    "shared-box-shadow-presets" \
    'Shadow::new($$$)' \
    'crate::Shadow::new($$$)' \
    -- \
    "$scene_src/shapes/shadow.rs" \
    "$scene_src/shapes/shadow/tests.rs"

# run_inline_rule <rule-yaml> <paths...>
# Prints matching files; fails immediately on ast-grep error.
run_inline_rule() {
    local rule_yaml="$1"
    shift
    local out rc
    : >"$err_file"
    set +e
    out="$(ast-grep scan --inline-rules "$rule_yaml" --json=compact "$@" 2>"$err_file")"
    rc=$?
    set -e
    if [ "$rc" -gt 1 ] || [ -s "$err_file" ]; then
        echo "consistency-guard ERROR running inline rule (rc=$rc):" >&2
        cat "$err_file" >&2
        exit 2
    fi
    # Extract distinct file paths from JSON array (empty array "[]" -> no matches).
    python3 -c 'import json, sys
data = json.loads(sys.stdin.read() or "[]")
for f in sorted({item["file"] for item in data}):
    print(f)
' <<< "$out"
}

# 5. Runtime and renderers must never enable system font discovery in `parley`
#    or `fontique`:
#    - Every `CollectionOptions { ... }` struct literal (qualified or not) must
#      explicitly set `system_fonts: false` and must not use `..base` update
#      syntax.
#    - `Collection::new(...)` must only be called in `text/service.rs` and
#      `text/fonts.rs`, and its argument must be a `CollectionOptions` struct
#      expression (forbidding `Collection::new(Default::default())` or a
#      variable/helper).
#    - Default/system constructors (`FontContext::{new,default}`,
#      `Collection::default`, `CollectionOptions::default`,
#      `load_system_fonts`, `Default::default()` typed as one of these types,
#      `#[derive(Default)]` structs holding one of these types, and
#      `use ...::{FontContext,Collection,CollectionOptions} as ...` aliases)
#      are forbidden everywhere in those crates.
no_sys_font_rules='
id: collection-options-must-disable-system-fonts
language: rust
rule:
  kind: struct_expression
  has:
    field: name
    regex: "(^|::)CollectionOptions$"
  any:
    - not:
        has:
          kind: field_initializer_list
          has:
            kind: field_initializer
            all:
              - has:
                  field: field
                  regex: "^system_fonts$"
              - has:
                  field: value
                  kind: boolean_literal
                  regex: "^false$"
    - has:
        kind: field_initializer_list
        has:
          kind: base_field_initializer
---
id: collection-new-requires-explicit-options-literal
language: rust
rule:
  kind: call_expression
  has:
    field: function
    regex: "(^|::)Collection::new$"
  not:
    has:
      field: arguments
      has:
        kind: struct_expression
        has:
          field: name
          regex: "(^|::)CollectionOptions$"
---
id: forbidden-system-font-constructors
language: rust
rule:
  any:
    - kind: call_expression
      has:
        field: function
        regex: "(^|::)(FontContext::(new|default)|Collection::default|CollectionOptions::default)$"
    - kind: call_expression
      has:
        field: function
        kind: field_expression
        has:
          field: field
          regex: "^load_system_fonts$"
    - kind: call_expression
      has:
        field: function
        kind: scoped_identifier
        all:
          - has:
              kind: bracketed_type
              regex: "(FontContext|Collection|CollectionOptions)"
          - has:
              field: name
              regex: "^(new|default)$"
    - kind: let_declaration
      all:
        - has:
            field: type
            regex: "(^|::)(FontContext|Collection|CollectionOptions)\\b"
        - has:
            field: value
            regex: "Default::default\\s*\\("
    - kind: use_as_clause
      regex: "\\b(FontContext|Collection|CollectionOptions)\\s+as\\b"
    - kind: struct_item
      follows:
        kind: attribute_item
        regex: "derive\\([^)]*\\bDefault\\b"
        stopBy:
          not:
            kind: attribute_item
      has:
        kind: field_declaration_list
        has:
          kind: field_declaration
          has:
            field: type
            regex: "(^|::)(FontContext|Collection|CollectionOptions)\\b"
'

# Built-in self-test: verify known bypass snippets fail and the valid form passes.
run_no_sys_font_selftest() {
    local bad_cases=(
        'fn a() { let _ = parley::fontique::CollectionOptions { shared: false, system_fonts: true }; }'
        'fn b() { let _ = fontique::CollectionOptions { system_fonts: true, shared: false }; }'
        'fn c() { let _ = CollectionOptions { shared: false, ..Default::default() }; }'
        'fn d(flag: bool) { let _ = parley::fontique::CollectionOptions { shared: false, system_fonts: flag }; }'
        'fn e() { let _ = parley::fontique::Collection::new(Default::default()); }'
        'fn f() { let _ = parley::FontContext::default(); }'
        'fn g() { let _ = <parley::FontContext>::default(); }'
        'fn h() { let _c: parley::FontContext = Default::default(); }'
        'use parley::fontique::Collection as C;'
        '#[derive(Default)] struct Bad { f: parley::FontContext }'
        'fn j(c: &mut Collection) { c.load_system_fonts(); }'
    )
    local i=0
    for snippet in "${bad_cases[@]}"; do
        local f="$selftest_dir/bad_${i}.rs"
        printf '%s\n' "$snippet" > "$f"
        local matched
        matched="$(run_inline_rule "$no_sys_font_rules" "$f")"
        if [ -z "$matched" ]; then
            echo "consistency-guard SELF-TEST FAIL: bypass not caught: $snippet" >&2
            exit 2
        fi
        i=$((i + 1))
    done

    local good="$selftest_dir/good.rs"
    cat > "$good" <<'EOF'
fn ok() {
    let _ = parley::fontique::Collection::new(parley::fontique::CollectionOptions {
        shared: false,
        system_fonts: false,
    });
}
EOF
    local good_match
    good_match="$(run_inline_rule "$no_sys_font_rules" "$good")"
    if [ -n "$good_match" ]; then
        echo "consistency-guard SELF-TEST FAIL: valid constructor flagged" >&2
        exit 2
    fi
}

run_no_sys_font_selftest

rule_matches="$(run_inline_rule "$no_sys_font_rules" "${no_sys_font_srcs[@]}")"
if [ -n "$rule_matches" ]; then
    while IFS= read -r file; do
        [ -z "$file" ] && continue
        echo "consistency-guard FAIL [no-system-font-discovery-in-runtime-or-renderers]: forbidden match in $file" >&2
        status=1
    done <<< "$rule_matches"
fi

srcs=("${no_sys_font_srcs[@]}")
check_allowlist \
    "explicit-no-system-collection-sites" \
    'Collection::new($$$)' \
    'fontique::Collection::new($$$)' \
    'parley::fontique::Collection::new($$$)' \
    -- \
    "$runtime_src/text/service.rs" \
    "$runtime_src/text/fonts.rs"

if [ "$status" -eq 0 ]; then
    echo "consistency-guard: all structural rules passed"
fi
exit "$status"
