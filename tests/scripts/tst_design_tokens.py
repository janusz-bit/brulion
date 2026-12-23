#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Cross-checks Brulion's design system across its three sources of truth:

  * DESIGN.md (YAML front matter and prose/tables in the body)
  * web/src/styles/tokens.css (Nocny 2 base block, Papier 2 light block, previews, reduce-motion)
  * rust/crates/brulion-app-ui/src/palette.rs (evaluated directly from source for nocny2 / papier2)

Also validates that DESIGN.md's body names only carriers, CSS custom properties, file paths,
code identifiers, and shared React components that exist in the repository today.

Not checked by this script: kebab-case spans (icon names, ARIA and data-* attributes), CSS
selectors, single lower-case words, numbers in prose outside value rows, and component recipe
geometry in front matter.

Zero external dependencies (Python 3 stdlib only, compatible with Python 3.11+).
Usage: python3 tests/scripts/tst_design_tokens.py [repository root]
"""

from __future__ import annotations

import math
import pathlib
import re
import sys
from typing import NamedTuple

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

DESIGN = "DESIGN.md"
TOKENS = "web/src/styles/tokens.css"
PALETTE = "rust/crates/brulion-app-ui/src/palette.rs"

# Every file this script opens (each is listed in .github/workflows/script-tests.yml paths).
WATCHED_PATHS = (
    "DESIGN.md",
    "docs/REDESIGN.md",
    "web/src/styles/tokens.css",
    "web/src/styles/theme.ts",
    "web/src/styles/views-polish.css",
    "web/src/styles/views/AgentsView.css",
    "web/src/styles/tokenHygiene.test.ts",
    "web/src/styles/scaleRatchet.baseline.json",
    "web/src/shell/useViewport.ts",
    "web/src/shell/nativeFeel.ts",
    "web/src/rpc/protocol.generated.ts",
    "web/src/components/**",
    "rust/crates/brulion-app-ui/src/palette.rs",
    "rust/crates/brulion-app-ui/tests/palette.rs",
    "rust/crates/brulion-app-terminal/tests/view.rs",
    "rust/crates/brulion-codefiles/src/highlight.rs",
    "rust/crates/brulion-app-settings/src/appsettings.rs",
)

BASE_BLOCK = ":root, :root[data-theme='dark']"
LIGHT_BLOCK = ":root[data-theme='light']"
PREVIEW_DARK = "[data-surface-preview='nocny2']"
PREVIEW_LIGHT = "[data-surface-preview='papier2']"
REDUCE_MOTION_MEDIA = "@media (prefers-reduced-motion: reduce) | :root"
REDUCE_MOTION_ATTR = ":root[data-reduce-motion='true']"

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        print(f"FAIL!  : {what}")
        if detail:
            for line in detail.splitlines():
                print(f"         {line}")
        failed += 1


class FrontMatterError(ValueError):
    """Malformed YAML-subset front matter in DESIGN.md."""


class StylesheetError(ValueError):
    """Malformed CSS structure in web/src/styles/tokens.css."""


class PaletteShapeError(ValueError):
    """Unexpected or unrecognised Rust structure in palette.rs."""


class Tables(NamedTuple):
    color_map: tuple[tuple[str, str | None, str | None], ...]
    tint_map: tuple[tuple[str, tuple[str, int] | None, tuple[str, int] | None], ...]
    code_only: dict[str, str]
    type_map: tuple[tuple[str, str], ...]
    type_code_only: dict[str, str]
    font_map: tuple[tuple[str, tuple[str, ...]], ...]
    other_families: dict[str, str]
    document_only: dict[str, str]
    known_drifts: dict[tuple[str, str], tuple[str, str]]
    palette_only: dict[str, str]
    historical_hex: frozenset[str]
    value_row_tokens: tuple[str, ...]
    symbols: dict[str, tuple[str, str]]
    css_keywords: frozenset[str]
    components_dir: str


TYPOGRAPHY_DOCUMENT_ONLY = ("fontWeight", "lineHeight", "letterSpacing", "fontFeature")

RETIRED_NAME_PATTERNS: tuple[tuple[str, str], ...] = (
    (r"\bQt\b", "Qt"),
    (r"\bQML\b", "QML"),
    (r"\.qml\b", ".qml"),
    (r"\bAtrament\b", "Atrament"),
    (r"\bThemePalette\b", "ThemePalette"),
    (r"\bTheme\.[A-Za-z]\w*", "Theme.*"),
    (r"\bAppSettings\b", "AppSettings"),
    (r"\bviewLook\b", "viewLook"),
    (r"\btst_ui_themepalette\b", "tst_ui_themepalette"),
    (r"\btst_terminal\b", "tst_terminal"),
    (r"\bQTextDocument\b", "QTextDocument"),
    (r"\bCodeHighlighter\b", "CodeHighlighter"),
    (r"\bCodeFileDocument\b", "CodeFileDocument"),
    (r"src/app/", "src/app/"),
    (r"C\+\+", "C++"),
    (r"design/remake", "design/remake"),
)


REPO_TABLES = Tables(
    color_map=(
        ("--brulion-bg", "ground", "paper"),
        ("--brulion-bg-rail", "layer-0", "paper-layer-0"),
        ("--brulion-bg-pane", "layer-1", "paper-layer-1"),
        ("--brulion-bg-sunken", "layer-2", "paper-layer-2"),
        ("--brulion-bg-elevated", "layer-3", None),
        ("--brulion-bg-elevated2", "layer-4", None),
        ("--brulion-bg-inverse", "ink", "paper-ink"),
        ("--brulion-fg-inverse", "ground", "paper"),
        ("--brulion-border", "layer-4", "paper-layer-4"),
        ("--brulion-border-subtle", "layer-3", "paper-layer-3"),
        ("--brulion-fg", "ink", "paper-ink"),
        ("--brulion-fg-muted", "ink-muted", "paper-ink-muted"),
        ("--brulion-fg-faint", "ink-faint", "paper-ink-faint"),
        ("--brulion-accent", "coral", "paper-coral"),
        ("--brulion-accent-hover", "coral-text", "paper-coral-text"),
        ("--brulion-accent-text", "coral-text", "paper-coral-text"),
        ("--brulion-accent-solid", "coral", "paper-coral"),
        ("--brulion-accent-on", "on-coral", None),
        ("--brulion-accent-bg", "coral-tint", None),
        ("--brulion-margin-rule", "margin-rule", None),
        ("--brulion-swatch-coral", "coral", "paper-coral"),
        ("--brulion-danger", "crimson", "paper-crimson"),
        ("--brulion-danger-text", "crimson-text", "paper-crimson"),
        ("--brulion-danger-bg", "crimson-tint", None),
        ("--brulion-warning-text", "amber", "paper-amber"),
        ("--brulion-warning-bg", "amber-tint", None),
        ("--brulion-agent", "violet", "paper-violet"),
        ("--brulion-agent-bg", "violet-tint", None),
        ("--brulion-tag-fg", "violet", "paper-violet"),
        ("--brulion-tag-bg", "violet-tint", None),
        ("--brulion-link", "link-blue", "paper-link-blue"),
        ("--brulion-link-missing", "ink-muted", "paper-ink-muted"),
        ("--brulion-success", "green", "paper-green"),
        ("--brulion-success-text", "green", "paper-green"),
        ("--brulion-info", "link-blue", "paper-link-blue"),
        ("--brulion-info-text", "link-blue", "paper-link-blue"),
        ("--brulion-focus-ring", "focus-blue", "paper-focus-blue"),
        ("--brulion-selection", "selection", None),
        ("--brulion-chip-due-fg", "ink-muted", "paper-ink-muted"),
        ("--brulion-chip-due-bg", "layer-3", "paper-layer-3"),
        ("--brulion-chip-overdue-bg", "crimson-tint", None),
        ("--brulion-chip-scheduled-fg", "ink-muted", "paper-ink-muted"),
        ("--brulion-chip-scheduled-bg", "layer-3", "paper-layer-3"),
        ("--brulion-chip-reminder-fg", "amber", "paper-amber"),
        ("--brulion-chip-reminder-bg", "amber-tint", None),
        ("--brulion-chip-recurrence-fg", "ink-muted", "paper-ink-muted"),
        ("--brulion-chip-recurrence-bg", "layer-3", "paper-layer-3"),
        ("--brulion-chip-done-fg", "ink-faint", "paper-ink-faint"),
        ("--brulion-chip-done-bg", "layer-3", "paper-layer-3"),
        ("--brulion-chip-neutral-bg", "layer-3", "paper-layer-3"),
        ("--brulion-margin-tick-reminder", "amber", "paper-amber"),
        ("--brulion-margin-tick-overdue", "crimson", "paper-crimson"),
        ("--brulion-margin-tick-agent", "violet", "paper-violet"),
        ("--brulion-margin-tick-conflict", "link-blue", "paper-link-blue"),
        ("--brulion-margin-tick-edit", "coral", "paper-coral"),
        ("--brulion-syntax-keyword", "syntax-keyword", "paper-syntax-keyword"),
        ("--brulion-syntax-type", "syntax-type", "paper-syntax-type"),
        ("--brulion-syntax-function", "syntax-function", "paper-syntax-function"),
        ("--brulion-syntax-string", "syntax-string", "paper-syntax-string"),
        ("--brulion-syntax-number", "syntax-number", "paper-syntax-number"),
        ("--brulion-syntax-meta", "syntax-meta", "paper-syntax-meta"),
        ("--brulion-preview-dark-bg", "ground", None),
        ("--brulion-preview-dark-rail", "layer-0", None),
        ("--brulion-preview-dark-ink", "ink", None),
        ("--brulion-preview-dark-accent", "coral", None),
        ("--brulion-preview-dark-warn", "amber", None),
        ("--brulion-preview-light-bg", "paper", None),
        ("--brulion-preview-light-rail", "paper-layer-0", None),
        ("--brulion-preview-light-ink", "paper-ink", None),
        ("--brulion-preview-light-accent", "paper-coral", None),
        ("--brulion-preview-light-warn", "paper-amber", None),
    ),
    tint_map=(
        ("--brulion-bg-hover", ("ink", 7), ("paper-ink", 5)),
        ("--brulion-bg-pressed", ("ink", 12), ("paper-ink", 9)),
        ("--brulion-bg-selected", ("ink", 10), ("paper-ink", 7)),
        ("--brulion-selection", ("coral", 30), ("paper-coral", 20)),
        ("--brulion-margin-rule", ("coral", 42), None),
        ("--brulion-warning-bg", ("amber", 13), ("paper-amber", 14)),
        ("--brulion-chip-reminder-bg", ("amber", 13), ("paper-amber", 14)),
        ("--brulion-tag-bg", ("violet", 13), None),
        ("--brulion-mark", ("amber", 30), ("amber", 38)),
        ("--brulion-mark-strong", ("amber", 44), ("amber", 90)),
        ("--brulion-title-selection", ("focus-blue", 36), ("paper-focus-blue", 30)),
        ("--brulion-scrim-drawer", ("layer-0", 90), ("paper-ink", 62)),
    ),
    code_only={
        "--brulion-border-strong": "a field's border while writing and a card's on hover; a value of the palette only",
        "--brulion-border-control": "the 3:1 edge of checkboxes and switches; a value of the palette only",
        "--brulion-tree-guide": "the tree's indent guides; tokens.css only",
        "--brulion-danger-fg": "ink on a solid crimson fill (DESIGN.md: 'a fill under dark ink at night, white on paper')",
        "--brulion-danger-hover": "the hover shade of a solid crimson fill",
        "--brulion-link-hover": "the hover shade of a link",
        "--brulion-diff-add-bg": "a diff's added line: green tint (prose, no front-matter key)",
        "--brulion-diff-add-strong": "a diff's added words: stronger green tint",
        "--brulion-diff-del-bg": "a diff's removed line: crimson tint (prose, no front-matter key)",
        "--brulion-diff-del-strong": "a diff's removed words: stronger crimson tint",
        "--brulion-info-bg": "an info badge's tint",
        "--brulion-success-bg": "a success badge's tint",
        "--brulion-scrim-modal": "the dialogs' scrim, computed by palette.rs modal_scrim()",
        "--brulion-scrim-strong": "the lightbox's scrim; tokens.css only",
        "--brulion-scrollbar": "the scrollbar's thumb",
        "--brulion-switch-thumb": "a switch's thumb",
        "--brulion-shadow": "the shadow colour of the palette",
        "--brulion-shadow-float": "the Float shadow (prose, 'Shadow Vocabulary')",
        "--brulion-shadow-sheet": "the Sheet shadow (prose, 'Shadow Vocabulary')",
        "--brulion-segmented-active-bg": "alias: the selected segment (Layer 4 at night, Ground on paper)",
        "--brulion-segmented-active-shadow": "the selected segment's shadow on paper",
        "--brulion-bg-canvas": "alias of --brulion-bg",
        "--brulion-bg-well": "alias of --brulion-bg-sunken",
        "--brulion-reminder": "alias of --brulion-margin-tick-reminder",
        "--brulion-done": "alias of --brulion-success",
        "--brulion-focus": "alias of --brulion-focus-ring",
    },
    type_map=(
        ("--brulion-text-reading", "reading"),
        ("--brulion-text-day-heading", "day-heading"),
        ("--brulion-text-page-title", "page-title"),
        ("--brulion-text-title", "title"),
        ("--brulion-text-body", "body"),
        ("--brulion-text-label", "label"),
        ("--brulion-text-meta", "meta"),
    ),
    type_code_only={
        "--brulion-text-transcript": "Transcript, 15 px (prose, 'Hierarchy')",
        "--brulion-text-margin": "a step over Label size, 13 px (prose)",
    },
    font_map=(
        ("--brulion-font-reading", ("reading", "page-title")),
        ("--brulion-font-ui", ("day-heading", "title", "body", "label")),
        ("--brulion-font-mono", ("meta",)),
    ),
    other_families={
        "--brulion-safe-": "insets, set at run time",
        "--brulion-ime-": "the keyboard's inset, set at run time",
        "--brulion-font-scale": "the system's font scale, set at run time",
        "--brulion-ui-zoom": "the user's zoom, set at run time",
        "--brulion-font-": "typography (FONT_MAP)",
        "--brulion-text-": "typography (TYPE_MAP)",
        "--brulion-radius-": "rounded",
        "--brulion-space-": "spacing",
        "--brulion-rail-": "layout metric",
        "--brulion-tree-width": "layout metric",
        "--brulion-inspector-": "layout metric",
        "--brulion-tabs-": "layout metric",
        "--brulion-statusbar-": "layout metric",
        "--brulion-measure": "layout metric",
        "--brulion-duration": "motion",
        "--brulion-ease-": "motion",
        "--brulion-press-scale": "motion",
    },
    document_only={
        "name": "the system's name",
        "description": "the system's one-line description",
        "components": "component recipes; only their {colors.x}, {rounded.x} and {typography.x} references are checked",
    },
    known_drifts={
        ("light", "--brulion-scrim-modal"): ("#cbd0d88a", "#cbccd08a"),
    },
    palette_only={
        "--brulion-primary": "emitted by palette.rs; no stylesheet reads it",
        "--brulion-primary-fg": "emitted by palette.rs; no stylesheet reads it",
        "--brulion-primary-hover": "emitted by palette.rs; no stylesheet reads it",
        "--brulion-primary-pressed": "emitted by palette.rs; no stylesheet reads it",
    },
    historical_hex=frozenset({"#85858e", "#5f6673", "#8f5c00"}),
    value_row_tokens=(
        "--brulion-rail-width",
        "--brulion-rail-expanded-width",
        "--brulion-tree-width",
        "--brulion-inspector-width",
        "--brulion-tabs-height",
        "--brulion-statusbar-height",
        "--brulion-measure",
        "--brulion-duration-instant",
        "--brulion-duration-fast",
        "--brulion-duration",
        "--brulion-duration-slow",
        "--brulion-ease-enter",
        "--brulion-ease-exit",
        "--brulion-press-scale",
        "--brulion-z-raised",
        "--brulion-z-sticky",
        "--brulion-z-floating",
        "--brulion-z-popover",
        "--brulion-z-overlay",
        "--brulion-z-modal",
        "--brulion-z-toast",
        "--brulion-z-lock",
        "--brulion-z-system",
        "--brulion-touch-target",
        "--brulion-touch-target-comfortable",
    ),
    symbols={
        "palette_map()": ("rust/crates/brulion-app-ui/src/palette.rs", "pub fn palette_map("),
        "new_look_tokens()": ("rust/crates/brulion-app-ui/src/palette.rs", "pub fn new_look_tokens("),
        "ThemeColors::css_variables()": (
            "rust/crates/brulion-app-ui/src/palette.rs",
            "pub fn css_variables(&self)",
        ),
        "bgSunken": ("rust/crates/brulion-app-ui/src/palette.rs", '"bgSunken"'),
        "secondary_text_on_every_layer": (
            "rust/crates/brulion-app-ui/tests/palette.rs",
            "fn secondary_text_on_every_layer(",
        ),
        "ansi_colors_readable": (
            "rust/crates/brulion-app-terminal/tests/view.rs",
            "fn ansi_colors_readable(",
        ),
        "code_token_name()": (
            "rust/crates/brulion-codefiles/src/highlight.rs",
            "pub fn code_token_name(",
        ),
        "applyThemeCssVars": ("web/src/styles/theme.ts", "export function applyThemeCssVars("),
        "TooltipBubble": ("web/src/components/Tooltip.tsx", "export function TooltipBubble("),
        "useContextMenu": ("web/src/components/Menu.tsx", "export function useContextMenu("),
        "applyEditorSettingsToDom": (
            "web/src/styles/theme.ts",
            "export function applyEditorSettingsToDom(",
        ),
        "ui/newLook": ("rust/crates/brulion-app-settings/src/appsettings.rs", '"ui/newLook"'),
        "ui/outlineStyle": (
            "rust/crates/brulion-app-settings/src/appsettings.rs",
            '"ui/outlineStyle"',
        ),
        "app.bootstrap": ("web/src/rpc/protocol.generated.ts", "'app.bootstrap'"),
        "theme.getCssVariables": ("web/src/rpc/protocol.generated.ts", "'theme.getCssVariables'"),
        "theme.changed": ("web/src/rpc/protocol.generated.ts", "'theme.changed'"),
        "useViewport().mode": ("web/src/shell/useViewport.ts", "export function useViewport("),
    },
    css_keywords=frozenset({"currentColor", "onClick"}),
    components_dir="web/src/components",
)


# ---------------------------------------------------------------- helpers


def normalize_newlines(text: str) -> str:
    return text.replace("\r\n", "\n").replace("\r", "\n")


def rust_round(v: float) -> int:
    return int(math.floor(v + 0.5))


def alpha_hex(a: float) -> str:
    return "%02x" % max(0, min(255, rust_round(a * 255)))


def norm_color(value: str) -> str:
    v = value.strip().lower()
    m = re.fullmatch(r"rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*([0-9.]+)\s*\)", v)
    if m:
        return "#%02x%02x%02x%s" % (
            int(m.group(1)),
            int(m.group(2)),
            int(m.group(3)),
            alpha_hex(float(m.group(4))),
        )
    m = re.fullmatch(r"#([0-9a-f])([0-9a-f])([0-9a-f])", v)
    if m:
        return "#" + "".join(ch * 2 for ch in m.groups())
    return v


def tint(color: str, percent: float) -> str:
    base = norm_color(color)
    if not re.fullmatch(r"#[0-9a-f]{6}", base):
        raise ValueError(f"tint() expects a 6-digit hex colour, got {color!r}")
    return "%s%02x" % (base, rust_round(percent / 100.0 * 255))


def norm_shadow(value: str) -> str:
    v = re.sub(r"\s+", " ", value.strip().lower())
    v = re.sub(r"\(\s+", "(", v)
    v = re.sub(r"\s+\)", ")", v)
    v = re.sub(r",\s*", ", ", v)
    # Normalise numbers like .60 -> 0.6, 0.50 -> 0.5
    def _num(m: re.Match[str]) -> str:
        raw = m.group(0)
        if raw.startswith("."):
            raw = "0" + raw
        if "." in raw:
            raw = raw.rstrip("0").rstrip(".")
        return raw

    return re.sub(r"(?<![\w.-])(?:\d*\.\d+)", _num, v)


def px(value: str) -> float | None:
    m = re.fullmatch(r"(-?\d+(?:\.\d+)?)px", value.strip())
    return float(m.group(1)) if m else None


def length_px(value: str) -> float | None:
    m = re.fullmatch(r"(-?\d*\.?\d+)(px|rem)", value.strip())
    if not m:
        return None
    return float(m.group(1)) * (16.0 if m.group(2) == "rem" else 1.0)


def font_list(value: str) -> list[str]:
    return [re.sub(r"\s+", " ", part.strip().strip("'\"")) for part in value.split(",")]


# ---------------------------------------------------------------- front matter parser


def parse_front_matter(text: str) -> tuple[dict, int]:
    text = normalize_newlines(text)
    lines = text.split("\n")
    if not lines or lines[0] != "---":
        raise FrontMatterError("line 1: DESIGN.md does not start with '---'")
    try:
        end = lines.index("---", 1)
    except ValueError:
        raise FrontMatterError("line 1: front matter is not closed by '---'") from None

    root: dict = {}
    stack: list[tuple[int, dict]] = [(-2, root)]
    for number, raw in enumerate(lines[1:end], start=2):
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        leading = raw[: len(raw) - len(raw.lstrip())]
        if "\t" in leading:
            raise FrontMatterError(f"line {number}: tab in indentation")
        indent = len(raw) - len(raw.lstrip(" "))
        if indent % 2:
            raise FrontMatterError(f"line {number}: odd indentation ({indent})")
        m = re.fullmatch(r'("(?:[^"\\]|\\.)*"|[A-Za-z0-9_-]+):(?: (.*))?', raw.strip())
        if not m:
            raise FrontMatterError(f"line {number}: not 'key: value': {raw.strip()!r}")
        key = m.group(1)
        if key.startswith('"'):
            key = key[1:-1]
        while stack and stack[-1][0] >= indent:
            stack.pop()
        if not stack or stack[-1][0] != indent - 2:
            raise FrontMatterError(f"line {number}: indentation jumps to {indent}")
        parent = stack[-1][1]
        if key in parent:
            raise FrontMatterError(f"line {number}: duplicate key {key!r}")
        value = m.group(2)
        if value is None or value == "":
            child: dict = {}
            parent[key] = child
            stack.append((indent, child))
        elif value.startswith('"'):
            if not re.fullmatch(r'"(?:[^"\\]|\\.)*"', value):
                raise FrontMatterError(f"line {number}: unterminated string")
            parent[key] = value[1:-1]
        else:
            parent[key] = value
    return root, end + 1


# ---------------------------------------------------------------- tokens.css parser


def strip_css_comments(text: str) -> str:
    return re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m.group(0)), text, flags=re.S)


def parse_css_blocks(text: str) -> dict[str, dict[str, str]]:
    text = strip_css_comments(normalize_newlines(text))
    blocks: dict[str, dict[str, str]] = {}
    stack: list[str | None] = []
    start = 0
    current: dict[str, str] | None = None

    for i, c in enumerate(text):
        if c == "{":
            header = re.sub(r"\s+", " ", text[start:i].strip())
            if header.startswith("@"):
                stack.append(header)
                current = None
            else:
                at_prefix = [s for s in stack if s is not None]
                name = " | ".join(at_prefix + [header])
                if name in blocks:
                    raise StylesheetError(f"tokens.css declares the block {name!r} twice")
                current = blocks[name] = {}
                stack.append(None)
            start = i + 1
        elif c == "}":
            if current is not None and text[start:i].strip():
                rem = text[start:i].strip()
                raise StylesheetError(f"tokens.css: declaration without ';' before '}}': {rem!r}")
            if not stack:
                raise StylesheetError("tokens.css: unbalanced '}'")
            stack.pop()
            current = None
            start = i + 1
        elif c == ";" and current is not None:
            decl = text[start:i].strip()
            start = i + 1
            if not decl:
                continue
            prop, sep, value = decl.partition(":")
            if not sep:
                continue
            prop = prop.strip()
            if prop.startswith("--"):
                if prop in current:
                    raise StylesheetError(f"tokens.css declares {prop} twice in one block")
                current[prop] = re.sub(r"\s+", " ", value.strip())

    if stack:
        raise StylesheetError("tokens.css: unbalanced '{'")
    return blocks


# ---------------------------------------------------------------- palette.rs evaluator

HEX_LITERAL_RE = re.compile(r"Rgb::from_hex\(0x([0-9a-fA-F]{6})\)")


def _strip_rust_comments(text: str) -> str:
    # Line comments outside strings (palette.rs has no "//" inside string literals).
    return re.sub(r"//[^\n]*", "", text)


def _extract_braced(text: str, open_brace_idx: int, label: str) -> tuple[str, int]:
    if open_brace_idx < 0 or open_brace_idx >= len(text) or text[open_brace_idx] != "{":
        raise PaletteShapeError(f"{label}: expected '{{'")
    i = open_brace_idx + 1
    depth = 1
    n = len(text)
    while i < n and depth > 0:
        c = text[i]
        if c == '"':
            i += 1
            while i < n and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
        elif c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
        i += 1
    if depth != 0:
        raise PaletteShapeError(f"{label}: unbalanced '{{'")
    return text[open_brace_idx + 1 : i - 1], i


def _fn_body(src: str, name: str, *, pub: bool = True, method: bool = False) -> str:
    indent = r"[ \t]+" if method else ""
    prefix = r"pub\s+(?:const\s+)?fn" if pub else r"(?:pub\s+)?(?:const\s+)?fn"
    pattern = re.compile(rf"^{indent}{prefix}\s+{re.escape(name)}\b[^{{]*\{{", re.M)
    matches = list(pattern.finditer(src))
    if len(matches) != 1:
        raise PaletteShapeError(
            f"anchor {name!r}: expected 1 function definition, found {len(matches)}"
        )
    brace_idx = matches[0].end() - 1
    body, _ = _extract_braced(src, brace_idx, name)
    return body


def _block_after(text: str, marker: str, label: str) -> tuple[str, int]:
    idx = text.find(marker)
    if idx == -1:
        raise PaletteShapeError(f"{label}: missing anchor {marker!r}")
    if text.find(marker, idx + 1) != -1:
        raise PaletteShapeError(f"{label}: ambiguous anchor {marker!r}")
    brace_idx = text.find("{", idx + len(marker))
    if brace_idx == -1:
        raise PaletteShapeError(f"{label}: missing '{{' after {marker!r}")
    return _extract_braced(text, brace_idx, f"{label} ({marker})")


def _over_rgb(fg: str, alpha: float, bg: str) -> str:
    f = [int(fg[i : i + 2], 16) for i in (1, 3, 5)]
    b = [int(bg[i : i + 2], 16) for i in (1, 3, 5)]
    return "#" + "".join(
        "%02x" % max(0, min(255, rust_round(x * alpha + y * (1.0 - alpha))))
        for x, y in zip(f, b)
    )


def _eval_rgb_expr(
    expr: str,
    dark: bool,
    env: dict[str, str],
    objs: dict[str, dict[str, str]],
    label: str,
) -> str:
    s = re.sub(r"\s+", " ", expr.strip())
    m = HEX_LITERAL_RE.fullmatch(s)
    if m:
        return "#" + m.group(1).lower()
    if s == "WHITE":
        return "#ffffff"
    if s == "BLACK":
        return "#000000"
    if s in env:
        return env[s]
    m = re.fullmatch(r"([A-Za-z_]\w*)\.(?:r#)?([A-Za-z_]\w*)", s)
    if m:
        obj, field = m.group(1), m.group(2)
        if obj in objs and field in objs[obj]:
            return objs[obj][field]
        raise PaletteShapeError(f"{label}: unknown field reference {s!r}")
    m = re.fullmatch(r"if dark \{ (.+?) \} else \{ (.+?) \}", s)
    if m:
        branch = m.group(1) if dark else m.group(2)
        return _eval_rgb_expr(branch, dark, env, objs, label)
    m = re.fullmatch(r"over\(\s*(.+?)\s*,\s*([0-9.]+)\s*,\s*(.+?)\s*\)", s)
    if m:
        fg = _eval_rgb_expr(m.group(1), dark, env, objs, label)
        alpha = float(m.group(2))
        bg = _eval_rgb_expr(m.group(3), dark, env, objs, label)
        return _over_rgb(fg, alpha, bg)
    raise PaletteShapeError(f"{label}: unsupported expression {s!r}")


def _split_top_level_commas(text: str) -> list[str]:
    parts: list[str] = []
    depth_paren = 0
    depth_brace = 0
    start = 0
    for i, c in enumerate(text):
        if c == "(":
            depth_paren += 1
        elif c == ")":
            depth_paren -= 1
        elif c == "{":
            depth_brace += 1
        elif c == "}":
            depth_brace -= 1
        elif c == "," and depth_paren == 0 and depth_brace == 0:
            part = text[start:i].strip()
            if part:
                parts.append(part)
            start = i + 1
    tail = text[start:].strip()
    if tail:
        parts.append(tail)
    return parts


def _parse_struct_fields(
    body: str,
    dark: bool,
    env: dict[str, str],
    objs: dict[str, dict[str, str]],
    label: str,
) -> dict[str, str]:
    out: dict[str, str] = {}
    for entry in _split_top_level_commas(body):
        if ":" in entry:
            field_raw, expr = entry.split(":", 1)
            field = field_raw.strip().removeprefix("r#")
            if not re.fullmatch(r"[A-Za-z_]\w*", field):
                raise PaletteShapeError(f"{label}: invalid struct field {field_raw!r}")
            out[field] = _eval_rgb_expr(expr, dark, env, objs, f"{label}.{field}")
        else:
            shorthand = entry.strip().removeprefix("r#")
            if not re.fullmatch(r"[A-Za-z_]\w*", shorthand):
                raise PaletteShapeError(f"{label}: invalid shorthand field {entry!r}")
            out[shorthand] = _eval_rgb_expr(shorthand, dark, env, objs, f"{label}.{shorthand}")
    return out


def _extract_struct_literals(text: str, struct_name: str, label: str) -> list[str]:
    out: list[str] = []
    pattern = re.compile(rf"\b{re.escape(struct_name)}\s*\{{")
    pos = 0
    while True:
        m = pattern.search(text, pos)
        if not m:
            break
        body, end = _extract_braced(text, m.end() - 1, f"{label} ({struct_name})")
        out.append(body)
        pos = end
    return out


def _kebab_var(name: str) -> str:
    return "--brulion-" + re.sub(r"[A-Z]", lambda m: "-" + m.group(0).lower(), name)


def evaluate_palette(text: str) -> dict[str, dict[str, str]]:
    """Evaluates rust/crates/brulion-app-ui/src/palette.rs for default nocny2 & papier2 settings."""
    src = _strip_rust_comments(normalize_newlines(text))

    # 1. Verify css_var_name, argb_to_css_color, css_variables anchors & fgOnAccent rule.
    _fn_body(src, "css_var_name", pub=True)
    _fn_body(src, "argb_to_css_color", pub=True)
    css_vars_body = _fn_body(src, "css_variables", pub=True, method=True)
    if '"fgOnAccent"' not in css_vars_body or '"accentOn"' not in css_vars_body:
        raise PaletteShapeError(
            'css_variables: missing literal "fgOnAccent" -> "accentOn" mapping rule'
        )

    # 2. const fn layers(...) parameter names and Surface { ... } field defaults.
    layers_sig_m = re.search(r"const\s+fn\s+layers\s*\(([^)]*)\)\s*->\s*Surface\s*\{", src, re.S)
    if not layers_sig_m:
        raise PaletteShapeError("missing anchor 'const fn layers('")
    layer_params = re.findall(r"([A-Za-z_]\w*)\s*:\s*Rgb", layers_sig_m.group(1))
    if not layer_params:
        raise PaletteShapeError("const fn layers(): found no Rgb parameters")
    layers_body, _ = _extract_braced(src, layers_sig_m.end() - 1, "layers")
    layers_structs = _extract_struct_literals(layers_body, "Surface", "layers")
    if len(layers_structs) != 1:
        raise PaletteShapeError(f"layers: expected 1 Surface literal, found {len(layers_structs)}")
    layer_field_map: dict[str, str] = {}
    for entry in _split_top_level_commas(layers_structs[0]):
        if ":" in entry:
            k, v = (x.strip() for x in entry.split(":", 1))
            if v not in layer_params:
                raise PaletteShapeError(f"layers: field {k!r} uses unknown expression {v!r}")
            layer_field_map[k] = v
        else:
            k = entry.strip()
            if k not in layer_params:
                raise PaletteShapeError(f"layers: shorthand {k!r} not in parameters")
            layer_field_map[k] = k

    # 3. pub fn surface(...)
    surf_body = _fn_body(src, "surface", pub=True)

    def _eval_surface(marker: str, dark: bool) -> dict[str, str]:
        block, _ = _block_after(surf_body, marker, "surface")
        m_call = re.search(r"layers\s*\((.*?)\)\s*;", block, re.S)
        if not m_call:
            raise PaletteShapeError(f"surface ({marker}): missing layers(...) call")
        arg_exprs = _split_top_level_commas(m_call.group(1))
        if len(arg_exprs) != len(layer_params):
            raise PaletteShapeError(
                f"surface ({marker}): layers() expected {len(layer_params)} args, got {len(arg_exprs)}"
            )
        param_vals = {
            p: _eval_rgb_expr(e, dark, {}, {}, f"surface({marker}).{p}")
            for p, e in zip(layer_params, arg_exprs)
        }
        s = {field: param_vals[param] for field, param in layer_field_map.items()}
        assigns = re.findall(r"\bs\.([A-Za-z_]\w*)\s*=\s*([^;]+);", block)
        raw_assign_count = len(re.findall(r"\bs\.[A-Za-z_]\w*\s*=", block))
        if len(assigns) != raw_assign_count:
            raise PaletteShapeError(f"surface ({marker}): could not parse all s.<field> assignments")
        for field, expr in assigns:
            s[field] = _eval_rgb_expr(expr, dark, {}, {}, f"surface({marker}).s.{field}")
        return s

    surfaces = {
        True: _eval_surface('if dark && name == "nocny2"', True),
        False: _eval_surface('if !dark && name == "papier2"', False),
    }

    # 4. pub fn accent(...)
    accent_body = _fn_body(src, "accent", pub=True)
    nl_accent_block, _ = _block_after(accent_body, "if new_look &&", "accent")
    accent_structs = _extract_struct_literals(nl_accent_block, "Accent", "accent")
    if len(accent_structs) != 2:
        raise PaletteShapeError(
            f"accent (if new_look &&): expected 2 Accent literals, found {len(accent_structs)}"
        )
    accents = {
        True: _parse_struct_fields(accent_structs[0], True, {}, {}, "accent.dark"),
        False: _parse_struct_fields(accent_structs[1], False, {}, {}, "accent.light"),
    }

    # 5. pub fn text_colors(...)
    tc_body = _fn_body(src, "text_colors", pub=True)

    def _eval_text_colors(marker: str, dark: bool) -> dict[str, str]:
        block, _ = _block_after(tc_body, marker, "text_colors")
        structs = _extract_struct_literals(block, "TextColors", f"text_colors({marker})")
        if len(structs) != 1:
            raise PaletteShapeError(
                f"text_colors ({marker}): expected 1 TextColors literal, found {len(structs)}"
            )
        return _parse_struct_fields(structs[0], dark, {}, {}, f"text_colors({marker})")

    text_cols = {
        True: _eval_text_colors('if dark && surface_name == "nocny2"', True),
        False: _eval_text_colors('if !dark && surface_name == "papier2"', False),
    }

    # 6. pub const fn syntax_colors(...)
    syn_body = _fn_body(src, "syntax_colors", pub=True)
    syn_structs = _extract_struct_literals(syn_body, "SyntaxColors", "syntax_colors")
    if len(syn_structs) != 2:
        raise PaletteShapeError(
            f"syntax_colors: expected 2 SyntaxColors literals, found {len(syn_structs)}"
        )
    syntax_cols = {
        True: _parse_struct_fields(syn_structs[0], True, {}, {}, "syntax_colors.dark"),
        False: _parse_struct_fields(syn_structs[1], False, {}, {}, "syntax_colors.light"),
    }

    # 7. pub fn roles(...)
    roles_body = _fn_body(src, "roles", pub=True)
    nl_roles_block, _ = _block_after(
        roles_body, 'if surface_name == "nocny2" || surface_name == "papier2"', "roles"
    )
    roles_structs = _extract_struct_literals(nl_roles_block, "Roles", "roles")
    if len(roles_structs) != 1:
        raise PaletteShapeError(f"roles: expected 1 Roles literal, found {len(roles_structs)}")
    roles_prefix = nl_roles_block[: nl_roles_block.index("Roles")]
    let_bindings = re.findall(r"\blet\s+([A-Za-z_]\w*)\s*=\s*(.*?);", roles_prefix, re.S)

    def _eval_roles(dark: bool) -> dict[str, str]:
        env: dict[str, str] = {}
        objs = {"a": accents[dark], "t": text_cols[dark]}
        for var_name, expr in let_bindings:
            env[var_name] = _eval_rgb_expr(expr, dark, env, objs, f"roles.let.{var_name}")
        return _parse_struct_fields(roles_structs[0], dark, env, objs, "roles")

    role_cols = {True: _eval_roles(True), False: _eval_roles(False)}

    # 8. pub const fn agent_bg_alpha(...)
    ab_body = _fn_body(src, "agent_bg_alpha", pub=True)
    m_ab = re.search(r"if\s+dark\s*\{\s*([0-9.]+)\s*\}\s*else\s*\{\s*([0-9.]+)\s*\}", ab_body)
    if not m_ab:
        raise PaletteShapeError("agent_bg_alpha: expected 'if dark { a } else { b }'")
    agent_alpha = {True: float(m_ab.group(1)), False: float(m_ab.group(2))}

    # 9. pub fn modal_scrim(...)
    ms_body = _fn_body(src, "modal_scrim", pub=True)
    scrim_structs = _extract_struct_literals(ms_body, "Scrim", "modal_scrim")
    if len(scrim_structs) != 2:
        raise PaletteShapeError(
            f"modal_scrim: expected 2 Scrim literals, found {len(scrim_structs)}"
        )

    def _eval_scrim(struct_body: str, dark: bool) -> str:
        color_expr: str | None = None
        alpha_val: float | None = None
        for entry in _split_top_level_commas(struct_body):
            if ":" not in entry:
                raise PaletteShapeError(f"modal_scrim: unexpected entry {entry!r}")
            k, v = (x.strip() for x in entry.split(":", 1))
            if k == "color":
                color_expr = v
            elif k == "alpha":
                try:
                    alpha_val = float(v)
                except ValueError:
                    raise PaletteShapeError(f"modal_scrim: non-numeric alpha {v!r}") from None
            else:
                raise PaletteShapeError(f"modal_scrim: unexpected field {k!r}")
        if color_expr is None or alpha_val is None:
            raise PaletteShapeError("modal_scrim: missing color or alpha field")
        objs = {"s": surfaces[dark], "t": text_cols[dark]}
        col = _eval_rgb_expr(color_expr, dark, {}, objs, "modal_scrim.color")
        return col + alpha_hex(alpha_val)

    scrims = {
        True: _eval_scrim(scrim_structs[0], True),
        False: _eval_scrim(scrim_structs[1], False),
    }

    # 10. pub fn palette_map(...)
    pm_body = _fn_body(src, "palette_map", pub=True)
    pm_put_def_m = re.search(r"let\s+mut\s+put\s*=\s*\|[^|]*\|\s*\{", pm_body)
    if not pm_put_def_m:
        raise PaletteShapeError("palette_map: missing 'let mut put = |...| {' closure")
    _, pm_after_closure = _extract_braced(pm_body, pm_put_def_m.end() - 1, "palette_map.put")
    pm_rest = pm_body[pm_after_closure:]
    pm_put_calls = re.findall(
        r'\bput\(\s*"([A-Za-z0-9_]+)"\s*,\s*([A-Za-z_]\w*)\.(?:r#)?([A-Za-z_]\w*)\s*\)\s*;',
        pm_rest,
    )
    pm_total_puts = len(re.findall(r"\bput\s*\(", pm_rest))
    if len(pm_put_calls) != pm_total_puts or not pm_put_calls:
        raise PaletteShapeError(
            f"palette_map: parsed {len(pm_put_calls)} of {pm_total_puts} put() calls"
        )
    pm_inserts = re.findall(r'\bm\.insert\(\s*"([A-Za-z0-9_]+)"\.to_string\(\)', pm_rest)
    pm_total_inserts = len(re.findall(r"\bm\.insert\s*\(", pm_rest))
    if pm_total_inserts != 2 or set(pm_inserts) != {"scrimModal", "agentBg"}:
        raise PaletteShapeError(
            f"palette_map: expected exactly 2 special m.insert calls (scrimModal, agentBg), found {pm_inserts!r} (total {pm_total_inserts})"
        )

    def _eval_palette_map(dark: bool) -> dict[str, str]:
        objs = {
            "s": surfaces[dark],
            "a": accents[dark],
            "t": text_cols[dark],
            "r": role_cols[dark],
            "syntax": syntax_cols[dark],
        }
        out: dict[str, str] = {}
        for name, obj, field in pm_put_calls:
            if obj not in objs or field not in objs[obj]:
                raise PaletteShapeError(f"palette_map: unknown reference {obj}.{field}")
            out[name] = objs[obj][field]
        out["scrimModal"] = scrims[dark]
        out["agentBg"] = role_cols[dark]["agent"] + alpha_hex(agent_alpha[dark])
        return out

    # 11. pub fn new_look_tokens(...)
    nt_body = _fn_body(src, "new_look_tokens", pub=True)
    nt_put_def_m = re.search(r"let\s+mut\s+put\s*=\s*\|[^|]*\|\s*\{", nt_body)
    if not nt_put_def_m:
        raise PaletteShapeError("new_look_tokens: missing 'let mut put = |...| {' closure")
    _, nt_after_closure = _extract_braced(nt_body, nt_put_def_m.end() - 1, "new_look_tokens.put")
    nt_rest = nt_body[nt_after_closure:]
    nt_dark_block, nt_dark_end = _block_after(nt_rest, "if dark", "new_look_tokens")
    if "return m;" not in nt_dark_block:
        raise PaletteShapeError("new_look_tokens: expected 'return m;' inside 'if dark' block")
    nt_light_block = nt_rest[nt_dark_end:]

    def _eval_new_look_tokens(block: str, dark: bool, label: str) -> dict[str, str]:
        env: dict[str, str] = {}
        for var_name, expr in re.findall(r"\blet\s+([A-Za-z_]\w*)\s*=\s*([^;]+);", block):
            env[var_name] = _eval_rgb_expr(expr, dark, env, {}, f"{label}.let.{var_name}")
        calls = re.findall(
            r'\bput\(\s*"([A-Za-z0-9_]+)"\s*,\s*([^,]+?)\s*,\s*([0-9.]+)\s*\)\s*;',
            block,
        )
        total_puts = len(re.findall(r"\bput\s*\(", block))
        if len(calls) != total_puts or not calls:
            raise PaletteShapeError(
                f"{label}: parsed {len(calls)} of {total_puts} put() calls"
            )
        out: dict[str, str] = {}
        for name, col_expr, alpha_str in calls:
            col = _eval_rgb_expr(col_expr, dark, env, {}, f"{label}.put({name})")
            a = float(alpha_str)
            out[name] = col if a >= 1.0 else col + alpha_hex(a)
        return out

    nl_tokens = {
        True: _eval_new_look_tokens(nt_dark_block, True, "new_look_tokens.dark"),
        False: _eval_new_look_tokens(nt_light_block, False, "new_look_tokens.light"),
    }

    # Combine map + overrides identically to ThemeColors::update() + css_variables().
    result: dict[str, dict[str, str]] = {}
    for dark, theme_key in ((True, "dark"), (False, "light")):
        m = _eval_palette_map(dark)
        ov = nl_tokens[dark]
        for k, v in ov.items():
            if k in m:
                m[k] = v
            elif k == "fgOnAccent":
                m["accentOn"] = v
        out = {_kebab_var(k): v for k, v in m.items()}
        for k, v in ov.items():
            if k in m:
                continue
            out[_kebab_var("accentOn" if k == "fgOnAccent" else k)] = v
        result[theme_key] = out

    return result


# ---------------------------------------------------------------- checks


def check_tokens(
    front: dict,
    blocks: dict[str, dict[str, str]],
    palette: dict[str, dict[str, str]],
    tables: Tables,
) -> list[str]:
    errors: list[str] = []
    if BASE_BLOCK not in blocks:
        return [f"{TOKENS}: missing base block {BASE_BLOCK!r}"]
    if LIGHT_BLOCK not in blocks:
        return [f"{TOKENS}: missing light block {LIGHT_BLOCK!r}"]
    base = blocks[BASE_BLOCK]
    light = blocks[LIGHT_BLOCK]

    colors: dict[str, str] = front.get("colors", {})
    used_colors: set[str] = set()

    def _want_color(prop: str, key: str, block: dict[str, str], block_name: str) -> None:
        used_colors.add(key)
        if key not in colors:
            errors.append(f"colors.{key}: named by the mapping of {prop} but missing in {DESIGN}")
            return
        if prop not in block:
            errors.append(
                f"{prop}: mapped to colors.{key} but not declared in {TOKENS} [{block_name}]"
            )
            return
        if norm_color(block[prop]) != norm_color(colors[key]):
            theme = "nocny2" if block_name == "base" else "papier2"
            pal = palette["dark" if block_name == "base" else "light"].get(prop)
            pal_note = f' ({PALETTE} {theme} "{pal}")' if pal else ""
            doc_val = colors[key]
            css_val = block[prop]
            errors.append(
                f'colors.{key}: {DESIGN} "{doc_val}" != {TOKENS} [{block_name}] {prop} "{css_val}"{pal_note}'
            )

    for prop, base_key, light_key in tables.color_map:
        if base_key is not None:
            _want_color(prop, base_key, base, "base")
        if light_key is not None:
            _want_color(prop, light_key, light, "light")

    for prop, base_tint, light_tint in tables.tint_map:
        for spec, block, block_name in ((base_tint, base, "base"), (light_tint, light, "light")):
            if spec is None:
                continue
            key, percent = spec
            used_colors.add(key)
            if key not in colors:
                errors.append(f"colors.{key}: named by TINT_MAP of {prop} but missing in {DESIGN}")
                continue
            expected = tint(colors[key], percent)
            if prop not in block:
                errors.append(
                    f"{prop}: tint of colors.{key} but not declared in {TOKENS} [{block_name}]"
                )
            elif norm_color(block[prop]) != expected:
                css_val = block[prop]
                errors.append(
                    f'{prop}: {TOKENS} [{block_name}] "{css_val}" != {DESIGN} colors.{key} at {percent} % = "{expected}"'
                )

    for key in colors:
        if key not in used_colors and key not in tables.document_only:
            errors.append(
                f"colors.{key}: in {DESIGN} but no row of COLOR_MAP or TINT_MAP names it (map it or add it to DOCUMENT_ONLY)"
            )

    mapped_props = {p for p, _, _ in tables.color_map} | {p for p, _, _ in tables.tint_map}
    type_mapped_props = {p for p, _ in tables.type_map}
    value_row_props = set(tables.value_row_tokens)
    for prop in base:
        if (
            prop in mapped_props
            or prop in tables.code_only
            or prop in type_mapped_props
            or prop in tables.type_code_only
            or prop in value_row_props
        ):
            continue
        if any(prop.startswith(prefix) for prefix in tables.other_families):
            continue
        errors.append(
            f"{prop}: declared in {TOKENS} [base] but neither mapped nor listed (COLOR_MAP, TINT_MAP, CODE_ONLY, VALUE_ROW_TOKENS, OTHER_FAMILIES)"
        )

    for prop in light:
        if prop not in base:
            errors.append(f"{prop}: declared in {TOKENS} [light] but not in the base block")

    for name in list(tables.code_only) + list(tables.type_code_only):
        if name not in base:
            errors.append(f"{name}: listed as code only but not declared in {TOKENS} [base]")

    # Typography
    typo: dict[str, dict] = front.get("typography", {})
    for prop, role in tables.type_map:
        if role not in typo:
            errors.append(f"typography.{role}: named by TYPE_MAP ({prop}) but missing in {DESIGN}")
            continue
        if prop not in base:
            errors.append(f"{prop}: mapped to typography.{role} but not declared in {TOKENS} [base]")
            continue
        doc_size = str(typo[role].get("fontSize", ""))
        doc_px = px(doc_size)
        code_px = length_px(base[prop])
        if doc_px is None or code_px is None or abs(doc_px - code_px) > 1e-6:
            css_val = base[prop]
            code_str = f"{code_px:g}px" if code_px is not None else "invalid"
            errors.append(
                f'typography.{role}.fontSize: {DESIGN} "{doc_size}" != {TOKENS} [base] {prop} "{css_val}" ({code_str})'
            )

    mapped_roles = {r for _, r in tables.type_map}
    for role in typo:
        if role not in mapped_roles:
            errors.append(f"typography.{role}: in {DESIGN} but has no row of TYPE_MAP")

    for prop, roles in tables.font_map:
        if prop not in base:
            errors.append(f"{prop}: named by FONT_MAP but not declared in {TOKENS} [base]")
            continue
        for role in roles:
            if role not in typo:
                errors.append(f"typography.{role}: named by FONT_MAP ({prop}) but missing in {DESIGN}")
                continue
            doc_fam = str(typo[role].get("fontFamily", ""))
            css_fam = base[prop]
            if font_list(doc_fam) != font_list(css_fam):
                errors.append(
                    f'typography.{role}.fontFamily: {DESIGN} "{doc_fam}" != {TOKENS} [base] {prop} "{css_fam}"'
                )

    # Rounded & spacing
    for group, prefix in (("rounded", "--brulion-radius-"), ("spacing", "--brulion-space-")):
        section: dict[str, str] = front.get(group, {})
        for key, value in section.items():
            prop = prefix + key
            if prop not in base:
                errors.append(f'{group}.{key}: {DESIGN} "{value}" has no {prop} in {TOKENS} [base]')
            elif base[prop] != value:
                css_val = base[prop]
                errors.append(f'{group}.{key}: {DESIGN} "{value}" != {TOKENS} [base] {prop} "{css_val}"')
        for prop in base:
            if prop.startswith(prefix):
                key = prop[len(prefix) :]
                if key not in section:
                    errors.append(
                        f"{prop}: declared in {TOKENS} [base] but {group}.{key} is missing in {DESIGN}"
                    )

    # Component recipe references
    for comp, recipe in front.get("components", {}).items():
        if not isinstance(recipe, dict):
            continue
        for field, value in recipe.items():
            val_str = str(value)
            m = re.fullmatch(r"\{(colors|rounded|typography)\.([a-z0-9-]+)\}", val_str)
            if val_str.startswith("{") and not m:
                errors.append(f"components.{comp}.{field}: malformed reference {val_str!r} in {DESIGN}")
            elif m and m.group(2) not in front.get(m.group(1), {}):
                errors.append(f"components.{comp}.{field}: {val_str} does not exist in {DESIGN}")

    # palette.rs against tokens.css
    for theme, block, block_name in (("dark", base, "base"), ("light", light, "light")):
        pal_vars = palette.get(theme, {})
        for prop, value in sorted(pal_vars.items()):
            if prop in tables.palette_only:
                continue
            if prop not in block:
                errors.append(
                    f"{prop}: emitted by {PALETTE} ({theme}) but not declared in {TOKENS} [{block_name}]"
                )
                continue
            drift = tables.known_drifts.get((theme, prop))
            if drift is not None:
                actual_pair = (norm_color(block[prop]), value)
                if actual_pair != drift:
                    css_val = block[prop]
                    errors.append(
                        f'{prop} [{block_name}]: known drift changed ({TOKENS} "{css_val}", {PALETTE} "{value}"); recorded {drift} — update or remove KNOWN_DRIFTS'
                    )
            elif norm_color(block[prop]) != value:
                css_val = block[prop]
                errors.append(
                    f'{prop}: {TOKENS} [{block_name}] "{css_val}" != {PALETTE} ({theme}) "{value}"'
                )
        for prop in tables.palette_only:
            if prop not in pal_vars:
                errors.append(
                    f"{prop}: listed in PALETTE_ONLY but {PALETTE} ({theme}) does not emit it"
                )
            if prop in block:
                errors.append(
                    f"{prop}: listed in PALETTE_ONLY but declared in {TOKENS} [{block_name}]"
                )

    return errors


def check_blocks(blocks: dict[str, dict[str, str]]) -> list[str]:
    """Checks preview blocks, reduce-motion blocks, and light-within-base invariant.

    Classic looks (`:root[data-surface=...]`) are intentionally unchecked because DESIGN.md
    does not state their values.
    """
    errors: list[str] = []
    if BASE_BLOCK not in blocks or LIGHT_BLOCK not in blocks:
        return [f"{TOKENS}: missing base or light block"]
    base = blocks[BASE_BLOCK]
    light = blocks[LIGHT_BLOCK]

    for sel, ref, ref_name in ((PREVIEW_DARK, base, "base"), (PREVIEW_LIGHT, light, "light")):
        if sel not in blocks:
            errors.append(f"{TOKENS}: missing preview block {sel!r}")
            continue
        for prop, value in blocks[sel].items():
            ref_val = ref.get(prop)
            if ref_val != value:
                errors.append(
                    f'{TOKENS} {sel} {prop}: "{value}" != [{ref_name}] "{ref_val}"'
                )

    duration_props = sorted(p for p in base if p.startswith("--brulion-duration"))
    for sel in (REDUCE_MOTION_MEDIA, REDUCE_MOTION_ATTR):
        if sel not in blocks:
            errors.append(f"{TOKENS}: missing reduce-motion block {sel!r}")
            continue
        block = blocks[sel]
        for prop in duration_props:
            if block.get(prop) != "0ms":
                val = block.get(prop)
                errors.append(f'{TOKENS} {sel} {prop}: expected "0ms", got "{val}"')
        if block.get("--brulion-press-scale") != "1":
            val = block.get("--brulion-press-scale")
            errors.append(f'{TOKENS} {sel} --brulion-press-scale: expected "1", got "{val}"')

    return errors


# ---------------------------------------------------------------- body checks (B1-B10)


def _extract_code_spans(body: list[tuple[int, str]]) -> list[tuple[int, str]]:
    """Extracts inline code spans across the body, respecting matching backtick run lengths."""
    if not body:
        return []
    text = "\n".join(line for _, line in body)
    first_line = body[0][0]
    spans: list[tuple[int, str]] = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] == "`":
            j = i
            while j < n and text[j] == "`":
                j += 1
            ticks = j - i
            close_pattern = "`" * ticks
            k = j
            found = -1
            while k < n:
                idx = text.find(close_pattern, k)
                if idx == -1:
                    break
                before_ok = idx == 0 or text[idx - 1] != "`"
                after_ok = idx + ticks == n or text[idx + ticks] != "`"
                if before_ok and after_ok:
                    found = idx
                    break
                k = idx + 1
            if found != -1:
                raw = text[j:found]
                if len(raw) >= 2 and raw[0] == " " and raw[-1] == " " and raw.strip():
                    raw = raw[1:-1]
                line_no = first_line + text[:i].count("\n")
                spans.append((line_no, raw))
                i = found + ticks
                continue
            i = j
        else:
            i += 1
    return spans


def _is_value_cell(cell: str) -> str | None:
    m = re.fullmatch(r"`([^`]+)`", cell.strip())
    if not m:
        return None
    val = m.group(1).strip()
    if re.fullmatch(r"#[0-9a-fA-F]{3,8}", val):
        return val
    if re.fullmatch(r"-?\d+(?:\.\d+)?(?:px|rem|ms|%)?", val):
        return val
    if re.fullmatch(r"cubic-bezier\([^)]+\)", val):
        return val
    return None


def _looks_like_code_identifier(span: str) -> bool:
    if not span or " " in span or "\n" in span:
        return False
    if span.startswith(("--", ".", ":", "[", "<", "#", "@", "var(")):
        return False
    if "/" in span:
        return True
    if "::" in span:
        return True
    if span.endswith("()"):
        return True
    if "_" in span and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", span):
        return True
    # camelCase (starts lowercase, contains uppercase)
    if re.search(r"^[a-z][a-z0-9]*[A-Z]", span):
        return True
    # PascalCase of two or more humps (e.g. SegmentedControl, ThemeColors)
    if re.fullmatch(r"[A-Z][a-z0-9]+(?:[A-Z][a-z0-9]*)+", span):
        return True
    # dotted identifier with a camelCase part (e.g. theme.getCssVariables)
    if "." in span and any(re.search(r"[a-z][A-Z]", part) for part in span.split(".")):
        return True
    # dotted RPC/event name with lowercase segments (e.g. app.bootstrap, theme.changed)
    # excluding plain filenames like tokens.css / palette.rs
    if re.fullmatch(r"[a-z]+\.[a-z]+", span) and not span.endswith(
        (".css", ".ts", ".tsx", ".rs", ".py", ".md", ".json", ".yml", ".sh")
    ):
        return True
    return False


def check_body(
    body: list[tuple[int, str]],
    front: dict,
    blocks: dict[str, dict[str, str]],
    root: pathlib.Path,
    tables: Tables,
) -> list[str]:
    errors: list[str] = []
    base = blocks.get(BASE_BLOCK, {})
    light = blocks.get(LIGHT_BLOCK, {})

    # B1: No retired name anywhere in the body.
    for line_no, line in body:
        for pattern, label in RETIRED_NAME_PATTERNS:
            m = re.search(pattern, line)
            if m:
                errors.append(
                    f"{DESIGN}:{line_no}: `{m.group(0)}` names a carrier that is gone ({label}); name the token or the file of today"
                )

    spans = _extract_code_spans(body)

    # B2 & B3: Token spans exist, and every base-block token is named literally or by prefix*.
    named_literals: set[str] = set()
    named_globs: list[str] = []
    for line_no, span in spans:
        if not span.startswith("--brulion-"):
            continue
        if "<" in span or "…" in span or " " in span:
            continue
        if span.endswith("*"):
            prefix = span[:-1]
            if not any(prop.startswith(prefix) for prop in base):
                errors.append(
                    f"{DESIGN}:{line_no}: `{span}` matches no token in {TOKENS} [base]"
                )
            else:
                named_globs.append(prefix)
        else:
            if span not in base:
                errors.append(
                    f"{DESIGN}:{line_no}: `{span}` is not declared in {TOKENS} [base]"
                )
            else:
                named_literals.add(span)

    for prop in sorted(base):
        if prop not in named_literals and not any(prop.startswith(p) for p in named_globs):
            errors.append(
                f"{prop}: declared in {TOKENS} [base] but never named in {DESIGN}'s body (neither literally nor by a `*` pattern)"
            )

    # B4, B5, B10: Markdown table rows.
    seen_value_rows: set[str] = set()
    table_components: dict[str, tuple[int, str]] = {}

    for line_no, line in body:
        stripped = line.strip()
        if not (stripped.startswith("|") and stripped.endswith("|")):
            continue
        cells = [c.strip() for c in stripped.strip("|").split("|")]
        if all(re.fullmatch(r":?-+:?", c) for c in cells if c):
            continue

        # B10: Components table row where 2nd cell is `web/src/components/...`
        if len(cells) >= 2:
            m_comp_path = re.fullmatch(r"`([^`]+)`", cells[1])
            if m_comp_path and m_comp_path.group(1).startswith(tables.components_dir + "/"):
                comp_path = m_comp_path.group(1)
                m_comp_name = re.fullmatch(r"`([A-Za-z_]\w*)`", cells[0])
                comp_name = m_comp_name.group(1) if m_comp_name else cells[0].strip()
                table_components[comp_name] = (line_no, comp_path)
                file_path = root / comp_path
                if not file_path.is_file():
                    errors.append(
                        f"{DESIGN}:{line_no}: component `{comp_name}` points to missing file `{comp_path}`"
                    )
                else:
                    comp_src = file_path.read_text(encoding="utf-8")
                    export_re = re.compile(
                        rf"\bexport\s+(?:function|const)\s+{re.escape(comp_name)}\b"
                    )
                    if not export_re.search(comp_src):
                        errors.append(
                            f"{DESIGN}:{line_no}: `{comp_path}` does not export `function {comp_name}` or `const {comp_name}`"
                        )

        # B4: Value rows (a cell holding one literal --brulion-* token, followed by 1 or 2 value cells).
        token_cells: list[tuple[int, str]] = []
        for idx, cell in enumerate(cells):
            toks = re.findall(r"`(--brulion-[a-z0-9-]+)`", cell)
            if len(toks) == 1 and "*" not in cell and "/" not in cell:
                token_cells.append((idx, toks[0]))
        if len(token_cells) == 1:
            t_idx, tok = token_cells[0]
            val_cells: list[str] = []
            for next_cell in cells[t_idx + 1 :]:
                val = _is_value_cell(next_cell)
                if val is not None:
                    val_cells.append(val)
                else:
                    break
            if len(val_cells) in (1, 2):
                seen_value_rows.add(tok)
                if tok not in base:
                    errors.append(f"{DESIGN}:{line_no}: value row names unknown token `{tok}`")
                else:
                    expected_base = base[tok]
                    doc_base = val_cells[0]
                    if doc_base.startswith("#"):
                        if norm_color(doc_base) != norm_color(expected_base):
                            errors.append(
                                f'{DESIGN}:{line_no}: {tok} base value "{doc_base}" != {TOKENS} [base] "{expected_base}"'
                            )
                    else:
                        if re.sub(r"\s+", " ", doc_base) != re.sub(r"\s+", " ", expected_base):
                            errors.append(
                                f'{DESIGN}:{line_no}: {tok} base value "{doc_base}" != {TOKENS} [base] "{expected_base}"'
                            )
                if len(val_cells) == 2:
                    if tok not in light:
                        errors.append(
                            f"{DESIGN}:{line_no}: value row gives light value for `{tok}` not declared in {TOKENS} [light]"
                        )
                    else:
                        expected_light = light[tok]
                        doc_light = val_cells[1]
                        if doc_light.startswith("#"):
                            if norm_color(doc_light) != norm_color(expected_light):
                                errors.append(
                                    f'{DESIGN}:{line_no}: {tok} light value "{doc_light}" != {TOKENS} [light] "{expected_light}"'
                                )
                        else:
                            if re.sub(r"\s+", " ", doc_light) != re.sub(
                                r"\s+", " ", expected_light
                            ):
                                errors.append(
                                    f'{DESIGN}:{line_no}: {tok} light value "{doc_light}" != {TOKENS} [light] "{expected_light}"'
                                )

    # B5: Required value rows.
    for tok in tables.value_row_tokens:
        if tok not in seen_value_rows:
            errors.append(
                f"{tok}: required by VALUE_ROW_TOKENS to have a value row in {DESIGN} but none was found"
            )

    # B10 completeness: every non-test *.tsx in components_dir must have a row.
    comp_dir = root / tables.components_dir
    if comp_dir.is_dir():
        table_paths = {path for _, path in table_components.values()}
        for tsx in sorted(comp_dir.glob("*.tsx")):
            if tsx.name.endswith(".test.tsx"):
                continue
            rel = f"{tables.components_dir}/{tsx.name}"
            if rel not in table_paths:
                errors.append(
                    f"{rel}: shared component file has no row in {DESIGN}'s Shared components table"
                )

    # B6: Hex spans are known front-matter / tokens.css / historical values.
    known_hex = {norm_color(v) for v in front.get("colors", {}).values()}
    for blk in (base, light):
        for val in blk.values():
            for m in re.finditer(r"#[0-9a-fA-F]{3,8}\b", val):
                known_hex.add(norm_color(m.group(0)))

    # B7: Known shadow values (containing rgba().
    known_shadows: set[str] = set()
    for blk in (base, light):
        for val in blk.values():
            if "rgba(" in val.lower():
                known_shadows.add(norm_shadow(val))

    # B8 & B9: Paths and code identifiers.
    root_entries = {p.name for p in root.iterdir()} if root.is_dir() else set()
    symbol_file_cache: dict[str, str] = {}

    for line_no, span in spans:
        # B6: hex colour span
        if re.fullmatch(r"#[0-9a-fA-F]{3,8}", span):
            normed = norm_color(span)
            if normed not in known_hex and span.lower() not in tables.historical_hex:
                errors.append(
                    f"{DESIGN}:{line_no}: `{span}` is no value of the front matter or of {TOKENS}"
                )
            continue

        # B7: shadow span
        if "rgba(" in span.lower():
            if norm_shadow(span) not in known_shadows:
                errors.append(
                    f"{DESIGN}:{line_no}: shadow `{span}` matches no token in {TOKENS}"
                )
            continue

        # B8: repository paths
        if (
            " " not in span
            and "\n" not in span
            and "/" in span
            and not span.startswith(("/", "."))
            and "*" not in span
            and "<" not in span
        ):
            first_seg = span.split("/", 1)[0]
            if first_seg in root_entries:
                if not (root / span).exists():
                    errors.append(f"{DESIGN}:{line_no}: path `{span}` does not exist in the repository")
                continue

        # B9: code identifiers
        if _looks_like_code_identifier(span):
            if span in tables.css_keywords or span in table_components:
                continue
            if span in tables.symbols:
                sym_file, expected_text = tables.symbols[span]
                full = root / sym_file
                if not full.is_file():
                    errors.append(
                        f"{DESIGN}:{line_no}: symbol `{span}` references missing file `{sym_file}`"
                    )
                else:
                    if sym_file not in symbol_file_cache:
                        symbol_file_cache[sym_file] = full.read_text(encoding="utf-8")
                    if expected_text not in symbol_file_cache[sym_file]:
                        errors.append(
                            f"{DESIGN}:{line_no}: symbol `{span}` expected `{expected_text}` in `{sym_file}`"
                        )
            else:
                errors.append(
                    f"{DESIGN}:{line_no}: identifier `{span}` is not in SYMBOLS, components table, or CSS_KEYWORDS"
                )

    return errors


# ---------------------------------------------------------------- self-tests


def _build_fixture_palette(
    *,
    dark_bg: str = "0x000000",
    light_bg: str = "0xfbfcfd",
    dark_sunken: str = "0x141417",
    light_sunken: str = "0xf0f2f5",
    light_scrim_alpha: str = "0.54",
    rename_layers: bool = False,
    bad_put: bool = False,
) -> str:
    layers_name = "layer_defaults" if rename_layers else "layers"
    extra_put = '    put("weird", Rgb::from_hex(0x112233));\n' if bad_put else ""
    return f"""
