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
srcs=("$scene_src" "$runtime_src" "$widgets_src")
status=0
err_file="$(mktemp)"
trap 'rm -f "$err_file"' EXIT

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
    "$runtime_src/control_box.rs" \
    "$widgets_src/select.rs"

# 2. No new direct FocusRing references outside the shared focus primitives,
#    border-replacing controls, thin divider marks and theme table.
check_allowlist \
    "raw-focus-ring" \
    'ColorRole::FocusRing' \
    'crate::ColorRole::FocusRing' \
    -- \
    "$runtime_src/shapes.rs" \
    "$widgets_src/choice_controls.rs" \
    "$widgets_src/controls.rs" \
    "$widgets_src/link.rs" \
    "$widgets_src/chip.rs" \
    "$widgets_src/select.rs" \
    "$widgets_src/split.rs" \
    "$widgets_src/tool_windows/divider.rs" \
    "$widgets_src/property_grid.rs" \
    "$runtime_src/runtime/theme.rs"

# 3. No new OnButton references outside button/trigger/hover-button controls,
#    ControlState and the theme table.
check_allowlist \
    "paired-on-button" \
    'ColorRole::OnButton' \
    'crate::ColorRole::OnButton' \
    -- \
    "$runtime_src/control_box.rs" \
    "$widgets_src/controls.rs" \
    "$widgets_src/notifications.rs" \
    "$widgets_src/select.rs" \
    "$widgets_src/multi_select.rs" \
    "$widgets_src/text_fields.rs" \
    "$widgets_src/text_fields/search.rs" \
    "$widgets_src/text_fields/inline.rs" \
    "$runtime_src/runtime/theme.rs"

# 4. No new ad-hoc Shadow::new(...) elevation literals in runtime/widget components
#    outside Shadow's own definition module (`Shadow::POPUP`/`DIALOG`).
check_allowlist \
    "shared-box-shadow-presets" \
    'Shadow::new($$$)' \
    'crate::Shadow::new($$$)' \
    -- \
    "$scene_src/shapes/shadow.rs"

if [ "$status" -eq 0 ]; then
    echo "consistency-guard: all structural rules passed"
fi
exit "$status"