const fn {layers_name}(bg: Rgb, bg_sunken: Rgb) -> Surface {{
    Surface {{
        bg,
        bg_sunken,
        bg_rail: bg_sunken,
        bg_pane: bg_sunken,
    }}
}}

pub fn surface(name: &str, dark: bool) -> Surface {{
    if dark && name == "nocny2" {{
        let mut s = layers(Rgb::from_hex({dark_bg}), Rgb::from_hex({dark_sunken}));
        s.bg_rail = Rgb::from_hex(0x08080a);
        return s;
    }}
    if !dark && name == "papier2" {{
        let mut s = layers(Rgb::from_hex({light_bg}), Rgb::from_hex({light_sunken}));
        s.bg_rail = Rgb::from_hex(0xe9ecf0);
        return s;
    }}
    unreachable!()
}}

pub fn accent(name: &str, custom: &str, dark: bool, s: &Surface, new_look: bool) -> Accent {{
    if new_look && true {{
        if dark {{
            return Accent {{ accent: Rgb::from_hex(0xff7a66), on_accent: Rgb::from_hex(0x1a0703) }};
        }}
        return Accent {{ accent: Rgb::from_hex(0xb8461c), on_accent: WHITE }};
    }}
    unreachable!()
}}

pub fn text_colors(dark: bool, surface_name: &str) -> TextColors {{
    if dark && surface_name == "nocny2" {{
        return TextColors {{ fg: Rgb::from_hex(0xededf0), link: Rgb::from_hex(0x86b7ff) }};
    }}
    if !dark && surface_name == "papier2" {{
        return TextColors {{ fg: Rgb::from_hex(0x1f2430), link: Rgb::from_hex(0x2a5fc0) }};
    }}
    unreachable!()
}}

pub const fn syntax_colors(dark: bool) -> SyntaxColors {{
    if dark {{
        SyntaxColors {{ r#type: Rgb::from_hex(0x6fd0dc) }}
    }} else {{
        SyntaxColors {{ r#type: Rgb::from_hex(0x09626e) }}
    }}
}}

pub const fn agent_bg_alpha(dark: bool) -> f64 {{
    if dark {{ 0.13 }} else {{ 0.10 }}
}}

pub fn roles(dark: bool, surface_name: &str, a: &Accent, t: &TextColors) -> Roles {{
    if surface_name == "nocny2" || surface_name == "papier2" {{
        let agent = if dark {{ Rgb::from_hex(0xb9a2ff) }} else {{ Rgb::from_hex(0x6a4bd6) }};
        return Roles {{
            tick_edit: a.accent,
            tick_conflict: t.link,
            agent,
        }};
    }}
    unreachable!()
}}

pub fn modal_scrim(dark: bool, s: &Surface, t: &TextColors) -> Scrim {{
    if dark {{
        Scrim {{ color: Rgb::from_hex(0x080a10), alpha: 0.60 }}
    }} else {{
        Scrim {{ color: over(t.fg, 0.22, s.bg), alpha: {light_scrim_alpha} }}
    }}
}}

pub fn palette_map() -> BTreeMap<String, String> {{
    let mut m = BTreeMap::new();
    let mut put = |name: &str, c: Rgb| {{ m.insert(name.to_string(), to_hex(c)); }};
    put("bg", s.bg);
    put("bgSunken", s.bg_sunken);
    put("bgRail", s.bg_rail);
    put("fg", t.fg);
    put("accent", a.accent);
    put("syntaxType", syntax.r#type);
{extra_put}    m.insert("scrimModal".to_string(), to_hex_argb(scrim.color, scrim.alpha));
    m.insert("agentBg".to_string(), to_hex_argb(r.agent, agent_bg_alpha(dark)));
    m
}}

pub fn new_look_tokens(dark: bool) -> BTreeMap<String, String> {{
    let mut m = BTreeMap::new();
    let mut put = |name: &str, c: Rgb, alpha: f64| {{ m.insert(name.to_string(), to_hex(c)); }};
    if dark {{
        let ink = Rgb::from_hex(0xededf0);
        put("bgHover", ink, 0.07);
        put("primary", ink, 1.0);
        return m;
    }}
    let ink = Rgb::from_hex(0x1f2430);
    put("bgHover", ink, 0.05);
    put("primary", ink, 1.0);
    m
}}

pub fn css_var_name(token: &str) -> String {{ token.to_string() }}
pub fn argb_to_css_color(value: &str) -> String {{ value.to_string() }}
impl ThemeColors {{
    pub fn css_variables(&self) -> BTreeMap<String, String> {{
        let _ = ("fgOnAccent", "accentOn");
        BTreeMap::new()
    }}
}}
"""


def _build_fixture(
    *,
    paper_layer2: str = "#f0f2f5",
    light_css_sunken: str = "#f0f2f5",
    light_css_scrim: str = "#cbd0d88a",
    dark_css_hover: str = "#ededf012",
    extra_css_base: str = "",
    extra_front_color: str = "",
    drop_front_color: bool = False,
    drop_css_bg: bool = False,
    drop_css_agent_bg: bool = False,
    body_extra: str = "",
    z_modal_doc: str = "90",
    z_modal_css: str = "90",
) -> tuple[str, str, str, Tables]:
    fm_lines = [
        "---",
        "name: Fixture",
        'description: "Nocny zeszyt — żółć, gęś, źdźbło"',
        "colors:",
    ]
    if not drop_front_color:
        fm_lines.append('  ground: "#000000"')
    fm_lines += [
        '  layer-0: "#08080a"',
        '  layer-2: "#141417"',
        '  ink: "#ededf0"',
        '  coral: "#ff7a66"',
        '  syntax-type: "#6fd0dc"',
        '  paper: "#fbfcfd"',
        '  paper-layer-0: "#e9ecf0"',
        f'  paper-layer-2: "{paper_layer2}"',
        '  paper-ink: "#1f2430"',
        '  paper-coral: "#b8461c"',
        '  paper-syntax-type: "#09626e"',
    ]
    if extra_front_color:
        fm_lines.append(extra_front_color)
    fm_lines += [
        "typography:",
        "  body:",
        '    fontFamily: "Inter, sans-serif"',
        '    fontSize: "14px"',
        "rounded:",
        '  xs: "4px"',
        "spacing:",
        '  "1": "4px"',
        "components:",
        "  btn:",
        '    textColor: "{colors.ink}"',
        '    rounded: "{rounded.xs}"',
        "---",
        "Zażółć gęślą jaźń: `--brulion-bg` and `--brulion-bg-*` and `--brulion-fg` and `--brulion-accent` and `--brulion-syntax-type` and `--brulion-agent-bg` and `--brulion-scrim-modal` and `--brulion-font-ui` and `--brulion-text-body` and `--brulion-radius-xs` and `--brulion-space-1` and `--brulion-duration` and `--brulion-press-scale`.",
        "",
        "| Token | Value |",
        "|---|---|",
        f"| `--brulion-z-modal` | `{z_modal_doc}` |",
        "| `--brulion-duration` | `200ms` |",
        "| `--brulion-press-scale` | `0.96` |",
        "",
        "| Component | File |",
        "|---|---|",
        "| `Button` | `web/src/components/Button.tsx` |",
    ]
    if body_extra:
        fm_lines.append(body_extra)
    doc = "\n".join(fm_lines) + "\n"

    bg_line = "" if drop_css_bg else "  --brulion-bg: #000000;\n"
    agent_bg_line = "" if drop_css_agent_bg else "  --brulion-agent-bg: #b9a2ff21;\n"
    css = f"""
:root,
:root[data-theme='dark'] {{
{bg_line}  --brulion-bg-rail: #08080a;
  --brulion-bg-sunken: #141417;
  --brulion-bg-hover: {dark_css_hover};
  --brulion-fg: #ededf0;
  --brulion-accent: #ff7a66;
  --brulion-syntax-type: #6fd0dc;
{agent_bg_line}  --brulion-scrim-modal: #080a1099;
  --brulion-font-ui: Inter, sans-serif;
  --brulion-text-body: 0.875rem;
  --brulion-radius-xs: 4px;
  --brulion-space-1: 4px;
  --brulion-z-modal: {z_modal_css};
  --brulion-duration: 200ms;
  --brulion-press-scale: 0.96;
{extra_css_base}}}

:root[data-theme='light'] {{
  --brulion-bg: #fbfcfd;
  --brulion-bg-rail: #e9ecf0;
  --brulion-bg-sunken: {light_css_sunken};
  --brulion-bg-hover: #1f24300d;
  --brulion-fg: #1f2430;
  --brulion-accent: #b8461c;
  --brulion-syntax-type: #09626e;
  --brulion-agent-bg: #6a4bd61a;
  --brulion-scrim-modal: {light_css_scrim};
}}

@media (prefers-reduced-motion: reduce) {{
  :root {{
    --brulion-duration: 0ms;
    --brulion-press-scale: 1;
  }}
}}

:root[data-reduce-motion='true'] {{
  --brulion-duration: 0ms;
  --brulion-press-scale: 1;
}}

[data-surface-preview='nocny2'] {{
  --brulion-bg: #000000;
}}

[data-surface-preview='papier2'] {{
  --brulion-bg: #fbfcfd;
}}
"""
    tables = Tables(
        color_map=(
            ("--brulion-bg", "ground", "paper"),
            ("--brulion-bg-rail", "layer-0", "paper-layer-0"),
            ("--brulion-bg-sunken", "layer-2", "paper-layer-2"),
            ("--brulion-fg", "ink", "paper-ink"),
            ("--brulion-accent", "coral", "paper-coral"),
            ("--brulion-syntax-type", "syntax-type", "paper-syntax-type"),
        ),
        tint_map=(("--brulion-bg-hover", ("ink", 7), ("paper-ink", 5)),),
        code_only={
            "--brulion-agent-bg": "agent tint",
            "--brulion-scrim-modal": "modal scrim",
        },
        type_map=(("--brulion-text-body", "body"),),
        type_code_only={},
        font_map=(("--brulion-font-ui", ("body",)),),
        other_families={
            "--brulion-font-": "typography",
            "--brulion-text-": "typography",
            "--brulion-radius-": "rounded",
            "--brulion-space-": "spacing",
            "--brulion-duration": "motion",
            "--brulion-press-scale": "motion",
        },
        document_only={"name": "name", "description": "desc", "components": "recipes"},
        known_drifts={("light", "--brulion-scrim-modal"): ("#cbd0d88a", "#cbccd08a")},
        palette_only={"--brulion-primary": "palette only"},
        historical_hex=frozenset({"#85858e"}),
        value_row_tokens=("--brulion-z-modal", "--brulion-duration", "--brulion-press-scale"),
        symbols={"applyThemeCssVars": ("web/src/styles/theme.ts", "export function applyThemeCssVars(")},
        css_keywords=frozenset({"currentColor"}),
        components_dir="__nonexistent_components_dir__",
    )
    return doc, css, _build_fixture_palette(), tables


def run_self_tests() -> None:
    # 1. Consistent fixture gives no error (and preserves Polish UTF-8 text).
    doc, css, pal_src, tables = _build_fixture()
    front, body_start = parse_front_matter(doc)
    blocks = parse_css_blocks(css)
    pal = evaluate_palette(pal_src)
    body = list(enumerate(doc.split("\n"), start=1))[body_start:]
    errs = check_tokens(front, blocks, pal, tables) + check_blocks(blocks)
    expect("self-test: consistent fixture has zero token/block errors", errs == [], "\n".join(errs))
    expect(
        "self-test: Polish diacritics preserved in front matter and body spans",
        front["description"] == "Nocny zeszyt — żółć, gęś, źdźbło"
        and any(s == "--brulion-bg" for _, s in _extract_code_spans(body)),
    )

    # 2. Changed hex in front matter, light stylesheet, and palette -> 1 error naming key, values, files.
    doc2, css2, pal2, t2 = _build_fixture(paper_layer2="#f3f5f7")
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: changed hex in front matter fails with key, values and files",
        len(e) == 1
        and "colors.paper-layer-2" in e[0]
        and "#f3f5f7" in e[0]
        and "#f0f2f5" in e[0]
        and DESIGN in e[0]
        and TOKENS in e[0],
        "\n".join(e),
    )

    doc2, css2, pal2, t2 = _build_fixture(light_css_sunken="#f1f2f3")
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: changed hex in light stylesheet fails naming tokens.css and both values",
        len(e) == 2
        and any("colors.paper-layer-2" in x and "#f1f2f3" in x and TOKENS in x for x in e)
        and any("--brulion-bg-sunken" in x and "#f1f2f3" in x and PALETTE in x for x in e),
        "\n".join(e),
    )

    doc2, css2, _, t2 = _build_fixture()
    pal_bad = evaluate_palette(_build_fixture_palette(light_sunken="0xf1f2f3"))
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), pal_bad, t2)
    expect(
        "self-test: changed hex in palette.rs fails with 1 error naming key, values and files",
        len(e) == 1
        and "--brulion-bg-sunken" in e[0]
        and "#f0f2f5" in e[0]
        and "#f1f2f3" in e[0]
        and TOKENS in e[0]
        and PALETTE in e[0],
        "\n".join(e),
    )

    # 3. Missing key in front matter and missing property in stylesheet.
    doc2, css2, pal2, t2 = _build_fixture(drop_front_color=True)
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: COLOR_MAP row whose front-matter key is gone fails",
        any("colors.ground" in x and "missing" in x for x in e),
        "\n".join(e),
    )

    doc2, css2, pal2, t2 = _build_fixture(drop_css_bg=True)
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: mapped property removed from stylesheet fails",
        any("--brulion-bg" in x and "not declared" in x for x in e),
        "\n".join(e),
    )

    # 4. Unmapped new token in stylesheet, unmapped new colour in front matter, palette variable missing in stylesheet.
    doc2, css2, pal2, t2 = _build_fixture(extra_css_base="  --brulion-new-thing: #123456;\n")
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: unmapped new token in stylesheet fails",
        len(e) == 1 and "--brulion-new-thing" in e[0],
        "\n".join(e),
    )

    doc2, css2, pal2, t2 = _build_fixture(extra_css_base="  --brulion-z-bogus: 77;\n")
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: undeclared --brulion-z-* token in stylesheet fails",
        len(e) == 1 and "--brulion-z-bogus" in e[0],
        "\n".join(e),
    )

    doc2, css2, pal2, t2 = _build_fixture(extra_front_color='  new-colour: "#abcdef"')
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: unmapped new colour in front matter fails",
        len(e) == 1 and "colors.new-colour" in e[0],
        "\n".join(e),
    )

    doc2, css2, pal2, t2 = _build_fixture(drop_css_agent_bg=True)
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: variable palette emits but stylesheet lacks fails",
        any("--brulion-agent-bg" in x and "emitted by" in x for x in e),
        "\n".join(e),
    )

    # 5. Tint off by one & Rust rounding.
    expect(
        "self-test: Rust half-away-from-zero rounding (tint #ededf0 @ 7% == #ededf012, 12.5 -> 13)",
        tint("#ededf0", 7) == "#ededf012" and rust_round(12.5) == 13 and rust_round(2.5) == 3,
    )
    doc2, css2, pal2, t2 = _build_fixture(dark_css_hover="#ededf013")
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: tint off by one fails",
        any("--brulion-bg-hover" in x and "#ededf012" in x for x in e),
        "\n".join(e),
    )

    # 6. Known drift fixed on one side fails until entry removed.
    doc2, css2, pal2, t2 = _build_fixture(light_css_scrim="#cbccd08a")
    e = check_tokens(parse_front_matter(doc2)[0], parse_css_blocks(css2), evaluate_palette(pal2), t2)
    expect(
        "self-test: known drift fixed on one side fails until KNOWN_DRIFTS is updated",
        len(e) == 1 and "known drift changed" in e[0],
        "\n".join(e),
    )

    # 7. Malformed front matter + CRLF accepted and equal to LF.
    for label, bad_fm in (
        ("unterminated string", '---\nname: "oops\n---\n'),
        ("duplicate key", "---\nname: a\nname: b\n---\n"),
        ("tab indentation", "---\ncolors:\n\ta: \"#000000\"\n---\n"),
        ("odd indentation", "---\ncolors:\n   a: \"#000000\"\n---\n"),
        ("no closing ---", "---\nname: a\n"),
    ):
        threw = False
        try:
            parse_front_matter(bad_fm)
        except FrontMatterError:
            threw = True
        expect(f"self-test: malformed front matter ({label}) raises FrontMatterError", threw)

    crlf_doc = doc.replace("\n", "\r\n")
    expect(
        "self-test: CRLF front matter parses identically to LF",
        parse_front_matter(crlf_doc) == parse_front_matter(doc),
    )

    # 8. Malformed stylesheet.
    for label, bad_css in (
        ("unbalanced brace", ":root { --a: 1; "),
        ("duplicate property", ":root { --a: 1; --a: 2; }"),
    ):
        threw = False
        try:
            parse_css_blocks(bad_css)
        except StylesheetError:
            threw = True
        expect(f"self-test: malformed stylesheet ({label}) raises StylesheetError", threw)

    # 9. PaletteShapeError on renamed anchor and unknown put() shape.
    for label, bad_pal in (
        ("renamed anchor", _build_fixture_palette(rename_layers=True)),
        ("unknown put() shape", _build_fixture_palette(bad_put=True)),
    ):
        threw = False
        try:
            evaluate_palette(bad_pal)
        except PaletteShapeError:
            threw = True
        expect(f"self-test: palette.rs ({label}) raises PaletteShapeError", threw)

    # 10. Body checks: retired name, unknown token, stacking value row mismatch, unknown hex, missing path, unknown identifier, missing component row.
    def _body_errs(body_extra: str = "", z_modal_doc: str = "90", comp_dir: str = "__none__") -> list[str]:
        d, c, _, t = _build_fixture(body_extra=body_extra, z_modal_doc=z_modal_doc)
        t = t._replace(components_dir=comp_dir)
        f, bstart = parse_front_matter(d)
        blks = parse_css_blocks(c)
        b = list(enumerate(d.split("\n"), start=1))[bstart:]
        return check_body(b, f, blks, ROOT, t)

    expect("self-test: body B1 flags retired name", any("Theme.scrim" in x for x in _body_errs("Uses `Theme.scrim`.")))
    expect("self-test: body B2 flags unknown token", any("--brulion-nope" in x for x in _body_errs("Reads `--brulion-nope`.")))
    expect("self-test: body B4 flags stacking value row mismatch", any("--brulion-z-modal" in x for x in _body_errs(z_modal_doc="99")))
    expect("self-test: body B6 flags unknown hex span", any("#123456" in x for x in _body_errs("Swatch `#123456`.")))
    expect("self-test: body B8 flags missing repo path", any("web/src/does-not-exist.ts" in x for x in _body_errs("See `web/src/does-not-exist.ts`.")))
    expect("self-test: body B9 flags unknown identifier", any("bogusHelperName" in x for x in _body_errs("Calls `bogusHelperName`.")))
    expect(
        "self-test: body B10 flags component file without a row",
        any("Modal.tsx" in x for x in _body_errs(comp_dir="web/src/components")),
    )


def main() -> int:
    run_self_tests()

    design_text = normalize_newlines((ROOT / DESIGN).read_text(encoding="utf-8"))
    tokens_text = normalize_newlines((ROOT / TOKENS).read_text(encoding="utf-8"))
    palette_text = normalize_newlines((ROOT / PALETTE).read_text(encoding="utf-8"))

    front, body_start = parse_front_matter(design_text)
    blocks = parse_css_blocks(tokens_text)
    palette = evaluate_palette(palette_text)
    body = list(enumerate(design_text.split("\n"), start=1))[body_start:]

    token_errors = check_tokens(front, blocks, palette, REPO_TABLES)
    expect(
        "DESIGN.md, tokens.css and palette.rs agree",
        not token_errors,
        "\n".join(token_errors),
    )

    block_errors = check_blocks(blocks)
    expect(
        "tokens.css keeps its preview and reduce-motion blocks in step",
        not block_errors,
        "\n".join(block_errors),
    )

    body_errors = check_body(body, front, blocks, ROOT, REPO_TABLES)
    expect(
        "DESIGN.md's body names only carriers that exist",
        not body_errors,
        "\n".join(body_errors),
    )

    print(f"\ntst_design_tokens: {'FAILED, ' + str(failed) + ' failure(s)' if failed else 'all passed'}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
