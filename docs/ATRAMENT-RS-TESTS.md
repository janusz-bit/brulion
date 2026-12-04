# Atrament's tests in Rust

Every test function of the C++ Atrament (`tests/atrament/`) against the Rust port (`rust/crates/atrament-*`, docs/RUST.md "Phase 8"): the Rust test that checks the same thing, or the reason none does. The map is how the port is judged complete: each C++ test either has a counterpart or a recorded reason.

One row per C++ test function (a `_data` function is part of its test; `init`, `cleanup` and `initTestCase` are left out). The columns:

* **Rust counterpart** — `crate/tests/file.rs::fn_name` for an integration test, `crate/src/file.rs::tests::fn_name` for a unit test, a script such as `rust/crates/atrament-winit/check-ime.sh` for a check against a real display server, or an example; crate paths are relative to `rust/crates/`.
* **Status** — *ported*: a Rust test checks the same scenario and assertions (the note says what it leaves out, if anything); *covered by*: a Rust test of another scope checks the assertions (the note says how, and what it does not check); *not ported*: no Rust test checks it.
* **Reason / note** — why a test is not ported, or what differs.

Rust tests are matched by what they check, not by name: the Rust names are descriptive snake_case, and most Rust test files name the C++ file they port in their `//!` header.

**Keeping it current.** A new or changed C++ test in `tests/atrament/` adds or updates its row; a new Rust test that ports one changes that row's counterpart and status (and the summary below); a Rust test with no C++ counterpart goes under its directory's "Rust tests without a C++ test". The check scripts (`rust/crates/atrament-winit/check-*.sh`) run outside `cargo test`: `check-window.sh` (the gallery, GPU against CPU, on Xvfb and headless weston), `check-atspi.sh` (the AccessKit tree over AT-SPI), `check-services.sh` (the system clipboard and primary selection on X11 and sway, xdg-open, the decoder, decorations), `check-ime.sh` with `atrament-winit/tests/sway.rs` (input-method-v2 through a headless sway).

Mapped at commit `304f647da` (branch `t3/atrament-rs-platforms`).

## Summary

| Directory | C++ test functions | Ported | Covered by | Not ported |
|---|---:|---:|---:|---:|
| [base](#base) | 21 | 20 | 0 | 1 |
| [scene](#scene) | 33 | 33 | 0 | 0 |
| [raster](#raster) | 59 | 59 | 0 | 0 |
| [layout](#layout) | 40 | 40 | 0 | 0 |
| [text](#text) | 93 | 93 | 0 | 0 |
| [gpu](#gpu) | 52 | 11 | 0 | 41 |
| [ui](#ui) | 217 | 167 | 5 | 45 |
| [freedesktop](#freedesktop) | 80 | 18 | 11 | 51 |
| [wayland](#wayland) | 33 | 1 | 11 | 21 |
| [x11](#x11) | 22 | 0 | 4 | 18 |
| [web](#web) | 36 | 0 | 0 | 36 |
| [win32](#win32) | 63 | 0 | 0 | 63 |
| [android](#android) | 26 | 0 | 0 | 26 |
| [qt](#qt) | 65 | 0 | 0 | 65 |
| [qtloop](#qtloop) | 6 | 0 | 0 | 6 |
| [editor](#editor) | 324 | 0 | 0 | 324 |
| [views](#views) | 425 | 0 | 0 | 425 |
| *framework (base … ui) without the WebGL2 renderer and the GPU hook* | *490* | *423* | *5* | *62* |
| **all** | **1595** | **442** | **31** | **1122** |

The framework (base, scene, raster, layout, text, gpu, ui) is meant to be ported whole; its *not ported* rows are the work left (`gpu`'s include the WebGL2 renderer and the GPU hook of the platforms still to come). The other directories are the C++'s own platforms, the Qt host and the app built on Atrament: replaced (winit, AccessKit), not yet in Rust (wave 3/4) or Phase 9.

## base

`rust/crates/atrament-base`.

### tst_atrament_base.cpp

`tests/atrament/base/tst_atrament_base.cpp` — 21 functions: 20 ported, 0 covered by, 1 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rectIntersection` | `atrament-base/tests/base.rs::rect_intersection` | ported | All 4 data rows |
| `rectUnionAndInset` | `atrament-base/tests/base.rs::rect_union_and_inset` | ported |  |
| `cornersClamp` | `atrament-base/tests/base.rs::corners_clamp` | ported |  |
| `colorHex` | `atrament-base/tests/base.rs::color_hex` | ported |  |
| `colorHsl` | `atrament-base/tests/base.rs::color_hsl` | ported | Red compared with a `fuzzy` helper that mimics QCOMPARE's fuzzy float compare |
| `colorOklch` | `atrament-base/tests/base.rs::color_oklch` | ported |  |
| `arenaAlignmentAndReuse` | `atrament-base/tests/base.rs::arena_alignment_and_reuse` | ported | `used()` checked as `>= 27`, not `== 27` (bumpalo's accounting); adds a third reset that keeps the grown capacity |
| `arenaDestructorsNewestFirst` | `atrament-base/tests/base.rs::arena_boxes_run_their_destructors` | ported | Adapted: Rust has no destructor list (ownership/`ArenaBox` drop replaces it), so it checks that ArenaBoxes drop in ownership order (3, 1, 2). Newest-first order and "the arena's destructor runs what is left" are not asserted because they do not apply |
| `arenaLargeAllocation` | `atrament-base/tests/base.rs::arena_large_allocation` | ported |  |
| `arenaVector` | `atrament-base/tests/base.rs::arena_vector` | ported | The `Arena::current() == nullptr` check and the heap fallback with no current arena are left out: Rust has no thread-local current arena (the arena is passed explicitly) |
| `fnCallsInArena` | — | not ported | No `Fn<>` type in atrament-base: Rust closures (or `ArenaBox<dyn Fn>`) replace the C++ arena-backed callable, so there is nothing to test (captures, empty `Fn`, copies sharing the target) |
| `coverageFullPixels` | `atrament-base/tests/base.rs::coverage_full_pixels` | ported |  |
| `coverageHalfPixel` | `atrament-base/tests/base.rs::coverage_half_pixel` | ported |  |
| `coverageCircleArea` | `atrament-base/tests/base.rs::coverage_circle_area` | ported |  |
| `coverageQuadArea` | `atrament-base/tests/base.rs::coverage_quad_area` | ported |  |
| `coverageContoursWithoutMoveTo` | `atrament-base/tests/base.rs::coverage_contours_without_move_to` | ported |  |
| `coverageWindingOfHole` | `atrament-base/tests/base.rs::coverage_winding_of_hole` | ported |  |
| `coverageClipsOutside` | `atrament-base/tests/base.rs::coverage_clips_outside` | ported |  |
| `coverageFillRule` | `atrament-base/tests/base.rs::coverage_fill_rule` | ported | All 15 data rows |
| `coverageFillRuleKeepsEdges` | `atrament-base/tests/base.rs::coverage_fill_rule_keeps_edges` | ported |  |
| `hashStable` | `atrament-base/tests/base.rs::hash_stable` | ported | Hashes UTF-8 `str`, not UTF-16; also checks the FNV-1a reference vectors |

### Rust tests without a C++ test

* `atrament-base/tests/base.rs::text_difference_on_character_boundaries` — `text_difference` on UTF-8: a change never splits a multi-byte character at its start or end; empty and emoji cases. The C++ `textDifference` (`base/textdiff.h`, UTF-16) has no test of its own.

## scene

`rust/crates/atrament-scene`.

### tst_atrament_scene.cpp

`tests/atrament/scene/tst_atrament_scene.cpp` — 16 functions: 16 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `atlasInsertsOnce` | `atrament-scene/tests/scene.rs::atlas_inserts_once` | ported |  |
| `atlasTilesNeverOverlap` | `atrament-scene/tests/scene.rs::atlas_tiles_never_overlap` | ported |  |
| `atlasBlitsPixels` | `atrament-scene/tests/scene.rs::atlas_blits_pixels` | ported |  |
| `atlasEmptyBitmap` | `atrament-scene/tests/scene.rs::atlas_empty_bitmap` | ported |  |
| `atlasNewPageWhenFull` | `atrament-scene/tests/scene.rs::atlas_new_page_when_full` | ported |  |
| `atlasHugeTileOwnPage` | `atrament-scene/tests/scene.rs::atlas_huge_tile_own_page` | ported |  |
| `atlasGarbageCollection` | `atrament-scene/tests/scene.rs::atlas_garbage_collection` | ported |  |
| `atlasRejectsWrongFormat` | `atrament-scene/tests/scene.rs::atlas_rejects_wrong_format` | ported |  |
| `pathBounds` | `atrament-scene/tests/scene.rs::path_bounds` | ported |  |
| `sceneBoundsUnderMask` | `atrament-scene/tests/scene.rs::scene_bounds_under_mask` | ported |  |
| `damageOfTheSameSceneIsNone` | `atrament-scene/tests/scene.rs::damage_of_the_same_scene_is_none` | ported |  |
| `damageOfAChangedPrimitive` | `atrament-scene/tests/scene.rs::damage_of_a_changed_primitive` | ported |  |
| `damageWhateverTheOrder` | `atrament-scene/tests/scene.rs::damage_whatever_the_order` | ported |  |
| `damageOfNewAndGonePrimitivesCutByTheirMasks` | `atrament-scene/tests/scene.rs::damage_of_new_and_gone_primitives_cut_by_their_masks` | ported |  |
| `damageOfEveryKind` | `atrament-scene/tests/scene.rs::damage_of_every_kind` | ported |  |
| `damageOfAChangeAmidManyKeptInOrder` | `atrament-scene/tests/scene.rs::damage_of_a_change_amid_many_kept_in_order` | ported |  |

### tst_atrament_vector.cpp

`tests/atrament/scene/tst_atrament_vector.cpp` — 17 functions: 17 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `curvesFlattenedWithinTolerance` | `atrament-scene/tests/vector.rs::curves_flattened_within_tolerance` | ported |  |
| `transformApplied` | `atrament-scene/tests/vector.rs::transform_applied` | ported |  |
| `arcsFollowSvg` | `atrament-scene/tests/vector.rs::arcs_follow_svg` | ported |  |
| `roundedRectsAndEllipses` | `atrament-scene/tests/vector.rs::rounded_rects_and_ellipses` | ported |  |
| `lineStrokeAreaWithCaps` | `atrament-scene/tests/vector.rs::line_stroke_area_with_caps` | ported | All 3 data rows (butt, round, square) |
| `strokeOfOneWinding` | `atrament-scene/tests/vector.rs::stroke_of_one_winding` | ported |  |
| `joins` | `atrament-scene/tests/vector.rs::joins` | ported |  |
| `closedOutlineHasAHole` | `atrament-scene/tests/vector.rs::closed_outline_has_a_hole` | ported |  |
| `dashesAndDots` | `atrament-scene/tests/vector.rs::dashes_and_dots` | ported |  |
| `malformedStrokes` | `atrament-scene/tests/vector.rs::malformed_strokes` | ported |  |
| `pathDataCommands` | `atrament-scene/tests/vector.rs::path_data_commands` | ported | All 10 data rows |
| `pathDataStopsAtAMistake` | `atrament-scene/tests/vector.rs::path_data_stops_at_a_mistake` | ported |  |
| `iconOfTheSubset` | `atrament-scene/tests/vector.rs::icon_of_the_subset` | ported |  |
| `iconSkipsWhatIsNotDrawn` | `atrament-scene/tests/vector.rs::icon_skips_what_is_not_drawn` | ported |  |
| `malformedIcons` | `atrament-scene/tests/vector.rs::malformed_icons` | ported |  |
| `outlineCachedPerSize` | `atrament-scene/tests/vector.rs::outline_cached_per_size` | ported |  |
| `everyAppIconReads` | `atrament-scene/tests/vector.rs::every_app_icon_reads` | ported |  |

### Rust tests without a C++ test

* `atrament-scene/src/svgreader.rs::tests::numbers_as_the_cpp_reads_them` — the SVG number reader reads as the C++ does: exponents, signs glued to numbers, an exponent without digits; non-finite values and a lone "-" rejected.
* (`atrament-scene/src/svgreader.rs::tests::entities_decoded` ports tst_atrament_svgdocument's `entitiesDecoded`: see raster.)

## raster

`rust/crates/atrament-raster` (byte-exact against the C++ through `oracle/`).

### tst_atrament_raster.cpp

`tests/atrament/raster/tst_atrament_raster.cpp` — 40 functions: 40 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `clearsToClearColor` | `atrament-raster/tests/raster.rs::clears_to_clear_color` | ported |  |
| `blendOverArithmetic` | `atrament-raster/tests/raster.rs::blend_over_arithmetic` | ported |  |
| `quadInteriorExact` | `atrament-raster/tests/raster.rs::quad_interior_exact` | ported |  |
| `quadHalfPixelEdges` | `atrament-raster/tests/raster.rs::quad_half_pixel_edges` | ported |  |
| `roundedQuadSymmetryAndArea` | `atrament-raster/tests/raster.rs::rounded_quad_symmetry_and_area` | ported |  |
| `cornerRadiiClamped` | `atrament-raster/tests/raster.rs::corner_radii_clamped` | ported |  |
| `perCornerRadii` | `atrament-raster/tests/raster.rs::per_corner_radii` | ported |  |
| `bordersPerSide` | `atrament-raster/tests/raster.rs::borders_per_side` | ported |  |
| `translucentBorderOverFill` | `atrament-raster/tests/raster.rs::translucent_border_over_fill` | ported |  |
| `borderOnlyKeepsInside` | `atrament-raster/tests/raster.rs::border_only_keeps_inside` | ported |  |
| `roundedBorderRing` | `atrament-raster/tests/raster.rs::rounded_border_ring` | ported |  |
| `gradientEndpoints` | `atrament-raster/tests/raster.rs::gradient_endpoints` | ported |  |
| `gradientPremultiplied` | `atrament-raster/tests/raster.rs::gradient_premultiplied` | ported |  |
| `shadowFalloff` | `atrament-raster/tests/raster.rs::shadow_falloff` | ported |  |
| `shadowZeroBlurIsSharp` | `atrament-raster/tests/raster.rs::shadow_zero_blur_is_sharp` | ported |  |
| `shadowMalformed` | `atrament-raster/tests/raster.rs::shadow_malformed` | ported |  |
| `monochromeSprite` | `atrament-raster/tests/raster.rs::monochrome_sprite` | ported | The `QVERIFY(tile)` is an `unwrap()`. |
| `monochromeSpriteAtPageEdge` | `atrament-raster/tests/raster.rs::monochrome_sprite_at_page_edge` | ported |  |
| `colorSpriteBilinear` | `atrament-raster/tests/raster.rs::color_sprite_bilinear` | ported |  |
| `colorSpriteOpacityAndGrey` | `atrament-raster/tests/raster.rs::color_sprite_opacity_and_grey` | ported |  |
| `pictureCopyAndSource` | `atrament-raster/tests/raster.rs::picture_copy_and_source` | ported |  |
| `pictureRoundedCorners` | `atrament-raster/tests/raster.rs::picture_rounded_corners` | ported |  |
| `pictureMalformed` | `atrament-raster/tests/raster.rs::picture_malformed` | ported |  |
| `pathArea` | `atrament-raster/tests/raster.rs::path_area` | ported |  |
| `pathWinding` | `atrament-raster/tests/raster.rs::path_winding` | ported |  |
| `pathMalformed` | `atrament-raster/tests/raster.rs::path_malformed` | ported |  |
| `pathFillRule` | `atrament-raster/tests/raster.rs::path_fill_rule` | ported |  |
| `pathPixelsTouched` | `atrament-raster/tests/raster.rs::path_pixels_touched` | ported |  |
| `straightUnderline` | `atrament-raster/tests/raster.rs::straight_underline` | ported |  |
| `wavyUnderline` | `atrament-raster/tests/raster.rs::wavy_underline` | ported |  |
| `maskClipping` | `atrament-raster/tests/raster.rs::mask_clipping` | ported |  |
| `damageClipping` | `atrament-raster/tests/raster.rs::damage_clipping` | ported |  |
| `viewWithStride` | `atrament-raster/tests/raster.rs::view_with_stride` | ported |  |
| `malformedViewDrawsNothing` | `atrament-raster/tests/raster.rs::malformed_view_draws_nothing` | ported | The null-memory view is a 399-pixel slice in Rust (a slice cannot be null); the C++ checks that a torn target's `view().data` is null (and non-null once whole) are not ported: Rust's `RasterTarget::view()` has no null view. The torn target drawing nothing is checked. |
| `primitivesOutsideOrMalformed` | `atrament-raster/tests/raster.rs::primitives_outside_or_malformed` | ported |  |
| `hugeQuadStaysExact` | `atrament-raster/tests/raster.rs::huge_quad_stays_exact` | ported |  |
| `occlusionChangesNothing` | `atrament-raster/tests/raster.rs::occlusion_changes_nothing` | ported |  |
| `replayedRowsMatchComputed` | `atrament-raster/tests/raster.rs::replayed_rows_match_computed` | ported |  |
| `deterministic` | `atrament-raster/tests/raster.rs::deterministic` | ported |  |
| `uiFrameTime` | `atrament-raster/tests/uiframe.rs::ui_frame_is_the_cpp_frame`, `atrament-raster/examples/uiframe.rs` | ported | The same synthetic 1280 × 800 frame (7 013 primitives, built in tests/support/uiframe.rs). The Rust test is stricter on the result: exactly the C++'s 6 124 drawn primitives and 3 508 175 pixels, and the C++ frame's FNV-1a pixel hash. The example measures the time (fastest of 15, mean of 30) for comparison with oracle/run.sh by hand. The C++ CPU-time limit (< 12 ms at -O2) is not asserted anywhere. |

### tst_atrament_svgdocument.cpp

`tests/atrament/raster/tst_atrament_svgdocument.cpp` — 19 functions: 19 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `sizeOfTheDocument` | `atrament-raster/tests/svgdocument.rs::size_of_the_document` | ported |  |
| `coloursOfTheShapes` | `atrament-raster/tests/svgdocument.rs::colours_of_the_shapes` | ported |  |
| `opacities` | `atrament-raster/tests/svgdocument.rs::opacities` | ported |  |
| `transforms` | `atrament-raster/tests/svgdocument.rs::transforms` | ported |  |
| `fittedAsPreserveAspectRatioSays` | `atrament-raster/tests/svgdocument.rs::fitted_as_preserve_aspect_ratio_says` | ported |  |
| `inlineStyle` | `atrament-raster/tests/svgdocument.rs::inline_style` | ported |  |
| `notSupportedShowsACard` | `atrament-raster/tests/svgdocument.rs::not_supported_shows_a_card` | ported |  |
| `malformedAndOversized` | `atrament-raster/tests/svgdocument.rs::malformed_and_oversized` | ported |  |
| `entitiesDecoded` | `atrament-scene/src/svgreader.rs::tests::entities_decoded` | ported | In the atrament-scene crate, where the SVG reader lives; adds a Polish-text row. |
| `colourValues` | `atrament-raster/tests/svgdocument.rs::colour_values` | ported |  |
| `eachTransformFunction` | `atrament-raster/tests/svgdocument.rs::each_transform_function` | ported |  |
| `strokeStyles` | `atrament-raster/tests/svgdocument.rs::stroke_styles` | ported |  |
| `onlyWhatIsDrawn` | `atrament-raster/tests/svgdocument.rs::only_what_is_drawn` | ported |  |
| `sizeEdgeCases` | `atrament-raster/tests/svgdocument.rs::size_edge_cases` | ported |  |
| `viewBoxPlacement` | `atrament-raster/tests/svgdocument.rs::view_box_placement` | ported |  |
| `sharedReader` | `atrament-raster/tests/svgdocument.rs::shared_reader` | ported |  |
| `basicShapesAsPaths` | `atrament-raster/tests/svgdocument.rs::basic_shapes_as_paths` | ported |  |
| `fillRule` | `atrament-raster/tests/svgdocument.rs::fill_rule` | ported |  |
| `evenOddGolden` | `atrament-raster/tests/svgdocument.rs::even_odd_golden` | ported |  |

### Rust tests without a C++ test

* `atrament-raster/tests/goldens.rs::cpu_renderer_matches_the_cpp_goldens` — every scene of `tests/atrament/gpucases.h`, whole and within a damage rectangle, drawn by the Rust CPU renderer against the C++ CPU renderer's pixels (dumped by `atrament-raster/oracle/dump.cpp`), within 2 levels a channel. The C++ has no such test: its CPU renderer is the reference itself.

## layout

`rust/crates/atrament-layout`.

### tst_atrament_layout.cpp

`tests/atrament/layout/tst_atrament_layout.cpp` — 40 functions: 40 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `emptyAndInvalid` | `atrament-layout/tests/layout.rs::empty_and_invalid` | ported |  |
| `fixedSizes` | `atrament-layout/tests/layout.rs::fixed_sizes` | ported |  |
| `grow` | `atrament-layout/tests/layout.rs::grow` | ported | All 7 rows; checks each item's x and width only (CHECK_RECT also checks y 0 and height 20). |
| `shrink` | `atrament-layout/tests/layout.rs::shrink` | ported | All 7 rows; checks each item's x and width only (CHECK_RECT also checks y 0 and height 20). |
| `automaticMinimumOfText` | `atrament-layout/tests/layout.rs::automatic_minimum_of_text` | ported |  |
| `scrollContainerDoesNotPushParent` | `atrament-layout/tests/layout.rs::scroll_container_does_not_push_parent` | ported |  |
| `columnHeightFollowsWrappedText` | `atrament-layout/tests/layout.rs::column_height_follows_wrapped_text` | ported |  |
| `iconAndWrappingText` | `atrament-layout/tests/layout.rs::icon_and_wrapping_text` | ported |  |
| `nestedTenDeep` | `atrament-layout/tests/layout.rs::nested_ten_deep` | ported |  |
| `containerSizedByContent` | `atrament-layout/tests/layout.rs::container_sized_by_content` | ported |  |
| `fitContentRowWraps` | `atrament-layout/tests/layout.rs::fit_content_row_wraps` | ported |  |
| `fitContentColumnHeightAtItsWidth` | `atrament-layout/tests/layout.rs::fit_content_column_height_at_its_width` | ported |  |
| `fitContentItemOfARowHeightAtItsWidth` | `atrament-layout/tests/layout.rs::fit_content_item_of_a_row_height_at_its_width` | ported |  |
| `fitContentItemWithBrittleCells` | `atrament-layout/tests/layout.rs::fit_content_item_with_brittle_cells` | ported |  |
| `justifyContent` | `atrament-layout/tests/layout.rs::justify_content` | ported | All 12 rows; checks both items' x only (CHECK_RECT also checks y, width and height). |
| `autoMargins` | `atrament-layout/tests/layout.rs::auto_margins` | ported |  |
| `alignItems` | `atrament-layout/tests/layout.rs::align_items` | ported |  |
| `reverseDirections` | `atrament-layout/tests/layout.rs::reverse_directions` | ported |  |
| `gaps` | `atrament-layout/tests/layout.rs::gaps` | ported |  |
| `wrapAndAlignContent` | `atrament-layout/tests/layout.rs::wrap_and_align_content` | ported | All 6 rows; checks x, y and height (not the fixed width 80). |
| `alignContentOverflow` | `atrament-layout/tests/layout.rs::align_content_overflow` | ported |  |
| `columnWrap` | `atrament-layout/tests/layout.rs::column_wrap` | ported |  |
| `percentages` | `atrament-layout/tests/layout.rs::percentages` | ported |  |
| `aspectRatio` | `atrament-layout/tests/layout.rs::aspect_ratio` | ported |  |
| `paddingAndBorder` | `atrament-layout/tests/layout.rs::padding_and_border` | ported |  |
| `displayNone` | `atrament-layout/tests/layout.rs::display_none` | ported |  |
| `absoluteChildren` | `atrament-layout/tests/layout.rs::absolute_children` | ported |  |
| `measureArguments` | `atrament-layout/tests/layout.rs::measure_arguments` | ported | `compute()` with available spaces is `compute_in()` in Rust. |
| `contentSize` | `atrament-layout/tests/layout.rs::content_size` | ported |  |
| `absoluteCoordinates` | `atrament-layout/tests/layout.rs::absolute_coordinates` | ported |  |
| `malformedInput` | `atrament-layout/tests/layout.rs::malformed_input` | ported |  |
| `cachePerCompute` | `atrament-layout/tests/layout.rs::cache_per_compute` | ported |  |
| `clearAndRebuild` | `atrament-layout/tests/layout.rs::clear_and_rebuild` | ported |  |
| `browserScenes` | `atrament-layout/tests/browser.rs::as_chromium_lays_them_out` | ported | Every row (≥ 54 scenes) read from the C++ test's source by tests/support, same 0.02 px tolerance against Chromium; one test collects every failure instead of one data row each. |
| `tenThousandNodes` | `atrament-layout/tests/speed.rs::ten_thousand_nodes`, `atrament-layout/examples/bench.rs` | ported | Same tree and rects, plus the measure-call count (5 000). examples/bench.rs measures the time (oracle/bench.cpp times the C++). The C++ limit (compute < 5 ms at -O2) is not asserted. |
| `memoKeepsTheBrowserScenes` | `atrament-layout/tests/memo.rs::memo_keeps_the_browser_scenes` | ported |  |
| `memoMissesEveryStyleField` | `atrament-layout/tests/memo.rs::memo_misses_every_style_field` | ported |  |
| `memoMissesAnotherSpaceTreeOrKey` | `atrament-layout/tests/memo.rs::memo_misses_another_space_tree_or_key` | ported |  |
| `memoNeverKeepsALeafWithoutKey` | `atrament-layout/tests/memo.rs::memo_never_keeps_a_leaf_without_key` | ported | The three zero memo counters as one `MemoStats::default()` comparison. |
| `memoForgetsWhatAFrameDidNotUse` | `atrament-layout/tests/memo.rs::memo_forgets_what_a_frame_did_not_use` | ported |  |

## text

`rust/crates/atrament-text`. Positions are UTF-8 byte offsets (`usize`), so the C++ rows with lone UTF-16 surrogates or negative offsets cannot be written; the functions that had such rows are ported without them (noted per row).

### tst_atrament_text_boxes.cpp

`tests/atrament/text/tst_atrament_text_boxes.cpp` — 16 functions: 16 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `glyphRectsAroundGlyphs` | `atrament-text/tests/boxes.rs::glyph_rects_around_glyphs` | ported |  |
| `glyphRectsAcrossLines` | `atrament-text/tests/boxes.rs::glyph_rects_across_lines` | ported |  |
| `glyphRectsTallestRun` | `atrament-text/tests/boxes.rs::glyph_rects_tallest_run` | ported |  |
| `glyphRectsOwnFontsNotFallbacks` | `atrament-text/tests/boxes.rs::glyph_rects_own_fonts_not_fallbacks` | ported |  |
| `glyphRectsEdges` | `atrament-text/tests/boxes.rs::glyph_rects_edges` | ported | The range {-5, 2} is asked as {0, 2}, because a `usize` offset cannot be negative. |
| `boxReservesRoom` | `atrament-text/tests/boxes.rs::box_reserves_room` | ported |  |
| `boxRaisesTheLine` | `atrament-text/tests/boxes.rs::box_raises_the_line` | ported |  |
| `boxWrapsAsOneUnit` | `atrament-text/tests/boxes.rs::box_wraps_as_one_unit` | ported |  |
| `boxNarrowerLineKeepsItWhole` | `atrament-text/tests/boxes.rs::box_narrower_line_keeps_it_whole` | ported |  |
| `objectReplacementBreaks` | `atrament-text/tests/boxes.rs::object_replacement_breaks` | ported |  |
| `caretStops` | `atrament-text/tests/boxes.rs::caret_stops` | ported | Leaves out `previousCaretStop(-4)` (negative offset). The plain-text loop walks char boundaries, not every UTF-16 unit. |
| `hitTestsSeeOneCluster` | `atrament-text/tests/boxes.rs::hit_tests_see_one_cluster` | ported |  |
| `upDownSkipBoxes` | `atrament-text/tests/boxes.rs::up_down_skip_boxes` | ported | Loops over char boundaries rather than every UTF-16 unit. |
| `cacheKnowsBoxes` | `atrament-text/tests/boxes.rs::cache_knows_boxes` | ported |  |
| `rewrapKeepsBoxes` | `atrament-text/tests/boxes.rs::rewrap_keeps_boxes` | ported |  |
| `malformedBoxes` | `atrament-text/tests/boxes.rs::malformed_boxes` | ported |  |

### tst_atrament_text_fonts.cpp

`tests/atrament/text/tst_atrament_text_fonts.cpp` — 16 functions: 16 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `faceInfo` | `atrament-text/tests/fonts.rs::face_info` | ported | All 12 rows. The C++ `hbFont`/`hbFace` checks become `font(face).is_some()`, since there is no HarfBuzz in Rust. |
| `matching` | `atrament-text/tests/fonts.rs::matching` | ported | All 16 rows. |
| `matchingAgain` | `atrament-text/tests/fonts.rs::matching_again` | ported |  |
| `unknownFamily` | `atrament-text/tests/fonts.rs::unknown_family` | ported |  |
| `fallback` | `atrament-text/tests/fonts.rs::fallback` | ported | Leaves out `faceFor(0xD800)`, a lone surrogate that a `char` cannot hold. |
| `fallbackWithoutFamilies` | `atrament-text/tests/fonts.rs::fallback_without_families` | ported |  |
| `otherFallbacksAnswerAnew` | `atrament-text/tests/fonts.rs::other_fallbacks_answer_anew` | ported |  |
| `generation` | `atrament-text/tests/fonts.rs::generation` | ported | All 12 rows. |
| `addFontsFindsTheNewGlyph` | `atrament-text/tests/fonts.rs::add_fonts_finds_the_new_glyph` | ported | `hb_font_get_nominal_glyph` becomes `nominal_glyph`. |
| `addFontsTwiceGivesTheSameFaces` | `atrament-text/tests/fonts.rs::add_fonts_twice_gives_the_same_faces` | ported |  |
| `metrics` | `atrament-text/tests/fonts.rs::metrics` | ported |  |
| `invalidFaces` | `atrament-text/tests/fonts.rs::invalid_faces` | ported | `hbFont`/`hbFace` become `font()`. |
| `malformedData` | `atrament-text/tests/fonts.rs::malformed_data` | ported | All 9 rows. The noise comes from an LCG instead of `mt19937`. A surviving face is shaped through `layout_paragraph` rather than `hb_shape`. Leaves out `addFontData(nullptr)`, because an `Arc` cannot be null. |
| `missingFile` | `atrament-text/tests/fonts.rs::missing_file` | ported |  |
| `fontFilesInAFolder` | `atrament-text/tests/fonts.rs::font_files_in_a_folder` | ported |  |
| `fontFilesInAFolderInNameOrder` | `atrament-text/tests/fonts.rs::font_files_in_a_folder_in_name_order` | ported |  |

### tst_atrament_text_glyphs.cpp

`tests/atrament/text/tst_atrament_text_glyphs.cpp` — 14 functions: 14 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `capitalA` | `atrament-text/tests/glyphs.rs::capital_a` | ported | All 3 sizes. |
| `space` | `atrament-text/tests/glyphs.rs::space` | ported |  |
| `subpixelVariants` | `atrament-text/tests/glyphs.rs::subpixel_variants` | ported |  |
| `coverageScales` | `atrament-text/tests/glyphs.rs::coverage_scales` | ported |  |
| `otherOutlines` | `atrament-text/tests/glyphs.rs::other_outlines` | ported |  |
| `invalidInput` | `atrament-text/tests/glyphs.rs::invalid_input` | ported |  |
| `atlasCaches` | `atrament-text/tests/glyphs.rs::atlas_caches` | ported | The second `TextSystem` gets its own copy of the fonts; in C++ the two systems share one collection. |
| `atlasTiles` | `atrament-text/tests/glyphs.rs::atlas_tiles` | ported |  |
| `glyphImageInvalid` | `atrament-text/tests/glyphs.rs::glyph_image_invalid` | ported | `TextSystem(nullptr)` becomes `TextSystem::new(FontCollection::new())`. |
| `layoutCacheHits` | `atrament-text/tests/glyphs.rs::layout_cache_hits` | ported |  |
| `layoutCacheGenerations` | `atrament-text/tests/glyphs.rs::layout_cache_generations` | ported |  |
| `layoutAfterFontsAdded` | `atrament-text/tests/glyphs.rs::layout_after_fonts_added` | ported | Fonts are added through `fonts_mut()`, not a shared `shared_ptr` collection. |
| `layoutCacheRewraps` | `atrament-text/tests/glyphs.rs::layout_cache_rewraps` | ported |  |
| `layoutCacheKeys` | `atrament-text/tests/glyphs.rs::layout_cache_keys` | ported |  |

### tst_atrament_text_layout.cpp

`tests/atrament/text/tst_atrament_text_layout.cpp` — 31 functions: 31 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `shapingPolish` | `atrament-text/tests/layout.rs::shaping_polish` | ported |  |
| `decomposedComposes` | `atrament-text/tests/layout.rs::decomposed_composes` | ported |  |
| `kerning` | `atrament-text/tests/layout.rs::kerning` | ported |  |
| `features` | `atrament-text/tests/layout.rs::features` | ported |  |
| `fallbackRuns` | `atrament-text/tests/layout.rs::fallback_runs` | ported | The C++ finds the emoji by its high surrogate 0xD83D; Rust checks a char range instead. |
| `ligatureCarets` | `atrament-text/tests/layout.rs::ligature_carets` | ported |  |
| `wrapPolish` | `atrament-text/tests/layout.rs::wrap_polish` | ported | All 6 rows. |
| `wrapLongWord` | `atrament-text/tests/layout.rs::wrap_long_word` | ported |  |
| `wrapNarrowerThanAGrapheme` | `atrament-text/tests/layout.rs::wrap_narrower_than_a_grapheme` | ported |  |
| `mandatoryBreaks` | `atrament-text/tests/layout.rs::mandatory_breaks` | ported |  |
| `trailingNewline` | `atrament-text/tests/layout.rs::trailing_newline` | ported |  |
| `contentWidths` | `atrament-text/tests/layout.rs::content_widths` | ported |  |
| `carets` | `atrament-text/tests/layout.rs::carets` | ported | Leaves out `caretX(-3)` (negative offset). Offsets inside a character's bytes stand in for "inside a surrogate pair". Loops over char boundaries. |
| `hitTestsRoundTrip` | `atrament-text/tests/layout.rs::hit_tests_round_trip` | ported | All 5 rows. |
| `hitTestsOutside` | `atrament-text/tests/layout.rs::hit_tests_outside` | ported |  |
| `selection` | `atrament-text/tests/layout.rs::selection` | ported | The range {-100, 100} is asked as {0, 100} (negative offset). |
| `selectionAcrossBreaks` | `atrament-text/tests/layout.rs::selection_across_breaks` | ported |  |
| `upDown` | `atrament-text/tests/layout.rs::up_down` | ported | The C++ -1 ("no line") becomes `None`. |
| `affinityAtWrap` | `atrament-text/tests/layout.rs::affinity_at_wrap` | ported |  |
| `rewrapMatches` | `atrament-text/tests/layout.rs::rewrap_matches` | ported | All 6 rows. |
| `aligned` | `atrament-text/tests/layout.rs::aligned` | ported | All 6 rows, including the `TextSystem` part. |
| `maxLines` | `atrament-text/tests/layout.rs::max_lines` | ported | All 6 rows, including the `TextSystem` part. |
| `ellipsisWidth` | `atrament-text/tests/layout.rs::ellipsis_width` | ported | All 5 rows, including the `TextSystem` part. |
| `ellipsisInItsLinesStyle` | `atrament-text/tests/layout.rs::ellipsis_in_its_lines_style` | ported |  |
| `emptyText` | `atrament-text/tests/layout.rs::empty_text` | ported |  |
| `severalFonts` | `atrament-text/tests/layout.rs::several_fonts` | ported |  |
| `lineHeightOverride` | `atrament-text/tests/layout.rs::line_height_override` | ported |  |
| `tabs` | `atrament-text/tests/layout.rs::tabs` | ported |  |
| `malformed` | `atrament-text/tests/layout.rs::malformed` | ported | Leaves out the lone-surrogate text `u"a\xD800b\xDC00\xD83D"`. The run of length -4 becomes 0. A run boundary inside a character's bytes stands in for one inside a surrogate pair. |
| `emptyCollection` | `atrament-text/tests/layout.rs::empty_collection` | ported |  |
| `timing` | `atrament-text/tests/layout.rs::timing` | ported | A benchmark: it prints the times and asserts only the line counts, as the C++ does. |

### tst_atrament_text_segmentation.cpp

`tests/atrament/text/tst_atrament_text_segmentation.cpp` — 10 functions: 10 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `readCodepoints` | `atrament-text/tests/segmentation.rs::read_chars` | ported | Covers `ą`, `😀`, `x` and the end of the text. Leaves out the lone 0xD800 and 0xDC00 reads and the negative start offset (-3). It adds a start inside a character's bytes and one past the end. |
| `graphemes` | `atrament-text/tests/segmentation.rs::graphemes` | ported | 29 of 32 rows. Leaves out "lone high surrogate", "lone surrogates swapped" and "high surrogate at the end". The never-between-surrogate-halves check becomes "never inside a character's bytes". |
| `graphemeInsideCluster` | `atrament-text/tests/segmentation.rs::grapheme_inside_cluster` | ported |  |
| `graphemeOutOfRange` | `atrament-text/tests/segmentation.rs::grapheme_out_of_range` | ported | Leaves out `next(-5)` and `isGraphemeBoundary(-1)` (negative offsets). `previous(-1)` becomes `previous(0)`. |
| `nextWordEnds` | `atrament-text/tests/segmentation.rs::next_word_ends` | ported | All 18 rows. |
| `previousWordStarts` | `atrament-text/tests/segmentation.rs::previous_word_starts` | ported | All 7 rows. |
| `wordsAt` | `atrament-text/tests/segmentation.rs::words_at` | ported | All 12 rows. |
| `wordsOnEmptyAndOutOfRange` | `atrament-text/tests/segmentation.rs::words_on_empty_and_out_of_range` | ported | Leaves out `nextWordEnd(-4)` (negative offset) and `nextWordEnd(u"\xD800\xD800")` (lone surrogates). |
| `breaks` | `atrament-text/tests/segmentation.rs::breaks` | ported | All 50 rows. |
| `breaksInvariants` | `atrament-text/tests/segmentation.rs::breaks_invariants` | ported | The "surrogates" row (`\xD800 \xDC00\xD83D`) becomes `\u{FFFD} \u{FFFD}`. The other 5 rows are kept. |

### tst_atrament_text_shift.cpp

`tests/atrament/text/tst_atrament_text_shift.cpp` — 6 functions: 6 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `superscriptRaised` | `atrament-text/tests/shift.rs::superscript_raised` | ported |  |
| `subscriptLowered` | `atrament-text/tests/shift.rs::subscript_lowered` | ported |  |
| `lineGrowsToHoldTheShift` | `atrament-text/tests/shift.rs::line_grows_to_hold_the_shift` | ported |  |
| `glyphRectsFollow` | `atrament-text/tests/shift.rs::glyph_rects_follow` | ported |  |
| `cacheAndRewrap` | `atrament-text/tests/shift.rs::cache_and_rewrap` | ported | Rewrapping goes through `rewrap_paragraph`, not `TextSystem::layout`. Leaves out the cache-identity checks: another shift gives another layout, the same runs give the cached one. The reason given ("TextSystem not ported yet") is stale: `src/system.rs` has `TextSystem`, and its key hashes `baseline_shift`. No Rust test checks that key. |
| `malformedShift` | `atrament-text/tests/shift.rs::malformed_shift` | ported |  |

### Rust tests without a C++ test

* `atrament-text/tests/boxes.rs::init_test_case`, `atrament-text/tests/layout.rs::init_test_case` — the bundled fonts load (the C++ `initTestCase` as a test).
* `atrament-text/tests/corpus.rs::the_cpp_engines_lines` — 200 Polish paragraphs at 320 and 180 px, laid out and rewrapped, line by line against the C++ engine's output (`tests/data/paragraphs.txt`).
* Bidirectional text, which the C++ does not have (`atrament-text/tests/bidi.rs`): `polish_alone_is_untouched`, `a_hebrew_phrase_in_a_polish_line`, `hit_tests_find_the_offsets_back`, `selections_are_cut_at_the_runs`, `a_hebrew_paragraph_with_polish_words`, `wrapping_in_the_texts_order`.
* Colour glyphs, which the C++ does not have (`atrament-text/tests/color.rs`): `the_face_has_colour_glyphs`, `a_solid_fill_where_the_outline_is`, `a_linear_gradient_from_red_to_blue`, `version_0_layers_in_order`, `colour_glyphs_go_into_colour_tiles`, `cbdt_bitmaps_scaled_to_the_size` (with `ATRAMENT_CBDT_FONT` only), `the_foreground_is_the_texts_colour`.

## gpu

`rust/crates/atrament-gpu` (wgpu 30 with the C++'s `atrament.wgsl`).

### tst_atrament_gpu.cpp

`tests/atrament/gpu/tst_atrament_gpu.cpp` — 21 functions: 11 ported, 0 covered by, 10 not ported.

All the single-scene cases (gpucases.h) are dumped by `rust/crates/atrament-raster/oracle/dump.cpp` into `atrament-raster/tests/goldens/` (17 scenes, listed in `tolerances.txt`: quads, quads-1, borders, gradients, shadows, shadows-1, monochrome-sprites, color-sprites, pictures, paths, underlines, the 5 masks rows, opaque-background-and-order). Each comes with the C++ CPU renderer's PNG and gpucases' tolerance. `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` draws every one with the wgpu renderer (a new renderer and builder for each scene, like the C++ `compare()`), reads it back and checks it with the same tolerance, allowed count and limit. It does not use the `-damage` variants, and neither does the C++ GPU test: those are checked by the CPU renderer in `atrament-raster/tests/goldens.rs`. With no adapter the Rust test prints a message and passes, where the C++ test skips. The multi-frame framecases.h cases have no Rust test, even though the renderer has the code for them (`RenderStats`, the `PageMirror` dirty and whole copies, `PictureMirror`, the `opacity` argument, the builder's path-atlas cache).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `quads` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported | Both clears (quads, quads-1) |
| `borders` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `gradients` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `shadows` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported | Both scenes (shadows, the malformed shadows-1) |
| `monochromeSprites` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `colorSprites` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `pictures` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `paths` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `underlines` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `masks` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported | All 5 data rows (masks-fractional, -whole-pixels, -thin, -outside, -empty) |
| `opaqueBackgroundAndOrder` | `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` | ported |  |
| `atlasChangesReachTheGpu` | — | not ported | No multi-frame test: goldens.rs draws each scene once with a new renderer, so changes to atlas pages between frames (dirty rectangle, new page, a collected page that is filled again) and `uploaded_bytes > 0` are never checked. The code exists (`PageMirror` in renderer.rs) |
| `oneTexelWideChange` | — | not ported | No test checks that only the dirty rectangle is uploaded (`RenderStats::uploaded_bytes == dirty w×h`). `upload_dirty` exists in renderer.rs |
| `picturesUploadedOnce` | — | not ported | No test checks the picture-texture caching (bytes uploaded once, `textures == 1`, nothing on the second frame). `sync_pictures` / `PictureMirror` exist |
| `opacity` | — | not ported | `GpuRenderer::render` takes `opacity`, but goldens.rs always passes 1.0, so a faded frame is never compared with the CPU's halved frame |
| `atlasSharedByTwoRenderers` | — | not ported | No test with two renderers on one atlas (the `clean_revision` check that forces a whole-page copy, `uploaded_bytes == 64×64`). `PageMirror::needs_whole` exists |
| `pathTilesCached` | — | not ported | No test checks that a redrawn path keeps its tile in the builder's path atlas (second frame uploads 0). The cache exists in frame.rs |
| `offscreenTargetKeepsTheLastFrame` | — | not ported | `Offscreen` exists and goldens.rs uses it, but only for one frame per target. No test draws two frames into one target and checks that it holds the second |
| `anInvalidFrameIsNeverSubmitted` | — | not ported | The feature is not in the Rust crate: `GpuRenderer` has no valid/invalid state and does not guard a frame the GPU rejects (wgpu's validation errors go to its uncaptured-error handler). A webgpu.h/wgpu-native-specific protection |
| `aCanvasOutsideTheBrowser` | — | not ported | The feature is not in the Rust crate: atrament-gpu creates no surfaces (atrament-winit makes them from a winit window) and has no `NativeSurface::Canvas` |
| `backendChosenByTheEnvironment` | — | not ported | The feature is not in the Rust crate: `BRULION_WEBGPU_BACKEND` is not read. `GpuContext::headless` takes wgpu's own `WGPU_BACKEND`/`WGPU_ADAPTER_NAME` (`*_from_env`), and no test covers that |

### tst_atrament_gpuframe.cpp

`tests/atrament/gpu/tst_atrament_gpuframe.cpp` — 6 functions: 0 ported, 0 covered by, 6 not ported.

`GpuFrameBuilder` (with batching through `joinable`/`overlaps`, the path atlas keyed by fill rule) is in `rust/crates/atrament-gpu/src/frame.rs`, but atrament-gpu has no `#[test]` in src and no test that looks at a `GpuFrame`'s batches or instances. The GPU goldens compare pixels only. Their scenes, opaque-background-and-order in particular, would catch a batch drawn out of order, but not how many batches there are or how they are laid out.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rowsOfTextMakeTwoBatches` | — | not ported | No Rust test of the batches (kinds, counts 10/40, `primitives == 50`) |
| `aPathsFillRuleIsItsOwnTile` | — | not ported | No Rust test of the path atlas's tile count per fill rule (the key includes the fill rule in frame.rs) |
| `overlappingPrimitivesKeepTheirOrder` | — | not ported | No Rust test of the batch kinds' order. The pixel goldens (`atrament-gpu/tests/goldens.rs`) catch wrong order only indirectly |
| `aPrimitiveJoinsPastWhatItDoesNotTouch` | — | not ported | No Rust test of a batch joined past primitives it does not touch (counts 2/1) |
| `differentTexturesStayApart` | — | not ported | No Rust test of one batch per atlas page |
| `instancesFollowTheirBatches` | — | not ported | No Rust test of batch offsets/strides or of where instances sit in `GpuFrame::instances` |

### tst_atrament_gpupresenter.cpp

`tests/atrament/gpu/tst_atrament_gpupresenter.cpp` — 7 functions: 0 ported, 0 covered by, 7 not ported.

The platforms' GPU hook: the frame on the GPU when asked for and possible, the CPU renderer's turn otherwise, a GPU that would not start remembered for a week. The winit host presents only through wgpu, with no CPU fallback and no remembered failure; the hook comes with the platforms of wave 3/4.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `offUnlessAskedFor` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |
| `aSurfaceThatCannotPresentLeavesTheCpu` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |
| `resetTriesAgain` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |
| `aPlatformWhoseDefaultIsTheGpu` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |
| `theGpuByDefaultFallsToTheCpu` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |
| `aGpuThatWouldNotStartIsRememberedForAWeek` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |
| `aRememberedFailureKeepsTheDefaultOnTheCpu` | — | not ported | Platform not yet in Rust: wave 3/4 (no GPU/CPU hook in the winit host) |

### tst_atrament_webgl2.cpp

`tests/atrament/gpu/tst_atrament_webgl2.cpp` — 18 functions: 0 ported, 0 covered by, 18 not ported.

The web platform's WebGL2 renderer (OpenGL ES 3.0 through EGL). Its scene cases are the ones the wgpu renderer passes in `atrament-gpu/tests/goldens.rs`; the web target itself, and with it a WebGL2 path, comes with the web platform.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `quads` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `borders` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `gradients` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `shadows` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `monochromeSprites` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `colorSprites` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `pictures` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `paths` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `underlines` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `masks` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `opaqueBackgroundAndOrder` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `atlasChangesReachTheGpu` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `oneTexelWideChange` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `picturesUploadedOnce` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `opacity` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `atlasSharedByTwoRenderers` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `pathTilesCached` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `picturesIdleLoseTheirTextures` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |

### Rust tests without a C++ test

* `rust/crates/atrament-winit/check-window.sh` (the gallery's `--check` in `atrament-winit/src/host.rs`) — one frame presented through wgpu on a real X11 (Xvfb) and Wayland (headless weston) surface, drawn again offscreen and by the CPU renderer, largest difference at most 2. The windowed counterpart of tst_atrament_gpu; it also covers the x11 and wayland window tests.

## ui

`rust/crates/atrament-ui` (GPUI's ownership, the C++'s behaviour).

### tst_atrament_accessibility.cpp

`tests/atrament/ui/tst_atrament_accessibility.cpp` — 20 functions: 20 ported, 0 covered by, 0 not ported.

(At the platform level, `rust/crates/atrament-winit/check-atspi.sh` reads the gallery's AccessKit tree over AT-SPI. It is the Rust stand-in for the C++ `tst_atrament_atspi`, not for these tests.)

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `nothingBuiltWhenDisabled` | `atrament-ui/tests/accessibility.rs::nothing_built_when_disabled` | ported | Left out: the frame arena sizes (no arena in Rust; the file header says so). |
| `treeOfASmallView` | `atrament-ui/tests/accessibility.rs::tree_of_a_small_view` | ported |  |
| `idsStayAcrossFrames` | `atrament-ui/tests/accessibility.rs::ids_stay_across_frames` | ported |  |
| `actionsReachListeners` | `atrament-ui/tests/accessibility.rs::actions_reach_listeners` | ported |  |
| `textInputThroughTheTree` | `atrament-ui/tests/accessibility.rs::text_input_through_the_tree` | ported | Offsets are UTF-8 bytes. |
| `listItems` | `atrament-ui/tests/accessibility.rs::list_items` | ported |  |
| `scrollIntoViewAndPages` | `atrament-ui/tests/accessibility.rs::scroll_into_view_and_pages` | ported |  |
| `eventsBetweenFrames` | `atrament-ui/tests/accessibility.rs::events_between_frames` | ported |  |
| `hitTest` | `atrament-ui/tests/accessibility.rs::hit_test` | ported |  |
| `dumpLines` | `atrament-ui/tests/accessibility.rs::dump_lines` | ported |  |
| `liveRegions` | `atrament-ui/tests/accessibility.rs::live_regions` | ported |  |
| `paneTitles` | `atrament-ui/tests/accessibility.rs::pane_titles` | ported |  |
| `valueTexts` | `atrament-ui/tests/accessibility.rs::value_texts` | ported |  |
| `textInputField` | `atrament-ui/tests/accessibility.rs::text_input_field` | ported | The data rows run as a loop. |
| `roleAndDescriptionChanges` | `atrament-ui/tests/accessibility.rs::role_and_description_changes` | ported |  |
| `focusedNodeFollowed` | `atrament-ui/tests/accessibility.rs::focused_node_followed` | ported |  |
| `scrollPages` | `atrament-ui/tests/accessibility.rs::scroll_pages` | ported | The data rows run as a loop. |
| `textAttributesOfStyledText` | `atrament-ui/tests/accessibility.rs::text_attributes_of_styled_text` | ported |  |
| `textAttributesAtRunBoundaries` | `atrament-ui/tests/accessibility.rs::text_attributes_at_run_boundaries` | ported | Left out: the "before the start" row (offsets are `usize`, so there is no −3; the file header says so). |
| `textAttributesOfATextInput` | `atrament-ui/tests/accessibility.rs::text_attributes_of_a_text_input` | ported |  |

### tst_atrament_align.cpp

`tests/atrament/ui/tst_atrament_align.cpp` — 5 functions: 5 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `aligned` | `atrament-ui/tests/align.rs::aligned` | ported |  |
| `wrappedLinesEachAligned` | `atrament-ui/tests/align.rs::wrapped_lines_each_aligned` | ported |  |
| `textInputAligned` | `atrament-ui/tests/align.rs::text_input_aligned` | ported |  |
| `lineClampEndsWithAnEllipsis` | `atrament-ui/tests/align.rs::line_clamp_ends_with_an_ellipsis` | ported |  |
| `nowrapCutAtItsBox` | `atrament-ui/tests/align.rs::nowrap_cut_at_its_box` | ported |  |

### tst_atrament_controls.cpp

`tests/atrament/ui/tst_atrament_controls.cpp` — 20 functions: 14 ported, 1 covered by, 5 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `switchToggles` | `atrament-ui/tests/controls.rs::switch_toggles` | ported |  |
| `switchShowsItsStateBeyondColour` | `atrament-ui/tests/controls.rs::switch_shows_its_state_beyond_colour` | ported | The check's position inside the "on" knob is not asserted, nor the knob leaving its off end. |
| `switchWithADescription` | `atrament-ui/tests/controls.rs::switch_with_a_description` | ported | Leaves out the check that the track sits on the middle of the row. |
| `segmentedPicks` | `atrament-ui/tests/controls.rs::segmented_picks` | ported |  |
| `segmentIcons` | — | not ported | `segmented()` in src/controls.rs takes the `icon: Option<&dyn Fn(usize) -> Option<AnyElement>>` argument, but every Rust caller (controls.rs, gallery.rs) passes `None`. No test checks an icon before its word, a segment without an icon, or a click on an icon picking its segment. |
| `checkBoxToggles` | `atrament-ui/tests/controls.rs::check_box_toggles` | ported | Leaves out the box's frame in the off colour while unchecked (none once checked) and the check mark (a white path wider than tall). |
| `sliderPressDragAndKeys` | `atrament-ui/tests/controls.rs::slider_press_drag_and_keys` | ported | The key steps start from another value. The second press-at-0.99-then-drag-past-the-end sequence and the plain `down` key are left out. |
| `sliderForScreenReaders` | `atrament-ui/tests/controls.rs::slider_for_screen_readers` | ported |  |
| `sliderValues` | `atrament-ui/tests/controls.rs::pure_functions` | ported | All 10 rows (`slider_value_at`), including the track of no width. |
| `sliderValueTexts` | `atrament-ui/tests/controls.rs::pure_functions` | ported | All 13 rows (`slider_value_text`). |
| `segmentKeys` | `atrament-ui/tests/controls.rs::pure_functions` | ported | All 7 rows (`segment_after_key`). |
| `sliderKeys` | `atrament-ui/tests/controls.rs::pure_functions` | ported | All 10 rows plus the key "a" (`slider_after_key`). |
| `sliderShares` | `atrament-ui/tests/controls.rs::pure_functions` | ported | Leaves out the case `slider_share(6, 2, 10) == 0.5` (a range not starting at 0). |
| `spinnerStandsStillWithReducedMotion` | `atrament-ui/tests/controls.rs::spinner_stands_still_with_reduced_motion` | ported | Leaves out the third still frame (+517 ms) and the bottom pixel being only the faint ring. |
| `titleBarMovesAndMaximizes` | `atrament-ui/tests/controls.rs::title_bar_moves_maximizes_and_closes` | ported | A press moves the window, a double click maximizes it, and the "Restore" button appears. Left out: a second double click restoring the window (and "Maximize" coming back), and the bar's Group node and its bounds. |
| `titleBarButtonsWhereThePlatformPutsThem` | — | not ported | `title_bar()` takes `TitleBarButtons` (leading/trailing), and `TestWindow.state().title_bar_buttons` exists, but no Rust test sets a layout other than the default. Untested: close alone on the right, close and minimize on the left with maximize on the right, the padding, gap and size from `ControlLook`, and minimize and maximize clicks never moving the window. Only the default order and a close/minimize click not moving the window are checked, in `title_bar_moves_maximizes_and_closes`. |
| `windowEdgesResize` | `atrament-ui/tests/controls.rs::title_bar_moves_maximizes_and_closes` | covered by | That test presses only 2 of the 11 edges and corners (Right and TopLeft). It does not check the press at 6.5 px inside the edge (the content's, no resize), nor that no edge press moves the window. |
| `titleBarGlyphsDrawn` | — | not ported | `paint_title_glyph` exists (minimize line, maximize square, two restore squares, close cross), but no test checks the ink at the points the C++ test samples. |
| `longTitleLeavesTheButtons` | — | not ported | The title is `line_clamp(1)` + `min_w_0`, but no test sets a title too long for the bar and checks that the buttons stay in place, the close button's right edge is at width − padding, and no title ink falls in the gap. |
| `rowsATouchTargetOnTouch` | — | not ported | `ControlLook.touch` and `toggle_row_height` (28 px, or 44 on touch) exist in src/controls.rs, but no test builds a switch and a check box with `touch: true` and checks their row heights. |

### tst_atrament_drag.cpp

`tests/atrament/ui/tst_atrament_drag.cpp` — 7 functions: 7 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `claimedDragIsTheElements` | `atrament-ui/tests/drag.rs::claimed_drag_is_the_elements` | ported |  |
| `claimedDragCancelled` | `atrament-ui/tests/drag.rs::claimed_drag_cancelled` | ported |  |
| `unclaimedDragScrolls` | `atrament-ui/tests/drag.rs::unclaimed_drag_scrolls` | ported |  |
| `dragAfterLongPress` | `atrament-ui/tests/drag.rs::drag_after_long_press` | ported |  |
| `longPressWithoutDragStaysStill` | `atrament-ui/tests/drag.rs::long_press_without_drag_stays_still` | ported |  |
| `edgeScrollSpeed` | `atrament-ui/tests/drag.rs::edge_scroll_speed_as_the_cpp`, `atrament-ui/src/edgescroll.rs::tests::edge_scroll_speed_along_the_edges` | ported | The first test has the C++ values one by one; the unit test adds a few of its own. |
| `edgeScrollerSteps` | `atrament-ui/tests/drag.rs::edge_scroller_steps` | ported |  |

### tst_atrament_frametiming.cpp

`tests/atrament/ui/tst_atrament_frametiming.cpp` — 4 functions: 0 ported, 0 covered by, 4 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `nothingWhileTracingIsOff` | — | not ported | The feature is not in the Rust crate: no `FrameTiming`, `FrameTimingCollector`, ring or `set_frame_timing_enabled`. `Window` keeps only the last `FrameStats` (`build_micros`, `present_micros`). |
| `eachFrameWithItsPhases` | — | not ported | Same: no per-frame timing with phase timestamps (laid out, prepainted, painted, present start/end) and no frame numbers in the record. |
| `aCollectorSeesOnlyWhatCameAfterIt` | — | not ported | Same: no frame-timing collector. |
| `theRingKeepsTheLatest` | — | not ported | Same: no frame-timing ring (`kFrameTimingCapacity`). |

### tst_atrament_inline.cpp

`tests/atrament/ui/tst_atrament_inline.cpp` — 14 functions: 14 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `glyphsDrawnAgainAfterTheAtlasDroppedThem` | `atrament-ui/tests/inline.rs::glyphs_drawn_again_after_the_atlas_dropped_them` | ported |  |
| `pillAroundGlyphs` | `atrament-ui/tests/inline.rs::pill_around_glyphs` | ported |  |
| `pillAcrossLines` | `atrament-ui/tests/inline.rs::pill_across_lines` | ported |  |
| `adjacentSpansOneShape` | `atrament-ui/tests/inline.rs::adjacent_spans_one_shape` | ported |  |
| `paddingInsetAndExtent` | `atrament-ui/tests/inline.rs::padding_inset_and_extent` | ported |  |
| `boxCorners` | `atrament-ui/tests/inline.rs::box_corners` | ported |  |
| `pixelsOfAPill` | `atrament-ui/tests/inline.rs::pixels_of_a_pill` | ported | Ranges in UTF-8 bytes. |
| `layersUnderASelection` | `atrament-ui/tests/inline.rs::layers_under_a_selection` | ported |  |
| `inlineObjectPainted` | `atrament-ui/tests/inline.rs::inline_object_painted` | ported |  |
| `inlineObjectInEms` | `atrament-ui/tests/inline.rs::inline_object_in_ems` | ported |  |
| `inlineObjectWrapsAsOneUnit` | `atrament-ui/tests/inline.rs::inline_object_wraps_as_one_unit` | ported |  |
| `spansAroundAnObject` | `atrament-ui/tests/inline.rs::spans_around_an_object` | ported | The UTF-16 ranges are mapped to byte ranges. |
| `linkOverAnObject` | `atrament-ui/tests/inline.rs::link_over_an_object` | ported |  |
| `maxLinesEndsWithAnEllipsis` | `atrament-ui/tests/inline.rs::max_lines_ends_with_an_ellipsis` | ported |  |

### tst_atrament_links.cpp

`tests/atrament/ui/tst_atrament_links.cpp` — 5 functions: 0 ported, 0 covered by, 5 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `clickHoverAndAccessibility` | — (partly `atrament-ui/tests/align.rs::aligned`, `atrament-ui/tests/inline.rs::link_over_an_object`) | not ported | `Text::link` exists. align.rs checks that a click on a link runs it rather than the row's click, that the row's click works beside it, and that a Link node lies over the glyphs. inline.rs checks the pointing hand. Not checked: two links, press on one and release on the other, a finger's tap, a screen reader's Click on the link node, and the underline while hovered. |
| `linkAcrossALineBreak` | — | not ported | No test wraps a link over two lines and clicks its second part. align.rs's `wrapped_lines_each_aligned` wraps the text but clicks no link. |
| `linkMenuBeforeTheRows` | — | not ported | The feature exists (`TextLink::on_menu`, `Text::link_with` in `atrament-ui/src/text.rs`). No test checks a right-click or long press on a link opening its menu before the row's. |
| `hoverComesAndGoes` | — | not ported | The feature exists (`TextLink::on_hover`). No test checks hover on/off order, positions, mouse exit, or that a finger hovers nothing. |
| `keysAndOtherActionsLeaveLinksAlone` | — | not ported | No test checks that a key leaves a link's hover alone, that a non-Click accessibility action on a link fails, or that a link under `aria_hidden` has no node. |

### tst_atrament_list.cpp

`tests/atrament/ui/tst_atrament_list.cpp` — 19 functions: 13 ported, 0 covered by, 6 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rowHeights` | `atrament-ui/tests/list.rs::row_heights` | ported |  |
| `rowHeightsHiddenAndEdits` | `atrament-ui/tests/list.rs::row_heights_hidden_and_edits` | ported |  |
| `measuresOnlyWhatItShows` | `atrament-ui/tests/list.rs::measures_only_what_it_shows` | ported |  |
| `anchorKeepsTheScreenStill` | `atrament-ui/tests/list.rs::anchor_keeps_the_screen_still` | ported |  |
| `hiddenRowsAreSkipped` | `atrament-ui/tests/list.rs::hidden_rows_are_skipped` | ported |  |
| `endOfTheList` | `atrament-ui/tests/list.rs::end_of_the_list` | ported |  |
| `scrollToEnd` | `atrament-ui/tests/list.rs::scroll_to_end` | ported |  |
| `newWidthMeasuresAgain` | `atrament-ui/tests/list.rs::new_width_measures_again` | ported |  |
| `laterFontMeasuresAgain` | — | not ported | Not written yet: `App::add_font_file` (fonts' generation, windows drawn again) and `LayoutEngine::memo_stats` exist. No Rust test opens a list with the fallback font and then adds Literata, to check that the rows in view are measured again (as with the font from the start) while the rows out of view become estimates. |
| `scrollToRow` | `atrament-ui/tests/list.rs::scroll_to_row` | ported | All 4 rows (Start, Center, End, Nearest) in a loop. |
| `scrollToRowPart` | — | not ported | Not written yet: `ListHandle::scroll_to_row_part` exists in src/list.rs. No test checks the part at the top, Nearest with air above or below, a part already in view, or a part resolver that returns none. |
| `anchorOnAPartOfARow` | — | not ported | Not written yet: `ListHandle::scroll_to_anchor`, `anchor_on_part` and `anchor_into` exist. No test checks the anchor following the row or staying on the part, a scroll meanwhile, or a jump winning over a kept part. |
| `rowsInsertedInFront` | `atrament-ui/tests/list.rs::rows_inserted_in_front` | ported |  |
| `fingerDrag` | `atrament-ui/tests/list.rs::finger_drag` | ported |  |
| `accessibility` | `atrament-ui/tests/list.rs::accessibility` | ported |  |
| `textStyleReachesMeasuredRows` | — | not ported | `MeasuredList` is `Styled` and pushes its text style in prepaint, but no test compares row heights measured at 12 px against 32 px text. |
| `headerAndFooter` | `atrament-ui/tests/list.rs::header_and_footer` | ported | Leaves out the last part: an empty list showing both the header and the footer. |
| `hiddenRowRootHasNoItem` | — | not ported | The list skips the ListItem of a row whose root is `aria_hidden` (src/list.rs, `row.accessibility_hidden()`), but no test checks it. |
| `rowsKeepTheirLayoutAcrossFrames` | — | not ported | `LayoutEngine` has a memo (`set_memo_enabled`, `set_memo_check`, `memo_stats`; `Window::layout_engine()`), but no test runs the list in a window with the memo against one without it: hits on a refresh or a scroll, misses on a new width, text size or fallback families, scenes equal at scale 2. `atrament-layout/tests/memo.rs` tests the memo only at the layout level. |

### tst_atrament_platform_services.cpp

`tests/atrament/ui/tst_atrament_platform_services.cpp` — 10 functions: 10 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `noneByDefault` | `atrament-ui/tests/platform_services.rs::none_by_default` | ported |  |
| `theTestPlatformsUrls` | `atrament-ui/tests/platform_services.rs::the_test_platforms_urls` | ported |  |
| `theTestPlatformsDecoder` | `atrament-ui/tests/platform_services.rs::the_test_platforms_decoder` | ported | Also checks `decodes_image_format`. |
| `aDecoderThatCannotReadAnswersNothing` | `atrament-ui/tests/platform_services.rs::a_decoder_that_cannot_read_answers_nothing` | ported | The 8 threads call the shared `image_decoder()`. |
| `asynchronousDecodingByDefault` | `atrament-ui/tests/platform_services.rs::asynchronous_decoding_by_default` | ported |  |
| `theTestPlatformsPicker` | `atrament-ui/tests/platform_services.rs::the_test_platforms_picker` | ported |  |
| `aPlayersStatesAndPosition` | `atrament-ui/tests/platform_services.rs::a_players_states_and_position` | ported |  |
| `framesOnlyWhileWanted` | `atrament-ui/tests/platform_services.rs::frames_only_while_wanted` | ported |  |
| `nothingAfterThePlayerIsGone` | `atrament-ui/tests/platform_services.rs::nothing_after_the_player_is_gone` | ported |  |
| `theTestPlatformsPlayersAndProbe` | `atrament-ui/tests/platform_services.rs::the_test_platforms_players_and_probe` | ported |  |

### tst_atrament_scrollbars.cpp

`tests/atrament/ui/tst_atrament_scrollbars.cpp` — 10 functions: 10 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `dragTheSidewaysThumb` | `atrament-ui/tests/scrollbars.rs::drag_the_sideways_thumb` | ported |  |
| `dragTheVerticalThumb` | `atrament-ui/tests/scrollbars.rs::drag_the_vertical_thumb` | ported |  |
| `pressBesideTheThumbIsTheContents` | `atrament-ui/tests/scrollbars.rs::press_beside_the_thumb_is_the_contents` | ported |  |
| `thumbsArePaintedWhereTheOffsetPutsThem` | `atrament-ui/tests/scrollbars.rs::thumbs_are_painted_where_the_offset_puts_them` | ported |  |
| `dragFromAnOffsetBothWays` | `atrament-ui/tests/scrollbars.rs::drag_from_an_offset_both_ways` | ported |  |
| `onlyTheLeftMouseButtonDrags` | `atrament-ui/tests/scrollbars.rs::only_the_left_mouse_button_drags` | ported |  |
| `theWheelScrollsDuringADrag` | `atrament-ui/tests/scrollbars.rs::the_wheel_scrolls_during_a_drag` | ported |  |
| `aViewScrollingOneWayLeavesTheOtherAlone` | `atrament-ui/tests/scrollbars.rs::a_view_scrolling_one_way_leaves_the_other_alone` | ported |  |
| `contentThatShrinksPullsTheOffsetIn` | `atrament-ui/tests/scrollbars.rs::content_that_shrinks_pulls_the_offset_in` | ported |  |
| `aShortTrack` | `atrament-ui/tests/scrollbars.rs::a_short_track` | ported | Both rows in a loop. |

### tst_atrament_taskqueue.cpp

`tests/atrament/ui/tst_atrament_taskqueue.cpp` — 8 functions: 0 ported, 2 covered by, 6 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `postedInOrder` | — | not ported | There is no shared `TaskQueue` type in Rust. Per GPUI's design, the platform posts `TaskId`s: the winit host (`atrament-winit/src/host.rs` `WinitPlatform`) keeps a `RefCell<VecDeque<TaskId>>` and the test platform its own deque. Neither queue is unit-tested. |
| `postedDuringARunWaitsForTheNext` | — | not ported | No `TaskQueue`/`run_due`/`until_next` to test. `TestPlatform::run_until_parked` instead runs the tasks a task posts in the same round. |
| `timersWhenDue` | `atrament-ui/tests/ui.rs::timers_on_the_virtual_clock`, `atrament-ui/tests/ui.rs::a_timer_of_an_entity` | covered by | The test platform's timers fire in order of due time on its clock: 50 ms before 100 ms, and an entity timer due at exactly 500 ms. Tested through `App::set_timeout`, not a queue. |
| `cancelled` | `atrament-ui/tests/ui.rs::timers_on_the_virtual_clock` | covered by | A dropped timer `Subscription` never fires, and `pending_timers()` is 0. Not checked: a double cancel and the wait being unaffected (no `until_next`). |
| `cancelledByAnEarlierOne` | — | not ported | No test cancels a later timer from inside an earlier one's callback (both in one clock advance). |
| `waitUntilTheNext` | — | not ported | No `until_next`. The winit host's `run_due` returns the next timer's `Instant`, untested, and does not round up to whole milliseconds. |
| `postWakesOnce` | — | not ported | Replaced by the design: `Platform::post` returns nothing. `WinitPlatform::post` sends `UserEvent::Wake` through the `EventLoopProxy` on every post. |
| `postFromAnotherThread` | — | not ported | Replaced by the design: the Rust queues are single-threaded (`RefCell`). Other threads reach the loop through winit's `EventLoopProxy`/wakers, and no test posts from another thread. |

### tst_atrament_textinput.cpp

`tests/atrament/ui/tst_atrament_textinput.cpp` — 24 functions: 21 ported, 1 covered by, 2 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `typesPolishText` | `atrament-ui/tests/textinput.rs::types_polish_text` | ported |  |
| `backspaceByGrapheme` | `atrament-ui/tests/textinput.rs::backspace_by_grapheme` | ported | The UTF-16 length check (1 + 8 + 2 code units) has no UTF-8 counterpart and is left out. |
| `wordMovementAndDeletion` | `atrament-ui/tests/textinput.rs::word_movement_and_deletion` | ported |  |
| `shiftSelectsAndTypingReplaces` | `atrament-ui/tests/textinput.rs::shift_selects_and_typing_replaces` | ported | Ranges in bytes. |
| `clipboardRoundTrip` | `atrament-ui/tests/textinput.rs::clipboard_round_trip` | ported | The handler's purpose `Text` is not asserted. |
| `passwordShownAsDotsNeverCopied` | `atrament-ui/tests/textinput.rs::password_shown_as_dots_never_copied` | ported | Adds a check: a password with Polish letters, with the dots' offsets mapped back. |
| `thePurposeIsTheFieldsOwn` | `atrament-ui/tests/textinput.rs::the_purpose_is_the_fields_own` | ported |  |
| `selectionIsThePrimarySelection` | `atrament-ui/tests/textinput.rs::selection_is_the_primary_selection` | ported |  |
| `middleClickPastesThePrimarySelection` | `atrament-ui/tests/textinput.rs::middle_click_pastes_the_primary_selection` | ported |  |
| `undoCoalescesTyping` | `atrament-ui/tests/textinput.rs::undo_coalesces_typing` | ported |  |
| `composition` | `atrament-ui/tests/textinput.rs::composition` | ported | The marked range is in bytes (2..4). |
| `keyWhileComposingCommitsFirst` | `atrament-ui/tests/textinput.rs::key_while_composing_commits_first` | ported |  |
| `enterSubmitsOrBreaksLines` | `atrament-ui/tests/textinput.rs::enter_submits_or_breaks_lines` | ported | The multiline field's purpose `Multiline` is asserted in `the_purpose_is_the_fields_own`, not here. |
| `mouseSelectsWords` | `atrament-ui/tests/textinput.rs::mouse_selects_words` | ported |  |
| `caretBlinksOnlyWhenFocused` | `atrament-ui/tests/textinput.rs::caret_blinks_only_when_focused` | ported |  |
| `imeBoundsFollowCaret` | `atrament-ui/tests/textinput.rs::ime_bounds_follow_the_caret` | ported |  |
| `caretStaysInView` | `atrament-ui/tests/textinput.rs::caret_stays_in_view` | ported |  |
| `fingerDragsNoSelection` | `atrament-ui/tests/textinput.rs::finger_drags_no_selection` | ported |  |
| `stylerSpansAndSelectionEvents` | `atrament-ui/tests/textinput.rs::styler_spans_and_selection_events` | ported |  |
| `textLayoutHandle` | `atrament-ui/tests/align.rs::aligned`, `atrament-ui/tests/inline.rs::max_lines_ends_with_an_ellipsis` | covered by | `aligned` checks `TextLayoutHandle::bounds()` and `offset_at` (0 at the ink's left, the end past it) against the drawn text; `max_lines…` reads `handle.layout()`. Not checked: no layout before the first frame, `frame()` equal to the window's frame count, wrapping at 120 px, and `offset_at` at the caret of offset 7. |
| `caretShapes` | `atrament-ui/tests/textinput.rs::caret_shapes` | ported | Left out: the block's left = bar's left + 0.5, the block's pixel tinted by the caret's colour, the underline below the block's middle, and the bar blinking again after `set_caret(Bar, true)`. Instead it checks that a steady caret stays visible. |
| `readOnlyField` | `atrament-ui/tests/textinput.rs::read_only_field` | ported | Left out: the owner's `replace` still going in while read-only, and becoming editable again (the input handler back, typing works). It adds a check that Ctrl+C copies. |
| `inlineObjectsAreOneUnit` | — | not ported | Not written yet: TextInput treats inline objects in the styler's spans as one unit for the caret (src/textinput.rs). No test sets a styler with an object and checks →/←, Shift+→, Backspace and Delete over it. |
| `inlineObjectsTakeTheirPresses` | — | not ported | The feature is missing: Rust's `InlineObject` (src/text.rs) has only `size` and `paint`, with no `on_click` or `on_long_press`, so an object in a field cannot take its clicks, right clicks, taps or long presses. |

### tst_atrament_touch.cpp

`tests/atrament/ui/tst_atrament_touch.cpp` — 22 functions: 17 ported, 0 covered by, 5 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `velocityTracker` | `atrament-ui/tests/touch.rs::velocity_tracker` | ported |  |
| `flingCurve` | `atrament-ui/tests/touch.rs::fling_curve` | ported | The `kMin/kMaxFlingVelocity == FlingLimits{}` constants check is replaced by the literal 8000. |
| `slopThenFollowsTheFinger` | `atrament-ui/tests/touch.rs::slop_then_follows_the_finger` | ported |  |
| `flingDistanceAndDeceleration` | `atrament-ui/tests/touch.rs::fling_distance_and_deceleration` | ported | Leaves out the last part: a gentler flick (1250 px/s) going less than proportionally far, to `FlingCurve(1250).distance()`. |
| `touchStopsAFling` | `atrament-ui/tests/touch.rs::touch_stops_a_fling` | ported |  |
| `edgeStopsAFling` | `atrament-ui/tests/touch.rs::edge_stops_a_fling` | ported | Leaves out the re-check of the offset 500 ms after the stop. |
| `reducedMotionEndsTheFling` | `atrament-ui/tests/touch.rs::reduced_motion_ends_the_fling` | ported | Leaves out the touch trace (FlingEnd with 1 frame) and clicks == 0. |
| `flingLimitsFromThePlatform` | `atrament-ui/tests/touch.rs::fling_limits_from_the_platform` | ported | The platform's `fling_limits()` getter is not asserted. |
| `galleryLongListFlings` | — | not ported | Not written yet: the Rust gallery (src/gallery.rs: `section`, `long_list` with a `uniform_list`) exists, but `tests/gallery.rs` only compares its frames to the C++ goldens. No test flings the long list in section 2, or checks that a drag under it does not fling. |
| `pinchEndsAFling` | `atrament-ui/tests/touch.rs::pinch_reaches_the_element_and_ends_a_fling` | ported | Also checks that the pinch's scale reaches the element. |
| `scrollIsNoClick` | `atrament-ui/tests/touch.rs::scroll_is_no_click` | ported |  |
| `tapsClick` | `atrament-ui/tests/touch.rs::taps_click` | ported |  |
| `elementsLongPress` | `atrament-ui/tests/touch.rs::elements_long_press` | ported |  |
| `sidewaysDragIsTheElements` | `atrament-ui/tests/touch.rs::sideways_drag_is_the_elements` | ported |  |
| `nestedContainers` | `atrament-ui/tests/touch.rs::nested_containers` | ported |  |
| `longPressInFieldSelects` | — | not ported | Not written yet: TextInput and touch scrolling both exist, but touch.rs has no form with a field. No test checks a finger held on a field focusing it, the input handler's selection staying while the finger moves, or a long press below the field still scrolling. |
| `dragOverFieldDoesNotFocusIt` | — | not ported | Not written yet, for the same reason: no touch test with a TextInput. No test checks that a scroll starting on a field neither focuses it nor moves its caret, or that a tap does focus it. |
| `mouseDoesNotScroll` | `atrament-ui/tests/touch.rs::mouse_does_not_scroll` | ported |  |
| `penScrolls` | `atrament-ui/tests/touch.rs::pen_scrolls` | ported |  |
| `cancelledTouch` | `atrament-ui/tests/touch.rs::cancelled_touch` | ported |  |
| `uniformListRevealsFocusedField` | — | not ported | Not written yet: the uniform list keeps its focused row outside the drawn range (src/list.rs "The focused row stays in the frame"). No test focuses a field in a `uniform_list` row, shrinks the window (an on-screen keyboard), scrolls it away, types, or blurs it. `textinput.rs::caret_stays_in_view` covers the scroll into view only in a plain scrolling div. |
| `scrollOnlyPress` | — | not ported | Not written yet: `MouseDownEvent::scroll_only` exists (src/events.rs, src/touch.rs) along with `Window::touch_active`. No test checks that a scroll-only press gives no press look or click, scrolls 1:1 past the slop and flings, lets a sideways drag go, and never focuses a field. |

### tst_atrament_ui.cpp

`tests/atrament/ui/tst_atrament_ui.cpp` — 45 functions: 36 ported, 0 covered by, 9 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `keystrokeParse` | `atrament-ui/src/events.rs::tests::keystroke_parse` | ported | One test, not data rows. Left out: the "order" row (`shift-ctrl-z` written back as `ctrl-shift-z`) and the named key `enter`. It checks `F5` and `ctrl-space` instead. |
| `entitiesLiveAndDie` | `atrament-ui/tests/ui.rs::entities_live_and_die` | ported | The release happens at the end of the next update (`h.app.update(\|_\| {})`), not when the last handle is dropped. |
| `observeAndSubscribe` | `atrament-ui/tests/ui.rs::observe_and_subscribe` | ported |  |
| `timersOnTheVirtualClock` | `atrament-ui/tests/ui.rs::timers_on_the_virtual_clock` | ported | An extra update removes the cancelled timers. |
| `paintsTheTree` | `atrament-ui/tests/ui.rs::paints_the_tree` | ported |  |
| `flexRowLayout` | `atrament-ui/tests/ui.rs::flex_row_layout` | ported |  |
| `clickAndHover` | `atrament-ui/tests/ui.rs::click_and_hover` | ported |  |
| `releaseOutsideIsNoClick` | `atrament-ui/tests/ui.rs::release_outside_is_no_click` | ported |  |
| `cursorFollowsHover` | `atrament-ui/tests/ui.rs::cursor_follows_hover` | ported |  |
| `smallTargetsGrowToTheMinimum` | `atrament-ui/tests/ui.rs::small_targets_grow_to_the_minimum` | ported |  |
| `nearestGrownTargetTakesTheTap` | `atrament-ui/tests/ui.rs::nearest_grown_target_takes_the_tap` | ported |  |
| `growingStopsAtWhatBlocks` | `atrament-ui/tests/ui.rs::growing_stops_at_what_blocks` | ported |  |
| `growingOnlyWherePlatformAsks` | `atrament-ui/tests/ui.rs::growing_only_where_the_platform_asks` | ported |  |
| `grownTargetsForScreenReaders` | `atrament-ui/tests/ui.rs::grown_targets_for_screen_readers` | ported |  |
| `keysFocusAndBindings` | `atrament-ui/tests/ui.rs::keys_focus_and_bindings` | ported |  |
| `keyBeforeTheFrameReachesTheNewFocus` | `atrament-ui/tests/ui.rs::key_before_the_frame_reaches_the_new_focus` | ported |  |
| `dragOverAsksTheElementUnderIt` | `atrament-ui/tests/ui.rs::drag_over_asks_the_element_under_it` | ported |  |
| `dropGivesTheData` | `atrament-ui/tests/ui.rs::drop_gives_the_data` | ported |  |
| `draggableStartsPastTheSlop` | `atrament-ui/tests/ui.rs::draggable_starts_past_the_slop` | ported |  |
| `hitboxesOnlyWhereInputIsTaken` | `atrament-ui/tests/ui.rs::hitboxes_only_where_input_is_taken` | ported |  |
| `keySequences` | `atrament-ui/tests/ui.rs::key_sequences` | ported |  |
| `captureSeesKeysFirst` | `atrament-ui/tests/ui.rs::capture_sees_keys_first` | ported |  |
| `siblingsKeepTheirKeys` | `atrament-ui/tests/ui.rs::siblings_keep_their_keys` | ported | The 4 data rows run as a loop. |
| `contextAroundTheFocus` | `atrament-ui/tests/ui.rs::context_around_the_focus` | ported |  |
| `fontsAddedDrawTheNextFrame` | — | not ported | `App::add_font_file` exists and refreshes every window when the font collection's generation changes (`atrament-ui/src/app.rs`). It takes a path only, with no `addFonts` of byte buffers. No test checks that every window asks for a frame, the fallback glyph replacing `.notdef`, or that a duplicate font or bytes that are no font ask for nothing. `ui.rs::colour_glyphs_drawn_in_colour` calls `add_font_file`, but only before the window opens. |
| `opacityFadesItsBoxOnly` | `atrament-ui/tests/ui.rs::opacity_fades_its_box_only` | ported |  |
| `inputHandlerTyping` | `atrament-ui/tests/ui.rs::input_handler_typing` | ported |  |
| `wheelScrolls` | `atrament-ui/tests/ui.rs::wheel_scrolls` | ported | It also checks that a wheel at the end is not taken. |
| `uniformListIsVirtual` | `atrament-ui/tests/list.rs::uniform_list_is_virtual` | ported | Ported into list.rs; its header names it. |
| `textWrapsInNarrowColumn` | `atrament-ui/tests/ui.rs::text_wraps_in_a_narrow_column` | ported |  |
| `scaleFactorDoublesPixels` | `atrament-ui/tests/ui.rs::scale_factor_doubles_pixels` | ported |  |
| `elementStateFollowsElement` | `atrament-ui/tests/ui.rs::element_state_follows_the_element` | ported |  |
| `steadyFrameAllocatesNothingNew` | — | not ported | The Rust window has no frame arena: `FrameStats` (`atrament-ui/src/window.rs`) has no `arena_bytes`. accessibility.rs's header says the same. |
| `imageFit` | `atrament-ui/tests/platform_services.rs::image_fit` | ported | Ported into platform_services.rs. |
| `appearanceDrawsAFrame` | `atrament-ui/tests/ui.rs::appearance_draws_a_frame` | ported | Left out: `Appearance{}` equal to all-false with text scale 1, the four one-field inequalities, and a window opened on a dark system being dark from its first frame. |
| `safeAreaReachesViews` | `atrament-ui/tests/ui.rs::safe_area_reaches_views` | ported | Left out: the `safe_area()` getter checks, the reset to no insets, and a window opened under the bars being padded from its first frame. |
| `shareGoesToThePlatform` | `atrament-ui/tests/ui.rs::share_goes_to_the_platform` | ported |  |
| `platformDefaultsChangeNothing` | — | not ported | The defaults exist in `atrament-ui/src/platform.rs`: `share` → false, `fling_limits` 50/8000, window `appearance`/`safe_area`. No test asserts them. `platform_services.rs::none_by_default` (with its `BarePlatform`) checks only the decoder, picker, media and URL defaults. |
| `damageOfAFrame` | `atrament-ui/tests/ui.rs::damage_of_a_frame` | ported | A different scenario at scale 1: the first frame has no damage, then a hover gives the button's rectangle. Left out: an unchanged refresh giving empty damage, resize and scale changes giving none, and damage in device pixels at scale 2. |
| `cursorFollowsAFrameUnderAStillPointer` | — | not ported | The feature exists: `Window::draw` calls `update_cursor()` (`atrament-ui/src/window.rs`). No test changes the element under a pointer that has not moved. |
| `noFrameInsideTheAccessibilityCall` | — | not ported | Replaced by the design. `TestPlatform`'s `on_accessibility_changed` gets only `&AccessibilityTree`, and the window is mutably borrowed during `accessibility_changed`. Rust's borrow rules make a re-entrant draw impossible, so there is nothing to test. |
| `pinchToTheElementUnderItsCenter` | — (partly `atrament-ui/tests/touch.rs::pinch_reaches_the_element_and_ends_a_fling`) | not ported | `on_pinch` and its dispatch exist. touch.rs checks only that a pinch reaches one element (and ends a fling). Not checked: innermost-first bubbling to the outer box, phases, `stop_propagation` keeping it from the outer box, nobody hearing it outside. |
| `fingersPinchingLeaveNoHover` | — | not ported | The feature exists: after a non-mouse pinch, `Window::dispatch_input` sends a `MouseExit` (`atrament-ui/src/window.rs`). No test checks the hover after a finger pinch against a touchpad pinch. |
| `wheelTakenOnlyWhenUsed` | — (partly `atrament-ui/tests/ui.rs::wheel_scrolls`) | not ported | `wheel_scrolls` checks that a scrolled wheel is taken and one at the end is not. Not checked: a wheel over a hitbox that ignores it, a listener's `stop_propagation` making it taken, a pinch nobody stopped, a press over a button being taken. The logic exists in `Window::dispatch_mouse`. |
| `pressTakenOnlyWhereSomethingTakesIt` | — | not ported | The feature exists (`takes_press` hitboxes; `simulate_mouse_down` returns bool). No Rust test asserts the bool of a press over hover-only, cursor-only, click, mouse-down or empty places. |

### tst_atrament_vectorpaint.cpp

`tests/atrament/ui/tst_atrament_vectorpaint.cpp` — 4 functions: 0 ported, 1 covered by, 3 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `fillAndStrokeInPixels` | — | not ported | `Window::fill_path`/`stroke_path` exist (`atrament-ui/src/window.rs`), but no test paints them through a window: CPU-renderer pixels, a scale-2 transform, dashes, one path primitive per call. Stroke and dash geometry is tested at the scene level in `atrament-scene/tests/vector.rs` (`line_stroke_area_with_caps`, `dashes_and_dots`). |
| `scaledAndMasked` | — | not ported | No test of a window path at scale 2 cut by a content mask, although the feature exists. |
| `iconFittedAndReused` | `atrament-scene/tests/vector.rs::outline_cached_per_size` | covered by | Covers the icon fitted and centred in its square and the outline cached per size (`Arc::ptr_eq`). Not checked: `Window::paint_icon` placing it in a 48×30 box, its pixels, and the 2 path primitives with points offset by (29, 20). |
| `superscriptAndOverline` | — (partly `atrament-text/tests/shift.rs::superscript_raised`) | not ported | Baseline-shifted glyphs are tested at the layout level in atrament-text. `TextStyle::overline` exists (`atrament-ui/src/style.rs`, painted in `window.rs`), but no test checks the overline quad over "ab" or a superscript set through a `Text`'s spans in a window. |

### Rust tests without a C++ test

* `atrament-ui/tests/ui.rs::tab_moves_the_focus_in_paint_order` — `focus_next` / `focus_previous` cycle the focus in paint order.
* `atrament-ui/tests/ui.rs::closing_a_window_releases_its_root` — a window keeps its root view alive; closing it releases the view.
* `atrament-ui/tests/ui.rs::a_timer_of_an_entity` — `Context::set_timeout` fires at exactly its time (also counted for taskqueue's `timersWhenDue`).
* `atrament-ui/tests/ui.rs::colour_glyphs_drawn_in_colour` — COLR glyphs drawn by a window as colour sprites in their own colours.
* `atrament-ui/tests/drag.rs::an_anchored_menu_is_over_everything_and_kept_in_the_window` — an `anchored()` menu flipped to stay in the window, painted over a later panel, taking the click.
* `atrament-ui/tests/drag.rs::a_tooltip_after_the_pointer_rests` — `.tooltip()` shown after the pointer rests about 600 ms, not in the accessibility tree, hidden when the pointer leaves or presses.
* `atrament-ui/src/overlay.rs::tests::placed_inside_the_window` — the pure placement of an anchored overlay, flipped at the window's edges.
* `atrament-ui/tests/gallery.rs::the_cpp_gallerys_frames` — the Rust gallery's four sections at 1280×800 against the C++ gallery's frames.
* `atrament-ui/tests/platform_services.rs::pictures_in_a_frame` — an `img()` at its own size or with one side given, covered and cropped, its alt text in the accessibility tree.
* `atrament-ui/tests/textinput.rs::composition_with_a_cursor_inside` — a preedit cursor inside the composition (bytes); a cursor inside a character moved to its start.
* `atrament-ui/tests/textinput.rs::accessibility_of_a_text_input` — a TextInput's node (name, value, states, selection) and a screen reader's SetValue / SetSelection (close to tst_atrament_accessibility's text-input cases).

## freedesktop

The C++'s own Linux platform layer. In Rust, winit is the host (`rust/crates/atrament-winit`: keys and XKB, the input method through text-input-v3 on Wayland and XIM on X11, the event loop), AccessKit exposes the tree over AT-SPI, and `atrament-freedesktop` (appearance, launch) and `atrament-image` (picture decoding) port the parts winit has no place for.

### tst_atrament_appearance.cpp

`tests/atrament/freedesktop/tst_atrament_appearance.cpp` — 4 functions: 4 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `mapped` | `atrament-freedesktop/tests/appearance.rs::mapped` | ported | Same rows, plus a NaN text scale. |
| `buttonLayouts` | `atrament-freedesktop/tests/appearance.rs::button_layouts` | ported | Same layouts. |
| `readFromThePortal` | `atrament-freedesktop/tests/appearance.rs::read_from_the_portal` | ported | A fake portal (zbus) on a private dbus-daemon, as in the C++. |
| `noPortal` | `atrament-freedesktop/tests/appearance.rs::no_portal` | ported | A bus with no portal, and a bus that does not exist. |

### tst_atrament_atspi.cpp

`tests/atrament/freedesktop/tst_atrament_atspi.cpp` — 6 functions: 0 ported, 1 covered by, 5 not ported.

The C++ has its own AT-SPI D-Bus bridge (`freedesktop/atspi.h`). In Rust, `atrament-ui/src/accesskit_bridge.rs` turns the semantic tree into AccessKit tree updates. `accesskit_winit`/`accesskit_unix` then exposes them over AT-SPI, so AccessKit owns AT-SPI's roles, states, object paths, interfaces and signals. `accesskit_bridge.rs` has no unit test of its own. The whole stack is checked end to end by `check-atspi.sh`, using the same `atspi_tree.py` reader.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `roles` | — | not ported | AT-SPI role numbers are accesskit_unix's mapping. Atrament's Role → `accesskit::Role` (`accesskit_bridge.rs::role`) has no unit test. |
| `states` | — | not ported | The AT-SPI state set is computed by accesskit_unix from the AccessKit node. No Rust test of the node's flags either. |
| `paths` | — | not ported | Object paths (`/org/a11y/atspi/accessible/…`) are accesskit_unix's. |
| `interfaces` | — | not ported | Which interfaces a node gets (Action, Text, Value) is accesskit_unix's. |
| `signals` | — | not ported | AccessKit diffs the tree updates and emits AT-SPI events (StateChanged, Focus, ChildrenChanged) itself. |
| `readByPyatspi` | `rust/crates/atrament-winit/check-atspi.sh` (+ `atspi-session.sh`) | covered by | The gallery in a winit window on Xvfb, read by pyatspi on a private a11y bus: frame, label, buttons and slider found, "Zapisz" clicked and "Szukaj" focused through AT-SPI. Not checked: a heading's level, text/caret set, a slider value set, or a heard focus event (the C++ `details`/`events` modes). |

### tst_atrament_eventloop.cpp

`tests/atrament/freedesktop/tst_atrament_eventloop.cpp` — 6 functions: 0 ported, 0 covered by, 6 not ported.

The C++ Linux platforms run their own poll()-based main loop (`freedesktop/eventloop.h`). In Rust, winit's `EventLoop` is the loop. `atrament-winit/src/host.rs` wakes it through `EventLoopProxy::send_event(UserEvent::Wake)` and runs the platform's timers by `ControlFlow::WaitUntil`. Display-fd watching belongs to winit.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `postedFromAnotherThreadWakes` | — | not ported | Own event loop, replaced by winit's (a post wakes it through `EventLoopProxy`). No Rust test of the host's wake-up. |
| `watchedFd` | — | not ported | The host watches no fds of its own; winit polls its display connection. |
| `watchedFdsEnd` | — | not ported | Same reason: no fd watching in the winit host. |
| `unwatchedInTheRound` | — | not ported | Same reason: no fd watching in the winit host. |
| `watchedForWriting` | — | not ported | Write watches served Qt's notifiers; no Qt and no fd watches in Rust. |
| `timersInOrderAndCancelled` | — | not ported | The host's timers (`Platform.timers`, a BTreeMap run in `run_due`, `ControlFlow::WaitUntil`) have no Rust test. |

### tst_atrament_ibus.cpp

`tests/atrament/freedesktop/tst_atrament_ibus.cpp` — 5 functions: 0 ported, 2 covered by, 3 not ported.

The C++ X11 platform speaks IBus's D-Bus protocol directly (`freedesktop/ibus.h`). winit 0.30 uses XIM on X11 instead (IBus and fcitx answer through their XIM bridges) and text-input-v3 on Wayland. Both reach the app as `winit::event::Ime` events. Rust has no IBus client, so the protocol's pure parts have no counterpart. What a decoded commit or preedit does to a field is tested on winit's `Ime` events.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `charsAndBytes` | — | not ported | IBus counts characters where Atrament counts bytes. winit gives the preedit cursor in UTF-8 bytes, and Rust text is UTF-8, so nothing converts. |
| `commits` | `atrament-winit/tests/ime.rs::a_composition_and_its_commit` | covered by | Decoding IBus's CommitText is winit's (XIM). The resulting `Ime::Commit("żółw")` into a field is tested. |
| `preedits` | `atrament-winit/tests/ime.rs::a_cursor_inside_the_preedit`, `atrament-winit/tests/ime.rs::withdrawn_and_disabled` | covered by | The preedit with a cursor inside it (bytes), and an empty preedit ending the composition, as winit's `Ime::Preedit` delivers them. IBus's "hidden" flag is winit's. |
| `deletions` | — | not ported | IBus DeleteSurroundingText. winit 0.30's `Ime` has no delete-surrounding event, so the host cannot get one. |
| `states` | — | not ported | IBus's modifier mask with the release bit: the C++ forwarded keys to IBus itself. Under winit, XIM filters keys inside winit. |

### tst_atrament_imagedecode.cpp

`tests/atrament/freedesktop/tst_atrament_imagedecode.cpp` — 9 functions: 9 ported, 0 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `pngExactly` | `atrament-image/tests/decode.rs::png_exactly` | ported | References come from Pillow through libpng (`data/make-fixtures.py`) instead of QImage. |
| `jpegAsQt` | `atrament-image/tests/decode.rs::jpeg_as_libjpeg` | ported | Compared with libjpeg-turbo's decoding (Pillow) instead of QImage's. |
| `jpegKinds` | `atrament-image/tests/decode.rs::jpeg_kinds` | ported | Each EXIF orientation, and fitted. |
| `webpAsQt` | `atrament-image/tests/decode.rs::webp_as_libwebp` | ported | Lossy and lossless, against libwebp (Pillow). |
| `pngFitted` | `atrament-image/tests/decode.rs::png_fitted` | ported |  |
| `brokenTruncatedHuge` | `atrament-image/tests/decode.rs::broken_truncated_huge` | ported |  |
| `severalThreadsAtOnce` | `atrament-image/tests/decode.rs::several_threads_at_once` | ported |  |
| `pureParts` | `atrament-image/tests/decode.rs::pure_parts` | ported | `fit_sides`, `scaled_down`, `turned_upright`, `exif_orientation`, plus extra out-of-range rows. |
| `theLinuxPlatformsDecodeSo` | `atrament-image/tests/decode.rs::a_platforms_decoder_is_this`, `rust/crates/atrament-winit/check-services.sh` | ported | `Decoder` as an `ImageDecoder` decodes a PNG and names its formats. check-services.sh also decodes a picture through the winit host's decoder ("decoded: 33×21"). |

### tst_atrament_imeedit.cpp

`tests/atrament/freedesktop/tst_atrament_imeedit.cpp` — 14 functions: 0 ported, 4 covered by, 10 not ported.

The C++ Wayland platform applies text-input-v3's batched events itself (`freedesktop/imeedit.h`): UTF-8 offsets against UTF-16 text, delete-surrounding, the surrounding text sent back, and content types. In Rust, winit 0.30 speaks text-input-v3 and delivers only `Ime::{Enabled, Preedit, Commit, Disabled}`. `atrament-winit/src/ime.rs::apply` turns those into `InputHandler` calls. winit 0.30 neither sends the surrounding text nor applies `delete_surrounding_text`. `atrament-winit/tests/sway.rs` asserts this: the autocorrection's "ć" lands after the "w". So those rows cannot be ported until winit supports them. Rust text is UTF-8, so no offset conversion exists.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `offsets` | — | not ported | UTF-8 bytes ↔ UTF-16 units of text-input-v3. Rust's text and winit's preedit cursor are both UTF-8 bytes, so there is no conversion to test. |
| `commitAtTheCaret` | `atrament-winit/tests/ime.rs::a_composition_and_its_commit`, `atrament-winit/tests/ime.rs::a_password_asks_for_one` | covered by | `Ime::Commit` inserted at the caret, with the caret after it. The caret is only ever at the end of the text; a commit mid-text is untested. |
| `commitOverTheSelection` | — | not ported | No Rust test commits over a selection. `Ime::Commit` becomes `replace_text(None, …)`, which replaces the selection. docs/RUST.md says tests/ime.rs has "a commit over a selection", but no such case exists. The nearest test types over a selection with keys: `atrament-ui/tests/textinput.rs::shift_selects_and_typing_replaces`. |
| `preeditMarkedThenCommitted` | `atrament-winit/tests/ime.rs::a_composition_and_its_commit` | covered by | Preedit shown and marked, then withdrawn and committed once, with nothing left marked. winit clears the preedit before the commit, so the stream differs from text-input-v3's single done. |
| `preeditReplacedByTheNext` | `atrament-winit/tests/ime.rs::a_composition_and_its_commit`, `atrament-winit/tests/ime.rs::a_cursor_inside_the_preedit`, `atrament-winit/tests/ime.rs::withdrawn_and_disabled` | covered by | Ż→żó→żół→żółw, each replacing the last. A cursor inside the preedit. An empty preedit removing it with nothing committed. |
| `preeditCaretHidden` | `atrament-ui/tests/textinput.rs::composition`, `atrament-ui/tests/ui.rs::input_handler_typing` | covered by | A preedit with no cursor (winit's `Preedit(text, None)`) shown and marked. The caret's place at its end is not asserted. |
| `autocorrectDeletesBeforeTheCaret` | — | not ported | Delete_surrounding_text: winit 0.30 has no such Ime event. `atrament-winit/tests/sway.rs::input_method_composes_polish` pins the gap ("żółwć"). |
| `deleteAroundTheSelectionKeepsIt` | — | not ported | Same reason: no delete-surrounding event in winit 0.30. |
| `deleteAtTheEdges` | — | not ported | Same reason: no delete-surrounding event in winit 0.30. |
| `surroundingWithoutThePreedit` | — | not ported | Winit 0.30 sends the input method no surrounding text (no API for it). |
| `surroundingWithinItsBytes` | — | not ported | Same reason: no surrounding text in winit 0.30. |
| `surroundingOfASelection` | — | not ported | Same reason: no surrounding text in winit 0.30. |
| `contentTypes` | — | not ported | Text-input-v3 content hints and purposes are winit's. winit 0.30's `ImePurpose` has only Normal/Password/Terminal. `atrament-winit/tests/ime.rs::a_password_asks_for_one` checks the one mapping the host makes (Password). |
| `emptyEvents` | — | not ported | Batching text-input-v3's events into a done happens inside winit. |

### tst_atrament_launch.cpp

`tests/atrament/freedesktop/tst_atrament_launch.cpp` — 6 functions: 5 ported, 1 covered by, 0 not ported.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `runsWithItsArgumentsAsGiven` | `atrament-freedesktop/tests/launch.rs::runs_with_its_arguments_as_given` | ported | The case runs in a child process (`child_runs_with_its_arguments_as_given`, `#[ignore]`d) so it can have its own PATH. |
| `notStartedIsFalse` | `atrament-freedesktop/tests/launch.rs::not_started_is_false` | ported | Same, via `child_not_started_is_false`. |
| `urlGoesToXdgOpen` | `atrament-freedesktop/tests/launch.rs::url_goes_to_xdg_open` | ported | Same, via `child_url_goes_to_xdg_open`. |
| `platformOpensThroughXdgOpen` | `rust/crates/atrament-winit/check-services.sh` | covered by | The winit host's `open_url` (host.rs → desktop.rs → `open_with_xdg_open`) hands a percent-encoded URL to a fake xdg-open on PATH under Xvfb. |
| `optionsAndEmptyNeverReachIt` | `atrament-freedesktop/tests/launch.rs::options_and_empty_never_reach_it` | ported | Same, via `child_options_and_empty_never_reach_it`. |
| `noXdgOpenIsFalse` | `atrament-freedesktop/tests/launch.rs::no_xdg_open_is_false` | ported | Same, via `child_no_xdg_open_is_false`. |

### tst_atrament_mimedata.cpp

`tests/atrament/freedesktop/tst_atrament_mimedata.cpp` — 6 functions: 0 ported, 1 covered by, 5 not ported.

The C++ drives clipboard and drag-and-drop MIME types itself (`freedesktop/mimedata.h`). In Rust, the clipboards are smithay-clipboard (Wayland) and x11-clipboard (X11), both text only, in `atrament-winit/src/clipboard.rs`. The winit host has no drag and drop between clients: winit 0.30 has no drag source and no Wayland drop target, and host.rs handles no `DroppedFile`/`HoveredFile`. So there is no text/uri-list handling to port.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `textMimeTypes` | `rust/crates/atrament-winit/check-services.sh` | covered by | Which text type to offer or read is smithay-clipboard's/x11-clipboard's. Checked end to end: wl-copy/xclip text read by the app and the app's text read by wl-paste/xclip, Polish both ways. |
| `filesOfUriList` | — | not ported | Text/uri-list → paths serves drops, and the winit host has no external drag and drop. |
| `uriListOfFiles` | — | not ported | Same: files offered by a drag; no drag source in winit 0.30. |
| `dropReadTypes` | — | not ported | Same: no drop target in the winit host. |
| `dragDataOfWhatWasRead` | — | not ported | Same: no drop target in the winit host. |
| `dragPayloadsOfData` | — | not ported | Same: no drag source in the winit host. |

### tst_atrament_qtdispatcher.cpp

`tests/atrament/freedesktop/tst_atrament_qtdispatcher.cpp` — 14 functions: 0 ported, 0 covered by, 14 not ported.

This tests Qt's event dispatcher running on Atrament's own Linux loop (`qtloop/qtdispatcher.h`, `freedesktop/qtloophost.h`). It existed so Qt (QTimer, QSocketNotifier, deleteLater) could live inside the Atrament app. Rust has no Qt and winit's loop is the only one, so the file has no counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `installed` | — | not ported | Qt dispatcher: no Qt in Rust. |
| `singleShotOnTime` | — | not ported | QTimer on the Atrament loop: no Qt in Rust. |
| `repeatingTimerStops` | — | not ported | QTimer: no Qt in Rust. |
| `timersStartedAgainKeepTheirNewTime` | — | not ported | QTimer: no Qt in Rust. |
| `unregisteredTimersAreCancelled` | — | not ported | Qt dispatcher's timer registration: no Qt in Rust. |
| `socketNotifiers` | — | not ported | QSocketNotifier: no Qt in Rust. |
| `postedFromAnotherThreadWakes` | — | not ported | Qt's wakeUp on the Atrament loop: no Qt in Rust. The winit host's `EventLoopProxy` wake has no test either. |
| `exitFromAnotherThreadWakes` | — | not ported | QCoreApplication::exit across threads: no Qt in Rust. |
| `waitsWithoutSpinning` | — | not ported | Qt dispatcher: no Qt in Rust. |
| `deleteLaterWaitsForANestedLoop` | — | not ported | DeleteLater / QEventLoop: no Qt in Rust. |
| `deleteLaterDeletes` | — | not ported | DeleteLater: no Qt in Rust. |
| `platformTasksRunInQtsLoop` | — | not ported | Platform tasks inside Qt's loop: no Qt in Rust. |
| `lostDisplay` | — | not ported | Qt loop ending on a lost display: no Qt in Rust. winit reports a lost connection itself. |
| `processEventsWithoutWaiting` | — | not ported | QCoreApplication::processEvents: no Qt in Rust. |

### tst_atrament_xkbinput.cpp

`tests/atrament/freedesktop/tst_atrament_xkbinput.cpp` — 10 functions: 0 ported, 2 covered by, 8 not ported.

The C++ Wayland and X11 platforms share their own input layer (`freedesktop/xkbinput.h`): an XKB keymap and state, evdev buttons, wheel axes, click counting, a seat router with key repeat, shm pixels and UTF conversion. In Rust, winit does XKB (keymap, compose, dead keys, key repeat) and routes per-window events. `atrament-winit/src/keys.rs` maps winit's logical keys and text to keystrokes, and is tested. `atrament-winit/src/host.rs` maps buttons, wheel, touch and click counts, and is untested. Frames are presented through wgpu, not shm.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `keystrokes` | `atrament-winit/src/keys.rs::tests::names_and_text`, `atrament-winit/src/keys.rs::tests::polish_diacritics_by_altgr_dead_keys_and_compose` | covered by | Mapped from winit's `Key` rather than xkb keysyms. Covered: Enter, a, Shift+A → a/"A", Ctrl+s with no text, space, F5, a lone Shift, ą, Shift → Ó. Missing rows: Tab/Shift+Tab, Escape, arrows, PageUp/Down, Home/End, Menu, keypad Enter, Ctrl+space, digits. `key_name` stops at F12, so the C++ "F35" row would fail. |
| `buttons` | — | not ported | Evdev button codes are winit's. host.rs `button()` (winit's `MouseButton` → Atrament's) has no test. |
| `wheel` | — | not ported | Wheel axes are winit's `MouseScrollDelta`. host.rs's line (×40) and pixel mapping has no test. |
| `clickCounts` | — | not ported | Host.rs counts clicks itself (`click_count`); no test. |
| `pixelsIntoShm` | — | not ported | The winit host presents through wgpu, never into wl_shm/X shm buffers. |
| `utf` | — | not ported | UTF-8 ↔ UTF-16 conversion: Rust text is UTF-8 throughout. |
| `pointerRouted` | — | not ported | Seat-to-window routing is winit's: each `WindowEvent` names its window. host.rs's pointer handling has no unit test. |
| `touchRouted` | — | not ported | Winit's `WindowEvent::Touch`. host.rs's first finger as a Touch pointer, and cancel → cancelled up, have no test. |
| `keyboardRouted` | `atrament-winit/src/keys.rs::tests::polish_diacritics_by_altgr_dead_keys_and_compose`, `atrament-winit/src/keys.rs::tests::names_and_text` | covered by | Keymap compiling, focus enter/leave and modifier masks are winit's. Tested: what the "pl" keymap gives (AltGr+a = ą with no alt modifier), and Ctrl producing no text. |
| `keyRepeats` | — | not ported | Winit generates key repeat itself (`KeyEvent::repeat`, passed through as `is_repeat` by `keys.rs::key_input`). |

### Rust tests without a C++ test

* `atrament-winit/tests/ime.rs::a_key_while_composing_commits_first` — winit's `Ime::Preedit`, then Backspace: the composition is committed before the key (tst_atrament_textinput's `keyWhileComposingCommitsFirst` through the winit host).
* `atrament-winit/tests/ime.rs::the_candidate_window_follows_the_caret` — the cursor area the host gives winit moves with the preedit; no input method with nothing focused (tst_atrament_textinput's `imeBoundsFollowCaret` through the host).
* `atrament-winit/tests/ime.rs::dead_keys_type_through_the_keymap` — a dead acute then "o" types "ó" through `keys::keystroke`.

## wayland

The C++'s own Wayland platform. In Rust, winit is the Wayland client and wgpu presents; the check scripts cover what reaches the app through a compositor.

### tst_atrament_m4gate.cpp

`tests/atrament/wayland/tst_atrament_m4gate.cpp` — 3 functions: 0 ported, 0 covered by, 3 not ported.

This is the C++ app entry's M4 gate: `brulion-atrament` on a headless sway, mapping neither libQt6Gui nor libQt6Quick, and typing reaching a note. Rust has no app entry yet (Phase 9 of docs/RUST.md: the interface on atrament-rs). Rust links no Qt at all, so the maps check has nothing to test.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `guiLibrariesOfMaps` | — | not ported | Parses /proc maps for Qt libraries; Rust links no Qt. |
| `appMapsNoQtGuiOrQuick` | — | not ported | No Rust app entry yet (Phase 9); no Qt in Rust. |
| `typingThroughTheEntryReachesTheNote` | — | not ported | No Rust app entry or notebook view yet (Phase 9). |

### tst_atrament_wayland.cpp

`tests/atrament/wayland/tst_atrament_wayland.cpp` — 16 functions: 0 ported, 6 covered by, 10 not ported.

The C++ has its own Wayland client (`src/atrament/wayland`): cursor-shape-v1, xdg-decoration, xdg_toplevel states, data-device pipes, fractional scale and viewport, shm and WebGPU presentation. In Rust, winit 0.30 is the Wayland client and wgpu presents. `atrament-winit/src/desktop.rs` only checks the globals for `zxdg_decoration_manager_v1`. The windowing behaviour is checked by `check-window.sh` (the gallery presented on headless weston, GPU against CPU) and `check-services.sh` (decorations).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `cursorShapes` | — | not ported | Own Wayland client: cursor-shape-v1 is winit's (`CursorIcon`). host.rs `cursor_icon` has no test. |
| `decorationModes` | `rust/crates/atrament-winit/check-services.sh` | covered by | Decorations come out "Server" on X11 and headless sway (xdg-decoration) and "Client" on headless weston (none), through `desktop.rs::wayland_server_decorations`. |
| `toplevelStatesParsed` | — | not ported | Own Wayland client: xdg_toplevel's configure states are parsed by winit. |
| `resizeEdges` | — | not ported | Own Wayland client: winit's `drag_resize_window` sends xdg resize edges. host.rs maps ResizeEdge → ResizeDirection, untested. |
| `readsToTheEnd` | — | not ported | Own data-offer pipe reading; smithay-clipboard does it in Rust. check-services.sh moves short texts only. |
| `writesAll` | — | not ported | Own pipe writing for a data source; smithay-clipboard's. |
| `drainsAPipe` | — | not ported | Own non-blocking pipe draining for drag and drop; no drag and drop in the winit host. |
| `dropActionsOnWayland` | — | not ported | Wl_data_device drop actions; the winit host has no drag and drop. |
| `bufferGeometries` | — | not ported | Own fractional-scale/viewport buffer sizing; winit (wp_fractional_scale, viewporter) and the wgpu surface do it. |
| `noCompositor` | — | not ported | Own Wayland connect failing; winit's `EventLoop` creation picks the backend. No Rust test. |
| `windowOnHeadlessWeston` | `rust/crates/atrament-winit/check-window.sh` | covered by | The gallery in a winit window on headless weston presents a frame through wgpu and matches the CPU renderer (largest difference ≤ 2). Not checked: posted tasks/timers on the loop, redraw on a change, buffer reuse. |
| `gpuWindowOnHeadlessWeston` | `rust/crates/atrament-winit/check-window.sh` | covered by | Frames on weston come through wgpu on the window's surface (lavapipe by default). |
| `gpuByDefaultOnHeadlessWeston` | `rust/crates/atrament-winit/check-window.sh` | covered by | The winit host has only wgpu presentation, so GPU is the default. There is no CPU/shm fallback without an adapter. |
| `outputScaleOnWeston` | — | not ported | Scale comes from winit's `scale_factor`. check-window.sh runs weston at scale 1; no scale-2 output is tested. |
| `clientDecorationsOnWeston` | `rust/crates/atrament-winit/check-services.sh` | covered by | On headless weston the decorations are "Client" (the app draws its frame). Maximize and restore (`set_maximized`) are not tested. |
| `galleryWithoutQt` | `rust/crates/atrament-winit/check-window.sh` | covered by | The Rust gallery example (no Qt in any Rust crate) runs on headless weston. There is no ldd check, and one section rather than all four. |

### tst_atrament_wayland_sway.cpp

`tests/atrament/wayland/tst_atrament_wayland_sway.cpp` — 14 functions: 1 ported, 5 covered by, 8 not ported.

These tests use a headless sway with a virtual seat, driving the C++ Wayland platform. In Rust, `atrament-winit/tests/sway.rs` (run by `check-ime.sh`) ports the input-method case against the winit host. `check-services.sh` runs the clipboard and primary-selection cases on a headless sway with wl-clipboard. Keyboard, cursor, scale, app id and drag and drop through a compositor have no Rust test.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `clicksReachTheElement` | `atrament-winit/tests/sway.rs::input_method_composes_polish` | covered by | A wlr-virtual-pointer click through sway reaches the winit window and focuses the field. Click counts and the pointer position are not asserted. |
| `typingThroughTheKeymap` | `atrament-winit/src/keys.rs::tests::polish_diacritics_by_altgr_dead_keys_and_compose`, `atrament-winit/src/keys.rs::tests::names_and_text` | covered by | AltGr+a = ą on "pl", Shift and Ctrl at the keystroke level, below winit. No keyboard goes through a compositor's keymap in Rust. |
| `cursorFollowsTheElement` | — | not ported | Cursor-shape-v1 is winit's. host.rs `cursor_icon` mapping and per-element updates have no test. |
| `appIdNamesTheWindow` | — | not ported | The winit host sets no app id (no `with_name` in host.rs), so there is nothing to check. |
| `fractionalScale` | — | not ported | Wp_fractional_scale and viewporter are winit's. No scaled-output test in Rust. |
| `scaleChangesWhileShown` | — | not ported | Winit's `ScaleFactorChanged` (handled in host.rs) has no test. |
| `copyAndPaste` | `rust/crates/atrament-winit/check-services.sh` | covered by | Headless sway with wl-clipboard: the app's clipboard read by wl-paste, and wl-copy's read by the app, Polish both ways (smithay-clipboard). The services example writes and reads directly, not through a field's Ctrl+C/V. |
| `primarySelection` | `rust/crates/atrament-winit/check-services.sh` | covered by | The app's primary selection read by `wl-paste --primary`, and `wl-copy --primary` read by the app, apart from the clipboard. |
| `dragAndDropBetweenClients` | — | not ported | Winit 0.30 has no Wayland drag source or drop target; the host has no drag and drop. |
| `dragAndDropWithinTheWindow` | — | not ported | A platform drag through wl_data_device: no drag and drop in the winit host. Drags inside Atrament itself are atrament-ui's, on the test platform. |
| `dropRefused` | — | not ported | Same: no drag and drop in the winit host. |
| `inputMethodComposesPolish` | `atrament-winit/tests/sway.rs::input_method_composes_polish` | ported | Through `check-ime.sh`: headless sway, an input-method-v2 client, the `ime_field` example on the winit host. Preedit "żó" marked with the caret at 2, "żółw" committed, deactivated when the field goes. The autocorrection row differs: winit 0.30 applies no delete_surrounding_text and sends no surrounding text, so the result is "żółwć". |
| `fcitx5ComposesPolish` | — | not ported | No fcitx5 run in Rust; sway.rs uses its own input-method-v2 client. Compose sequences below winit are in `keys.rs::tests::polish_diacritics_by_altgr_dead_keys_and_compose`. |
| `serverDecorationsAndADraggedFrame` | `rust/crates/atrament-winit/check-services.sh` | covered by | Only the first half: decorations on headless sway are "Server". The dragged frame (`start_move`/`start_resize` → winit's `drag_window`/`drag_resize_window`) is not tested. |

## x11

The C++'s own X11 platform. In Rust, winit is the X11 client, x11-clipboard holds the selections; the check scripts cover what reaches the app through an X server.

### tst_atrament_x11.cpp

`tests/atrament/x11/tst_atrament_x11.cpp` — 22 functions: 0 ported, 4 covered by, 18 not ported.

The C++ has its own X11 client (`src/atrament/x11`: xcb, XKB, XDND, ICCCM selections, EWMH, IBus). In Rust, winit 0.30 is the X11 client: input, cursors, Xft.dpi scale, WM protocols, `_NET_WM_MOVERESIZE`, and XIM for the input method. The selections are x11-clipboard. Covered on Xvfb by `check-window.sh` (a window presenting) and `check-services.sh` (CLIPBOARD and PRIMARY against xclip, xdg-open, decorations "Server").

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `buttons` | — | not ported | Own X11 client: X button numbers are winit's. host.rs button mapping untested. |
| `wheel` | — | not ported | Own X11 client: X wheel buttons 4–7 become winit's `MouseScrollDelta`. |
| `cursors` | — | not ported | Own X11 client: cursor theme names are winit's `CursorIcon`. host.rs `cursor_icon` untested. |
| `moveResizeDirections` | — | not ported | Own X11 client: winit's `drag_window`/`drag_resize_window` send `_NET_WM_MOVERESIZE`. |
| `scales` | — | not ported | Own X11 client: winit reads Xft.dpi for its scale factor. |
| `noServer` | — | not ported | Own X11 connect; winit's `EventLoop` creation. No Rust test. |
| `windowOnXvfb` | `rust/crates/atrament-winit/check-window.sh` | covered by | Under xvfb-run, the gallery in a winit window presents a frame through wgpu and matches the CPU renderer. Not checked: the server's pixels read back, redraw on a change, or a resize from the window manager. |
| `inputOnXvfb` | — | not ported | No Rust test sends XTEST input through an X server: no click or typing reaching an element on X11. The keystroke mapping after winit is in `atrament-winit/src/keys.rs` tests. |
| `cursorOnXvfb` | — | not ported | Winit sets the X cursor. No test checks it follows the element. |
| `closedByTheWindowManager` | — | not ported | WM_DELETE_WINDOW is winit's `CloseRequested`, handled in host.rs and untested. |
| `copyAndPaste` | `rust/crates/atrament-winit/check-services.sh` | covered by | On Xvfb: the app's CLIPBOARD read by xclip, xclip's read by the app, Polish both ways (x11-clipboard). Written and read directly by the services example, not through a field's Ctrl+C/V. |
| `appIdNamesTheWindow` | — | not ported | The winit host sets no app id or WM_CLASS (no `with_name`). |
| `pasteOfALargeText` | — | not ported | ICCCM INCR transfers are x11-clipboard's; check-services.sh moves short texts only. |
| `pasteFromABrokenOwner` | — | not ported | X11-clipboard's read with `X11_READ_TIMEOUT` (1 s, clipboard.rs); no test of an owner that never answers or answers wrongly. |
| `primarySelection` | `rust/crates/atrament-winit/check-services.sh` | covered by | The app's PRIMARY read by `xclip -selection primary`, and xclip's read by the app, apart from CLIPBOARD. |
| `xdndMessages` | — | not ported | Own XDND messages; the winit host has no drag and drop. |
| `dragAndDropBetweenClients` | — | not ported | XDND between clients: no drag source or drop handling in the winit host. |
| `dragAndDropWithinTheWindow` | — | not ported | A platform drag within the window: no drag and drop in the winit host. |
| `dropRefused` | — | not ported | Same: no drag and drop in the winit host. |
| `windowManagerRequests` | — | not ported | EWMH move/resize, `_NET_WM_STATE` and WM_CHANGE_STATE are winit's (`drag_window`, `set_maximized`, `set_minimized`). Only the "Server" decorations on X11 are checked, by check-services.sh. |
| `inputMethodOverIbus` | — | not ported | IBus D-Bus client: winit speaks XIM on X11 instead. No Rust X11 input-method test; `atrament-winit/tests/ime.rs` covers what its `Ime` events do to a field. |
| `galleryWithoutQt` | `rust/crates/atrament-winit/check-window.sh` | covered by | The Rust gallery (no Qt in any Rust crate) runs and presents on Xvfb. There is no ldd check, and one section rather than all four. |

## web

The browser platform.

### tst_atrament_web.cpp

`tests/atrament/web/tst_atrament_web.cpp` — 36 functions: 0 ported, 0 covered by, 36 not ported.

The browser platform (WebAssembly): DOM keys, pointers and wheel, the input mirror, ARIA, the clipboard and drag and drop through the DOM.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `namedKeys` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `lettersAndTheirText` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `modifierOnlyKeysAreNone` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `altGraphTypesItsLetter` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `controlOnAnotherLayoutUsesTheKeyPosition` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `buttons` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `wheelModes` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `cursors` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `mouseClicksCountedByTheBrowser` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `mouseMovesCarryThePressedButton` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `fingerIsATouchPointer` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `wheelAndKeyReleases` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `keysTypeIntoTheFocusedField` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `compositionMarksThenCommits` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `compositionCancelledLeavesNothing` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `androidTextAndBackspace` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `pasteSetsTheClipboardThenPastes` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `ariaRoles` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `snapshotDescribesTheTree` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `nodeIdsRoundTrip` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `galleryFontsAndOptions` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `mirrorIsTheTextAroundTheCaret` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `mirrorEditsReplaceTheirRange` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `mirrorCompositionOverAWord` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `mirrorSentinelIsBackspace` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `appearanceFromMediaQueries` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `damageToPut` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `touchpadPinchFromCtrlWheel` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `twoFingersPinch` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `fileInputFromAPickRequest` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `decodedSizeAndPremultiplied` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `dropEffectsFromTheDom` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `dragTypesAndLines` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `dragOverTheWindow` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `dropTextsAndFiles` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |
| `dropRefusedOrLeft` | — | not ported | Platform not yet in Rust: wave 3/4 (the web) |

## win32

The Windows platform.

### tst_atrament_win32.cpp

`tests/atrament/win32/tst_atrament_win32.cpp` — 63 functions: 0 ported, 0 covered by, 63 not ported.

The Windows platform: Win32 messages, UI Automation, TSF and IMM input methods, OLE drag and drop, WIC decoding. This file uses its own `TEST(name)` macro instead of QtTest slots; each `TEST` is a row.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `namedKeys` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `spaceAndLetters` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `altGrPolishLetters` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `packetAndDeadKeys` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `modifiersFromKeyState` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `buttons` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `wheel` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `clickCounts` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `pixelsIntoDib` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `cursors` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `appearance` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `pointers` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `dropEffects` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `fittedSizes` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `exifOrientations` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `filterPatterns` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `logicalPoints` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `controlTypes` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `patterns` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `liveRegionsAndValueWords` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `eventsAsUiaCalls` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `expandSelectScrollValues` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `toggleStates` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `runtimeIds` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `automationIds` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `headingLevels` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `textUnits` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `textAttributeValues` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `textAttributesOverARange` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `boundsOnTheScreen` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `compositionMarkedThenCommitted` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `compositionTargetClause` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `compositionResultAndANewOne` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `compositionCancelled` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `candidateWindowUnderTheText` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `tsfCompositionMarkedThenUnmarked` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `tsfTextStoreReadsAndEdits` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `frameOnTheScreen` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `gpuFrameAsTheCpus` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `resized` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `movedToAMonitorOfAnotherScale` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `clicksThroughMessages` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `touchThroughPointerInput` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `typingThroughMessages` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `inputMethodThroughTheWindow` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `uiAutomationProvidersInProcess` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `uiAutomationTextPattern` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `uiAutomationTextAttributes` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `uiAutomationTextOfAParagraph` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `uiAutomationExpandSelectScroll` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `uiAutomationReadsAndActs` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `appearanceFollowsWindowsSettings` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `dragAndDropThroughOle` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `dragOutDropsIntoAWindow` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `picturesDecodedByWic` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `photoTurnedAsItsExifSays` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `filesPickedInTheSystemDialog` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `tasksAndTimers` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `timersUnderAnotherLoop` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `lastWindowClosedQuitsAnotherLoop` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `clipboard` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `closeEndsTheLoop` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |
| `galleryWithoutQt` | — | not ported | Platform not yet in Rust: wave 3/4 (Windows) |

## android

The Android platform.

### tst_atrament_android.cpp

`tests/atrament/android/tst_atrament_android.cpp` — 19 functions: 0 ported, 0 covered by, 19 not ported.

The Android platform's pure parts on the desktop: the window buffer, InputConnection with Gboard's call sequences, MotionEvent and KeyEvent.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `windowBufferAsView` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `lockedBoundsAsDamage` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `gboardComposesAWord` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `gboardBackspacesIntoAWord` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `gboardReplacesAWord` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `textAroundTheCaret` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `newCursorPosition` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `deletionsAroundTheCaret` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `deletionKeepsTheComposition` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `surrogatePairs` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `compositionIsOneUndoStep` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `stateToldOncePerBatch` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `noFieldNoConnection` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `fingerTaps` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `aSecondFingerCancels` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `twoFingersPinch` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `pensAndMice` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `keys` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `modifiers` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |

### tst_atrament_android_accessibility.cpp

`tests/atrament/android/tst_atrament_android_accessibility.cpp` — 7 functions: 0 ported, 0 covered by, 7 not ported.

The semantic tree as Android's AccessibilityNodeInfo.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `theRootIsTheView` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `controls` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `auditedSemantics` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `liveRegionsAndPanes` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `clippedToTheScrollingArea` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `actions` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |
| `events` | — | not ported | Platform not yet in Rust: wave 3/4 (Android) |

## qt

The Qt host: Atrament inside Qt Quick. Gone in Rust (winit is the host).

### tst_atrament_qt.cpp

`tests/atrament/qt/tst_atrament_qt.cpp` — 19 functions: 0 ported, 0 covered by, 19 not ported.

The Qt host's GPU renderer (`src/atrament/qt/qrhirenderer.h`, QRhi on Vulkan or OpenGL) against the CPU renderer, and the Qt host's CPU fallback. Rust has no Qt: winit is the host and wgpu the GPU renderer. The scene cases (quads … opaqueBackgroundAndOrder) run against the wgpu renderer in `atrament-gpu/tests/goldens.rs::gpu_cases_match_the_cpu_renderer` (see tst_atrament_gpu); the multi-frame cases (atlas updates, two renderers, path tiles, opacity, batching) have no wgpu test either (see tst_atrament_gpu and tst_atrament_gpuframe).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `quads` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `borders` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `gradients` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `shadows` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `monochromeSprites` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `colorSprites` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `pictures` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `paths` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `underlines` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `masks` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `opaqueBackgroundAndOrder` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `scaleFactors` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `atlasUpdatesAcrossFrames` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `atlasSharedByTwoRenderers` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `pathTilesCached` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `batching` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `opacity` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `busyFrame` | — | not ported | Qt host (QRhi renderer): gone in Rust |
| `cpuFallback` | — | not ported | Qt host (QRhi renderer): gone in Rust |

### tst_atrament_qt_accessibility.cpp

`tests/atrament/qt/tst_atrament_qt_accessibility.cpp` — 9 functions: 0 ported, 0 covered by, 9 not ported.

Atrament's semantic tree through Qt's QAccessible (the Qt host's item as the root). In Rust the tree goes to AccessKit (`atrament-ui/src/accesskit_bridge.rs`), checked over AT-SPI by `rust/crates/atrament-winit/check-atspi.sh`; the tree itself is tested by `atrament-ui/tests/accessibility.rs` (tst_atrament_accessibility).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `itemIsTheRoot` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `actionsAndStates` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `textInput` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `structureAndNames` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `listViewport` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `tabSelectionAsChecked` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `tableInterfaces` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `liveRegionsPanesAndValueTexts` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |
| `structureAndFocusEvents` | — | not ported | Qt host (QAccessible bridge): gone in Rust; AccessKit replaces it |

### tst_atrament_qt_input.cpp

`tests/atrament/qt/tst_atrament_qt_input.cpp` — 16 functions: 0 ported, 0 covered by, 16 not ported.

Qt's input-method queries and events (QInputMethodQueryEvent, QInputMethodEvent, Gboard through Qt on Android) and pointer pass-through in the Qt host. In Rust winit's `Ime` events reach the input handler (`atrament-winit/src/ime.rs`, tested by `atrament-winit/tests/ime.rs`); Gboard's sequences belong to the Android platform (wave 3/4).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `enabledOnlyInAField` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `queriesLeaveTheCompositionOut` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `queriesWithArguments` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `gboardTypesAWord` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `gboardBackspacesIntoAWord` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `gboardReplacesAWord` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `deletionAroundTheCaret` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `desktopPreedit` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `signalForEveryChange` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `pressEndsTheComposition` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `anotherFieldEndsTheComposition` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `pressLeavesTheFocusWhenAsked` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `pressOverNothingGoesThrough` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `unnamedButtonGoesThrough` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `releaseEndsThePress` | — | not ported | Qt host (input methods through Qt): gone in Rust |
| `unusedPinchGoesThrough` | — | not ported | Qt host (input methods through Qt): gone in Rust |

### tst_atrament_qt_item.cpp

`tests/atrament/qt/tst_atrament_qt_item.cpp` — 2 functions: 0 ported, 0 covered by, 2 not ported.

The Qt Quick item that shows an Atrament window (a GPU render node or a CPU texture). Rust has no Qt Quick; a winit window presents through wgpu (`check-window.sh`).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `gpuRenderNode` | — | not ported | Qt host (QQuickItem): gone in Rust |
| `cpuTexture` | — | not ported | Qt host (QQuickItem): gone in Rust |

### tst_atrament_qt_platform.cpp

`tests/atrament/qt/tst_atrament_qt_platform.cpp` — 5 functions: 0 ported, 0 covered by, 5 not ported.

The Qt host's platform: appearance from QStyleHints, the safe area of the item, Qt's defaults. In Rust the appearance comes from the desktop portal (`atrament-freedesktop/tests/appearance.rs`); the platform defaults are not tested (tst_atrament_ui's platformDefaultsChangeNothing).

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `appearanceFromHints` | — | not ported | Qt host (QStyleHints, QQuickItem): gone in Rust |
| `appearanceFollowsStyleHints` | — | not ported | Qt host (QStyleHints, QQuickItem): gone in Rust |
| `safeAreaWithinItem` | — | not ported | Qt host (QStyleHints, QQuickItem): gone in Rust |
| `safeAreaFollowsTheWindow` | — | not ported | Qt host (QStyleHints, QQuickItem): gone in Rust |
| `noShareSheetDefaultFlingLimits` | — | not ported | Qt host (QStyleHints, QQuickItem): gone in Rust |

### tst_atrament_qt_touch.cpp

`tests/atrament/qt/tst_atrament_qt_touch.cpp` — 14 functions: 0 ported, 0 covered by, 14 not ported.

QTouchEvent and QNativeGestureEvent translated into Atrament's touch events by the Qt host. In Rust winit's `Touch` events are translated in `atrament-winit/src/host.rs` (untested); what the window does with fingers is tested in `atrament-ui/tests/touch.rs`.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `fingerDragScrolls` | — | not ported | Qt host (touch translation): gone in Rust |
| `tapClicks` | — | not ported | Qt host (touch translation): gone in Rust |
| `twoFingersPinch` | — | not ported | Qt host (touch translation): gone in Rust |
| `fingersDownTogetherPinch` | — | not ported | Qt host (touch translation): gone in Rust |
| `fingersOnOnePoint` | — | not ported | Qt host (touch translation): gone in Rust |
| `lostFingerEndsThePress` | — | not ported | Qt host (touch translation): gone in Rust |
| `secondFingerEndsTheDrag` | — | not ported | Qt host (touch translation): gone in Rust |
| `thirdFingerChangesNothing` | — | not ported | Qt host (touch translation): gone in Rust |
| `cancelEndsThePress` | — | not ported | Qt host (touch translation): gone in Rust |
| `cancelEndsThePinch` | — | not ported | Qt host (touch translation): gone in Rust |
| `grabTakenEndsThePress` | — | not ported | Qt host (touch translation): gone in Rust |
| `touchpadPinch` | — | not ported | Qt host (touch translation): gone in Rust |
| `touchpadOtherGestures` | — | not ported | Qt host (touch translation): gone in Rust |
| `flingRunsOnFrames` | — | not ported | Qt host (touch translation): gone in Rust |

## qtloop

Qt's event dispatcher on Atrament's loop. Gone in Rust.

### tst_atrament_qtloop.cpp

`tests/atrament/qtloop/tst_atrament_qtloop.cpp` — 6 functions: 0 ported, 0 covered by, 6 not ported.

Qt's event dispatcher on a loop where Qt's own loop never runs (Android's main thread): QTimer, queued calls, deleteLater, socket notifiers. Rust has no Qt, and winit's event loop is the only loop.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `timerFires` | — | not ported | Qt event-loop dispatcher: no Qt in Rust |
| `queuedCallFromAnotherThread` | — | not ported | Qt event-loop dispatcher: no Qt in Rust |
| `deleteLaterDeletes` | — | not ported | Qt event-loop dispatcher: no Qt in Rust |
| `socketNotifier` | — | not ported | Qt event-loop dispatcher: no Qt in Rust |
| `neverWaitsInside` | — | not ported | Qt event-loop dispatcher: no Qt in Rust |
| `wakeAfterTheDispatcherIsGone` | — | not ported | Qt event-loop dispatcher: no Qt in Rust |

## editor

The app's block editor on Atrament: Phase 9 of docs/RUST.md.

### tst_atrament_chips.cpp

`tests/atrament/editor/tst_atrament_chips.cpp` — 5 functions: 0 ported, 0 covered by, 5 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `chipWhileEditing` | — | not ported | App editor: Phase 9 |
| `caretTreatsTheChipAsOne` | — | not ported | App editor: Phase 9 |
| `clicksOpenTheDialogOrTheMenu` | — | not ported | App editor: Phase 9 |
| `wordsFollowTheLocaleAndTheDay` | — | not ported | App editor: Phase 9 |
| `chipInAnEditedCell` | — | not ported | App editor: Phase 9 |

### tst_atrament_codelines.cpp

`tests/atrament/editor/tst_atrament_codelines.cpp` — 3 functions: 0 ported, 0 covered by, 3 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `numbersLeftOfTheCode` | — | not ported | App editor: Phase 9 |
| `wrappedLineNumberedOnce` | — | not ported | App editor: Phase 9 |
| `editedCodeNumbered` | — | not ported | App editor: Phase 9 |

### tst_atrament_databases.cpp

`tests/atrament/editor/tst_atrament_databases.cpp` — 41 functions: 0 ported, 0 covered by, 41 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `fieldBesideSteps` | — | not ported | App editor: Phase 9 |
| `cellBesideSteps` | — | not ported | App editor: Phase 9 |
| `valueTypedAndWritten` | — | not ported | App editor: Phase 9 |
| `escapeLeavesItUnwritten` | — | not ported | App editor: Phase 9 |
| `tabAndArrowsMoveTheEdit` | — | not ported | App editor: Phase 9 |
| `checkboxToggled` | — | not ported | App editor: Phase 9 |
| `statusMenuAsked` | — | not ported | App editor: Phase 9 |
| `headerSortsAndAsksMenu` | — | not ported | App editor: Phase 9 |
| `headerToolsAskMenus` | — | not ported | App editor: Phase 9 |
| `newRowAdded` | — | not ported | App editor: Phase 9 |
| `newRowDropped` | — | not ported | App editor: Phase 9 |
| `newRowOnADay` | — | not ported | App editor: Phase 9 |
| `embeddedBaseDrawn` | — | not ported | App editor: Phase 9 |
| `cursorKeys` | — | not ported | App editor: Phase 9 |
| `rectangleCopiedAsTsv` | — | not ported | App editor: Phase 9 |
| `typedCharacterEdits` | — | not ported | App editor: Phase 9 |
| `cursorEnds` | — | not ported | App editor: Phase 9 |
| `cursorTakesOverFromThePage` | — | not ported | App editor: Phase 9 |
| `composedWordWritten` | — | not ported | App editor: Phase 9 |
| `cursorClampedWhenRowsGo` | — | not ported | App editor: Phase 9 |
| `otherKeysAndKinds` | — | not ported | App editor: Phase 9 |
| `cellsAndSummariesDrawn` | — | not ported | App editor: Phase 9 |
| `cursorAndRectangleDrawn` | — | not ported | App editor: Phase 9 |
| `cardDraggedToAnotherColumn` | — | not ported | App editor: Phase 9 |
| `cardDragCancelled` | — | not ported | App editor: Phase 9 |
| `pillDraggedToAnotherDay` | — | not ported | App editor: Phase 9 |
| `cardDraggedWithAFinger` | — | not ported | App editor: Phase 9 |
| `boardScrolledAtItsEdge` | — | not ported | App editor: Phase 9 |
| `cardDragTakesItsEvents` | — | not ported | App editor: Phase 9 |
| `cardDragEndsAnEdit` | — | not ported | App editor: Phase 9 |
| `calendarDayShowsThreePills` | — | not ported | App editor: Phase 9 |
| `newLookCalendar` | — | not ported | App editor: Phase 9 |
| `newLookCardsUnlinedAtNight` | — | not ported | App editor: Phase 9 |
| `oldLookUnchanged` | — | not ported | App editor: Phase 9 |
| `noticeTexts` | — | not ported | App editor: Phase 9 |
| `countTexts` | — | not ported | App editor: Phase 9 |
| `titlesAndLabels` | — | not ported | App editor: Phase 9 |
| `blockHeaderDrawn` | — | not ported | App editor: Phase 9 |
| `selectedBlockOnTheBand` | — | not ported | App editor: Phase 9 |
| `failedViewDrawn` | — | not ported | App editor: Phase 9 |
| `emptyViewDrawn` | — | not ported | App editor: Phase 9 |

### tst_atrament_diagrams.cpp

`tests/atrament/editor/tst_atrament_diagrams.cpp` — 13 functions: 0 ported, 0 covered by, 13 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `diagramColours` | — | not ported | App editor: Phase 9 |
| `switchesKeepTheQmlViews` | — | not ported | App editor: Phase 9 |
| `mermaidDrawnFromItsScene` | — | not ported | App editor: Phase 9 |
| `chartDrawnWithItsNumbers` | — | not ported | App editor: Phase 9 |
| `heightFollowsWidth` | — | not ported | App editor: Phase 9 |
| `errorShowsSourceAndReason` | — | not ported | App editor: Phase 9 |
| `textAlternativeForScreenReaders` | — | not ported | App editor: Phase 9 |
| `clickEditsTheSource` | — | not ported | App editor: Phase 9 |
| `clickOnTheShownSourcePlacesTheCaret` | — | not ported | App editor: Phase 9 |
| `formulasDrawn` | — | not ported | App editor: Phase 9 |
| `formulasAtramentCannotDrawStayForeign` | — | not ported | App editor: Phase 9 |
| `formulaEditedAsLatex` | — | not ported | App editor: Phase 9 |
| `pageIconDrawnFromItsSvg` | — | not ported | App editor: Phase 9 |

### tst_atrament_editing.cpp

`tests/atrament/editor/tst_atrament_editing.cpp` — 45 functions: 0 ported, 0 covered by, 45 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `clickEditsAtTheCharacter` | — | not ported | App editor: Phase 9 |
| `clickMapsThroughMarkup` | — | not ported | App editor: Phase 9 |
| `typingReachesTheController` | — | not ported | App editor: Phase 9 |
| `enterSplits` | — | not ported | App editor: Phase 9 |
| `backspaceAtStartMerges` | — | not ported | App editor: Phase 9 |
| `deleteAtEndJoins` | — | not ported | App editor: Phase 9 |
| `tabIndentsAndOutdents` | — | not ported | App editor: Phase 9 |
| `altArrowsMoveTheBlock` | — | not ported | App editor: Phase 9 |
| `arrowsGoAcrossBlocks` | — | not ported | App editor: Phase 9 |
| `undoIsThePages` | — | not ported | App editor: Phase 9 |
| `escapeStopsEditing` | — | not ported | App editor: Phase 9 |
| `inputMethodLineBreakSplits` | — | not ported | App editor: Phase 9 |
| `compositionCommittedBeforeEnter` | — | not ported | App editor: Phase 9 |
| `shiftEnterIsALineBreak` | — | not ported | App editor: Phase 9 |
| `taskMarkerRemovedByBackspace` | — | not ported | App editor: Phase 9 |
| `controllerEditingFromOutside` | — | not ported | App editor: Phase 9 |
| `stylerColoursTheField` | — | not ported | App editor: Phase 9 |
| `readOnlyPageDoesNotEdit` | — | not ported | App editor: Phase 9 |
| `foldArrowFolds` | — | not ported | App editor: Phase 9 |
| `selectedBlocksOnABand` | — | not ported | App editor: Phase 9 |
| `shiftArrowsSelectBlocks` | — | not ported | App editor: Phase 9 |
| `bulletAndMenu` | — | not ported | App editor: Phase 9 |
| `calloutDrawnAndEdited` | — | not ported | App editor: Phase 9 |
| `editedBlockForScreenReaders` | — | not ported | App editor: Phase 9 |
| `findMatchesTintedAndSelected` | — | not ported | App editor: Phase 9 |
| `longPressSelects` | — | not ported | App editor: Phase 9 |
| `mouseDragSelectsBlocks` | — | not ported | App editor: Phase 9 |
| `linkClickWithItsPlace` | — | not ported | App editor: Phase 9 |
| `toolbarInsertsAtTheCaret` | — | not ported | App editor: Phase 9 |
| `revealScrollsTheLeast` | — | not ported | App editor: Phase 9 |
| `highlighterRulesColourTheField` | — | not ported | App editor: Phase 9 |
| `codeBlocksDrawnAndEdited` | — | not ported | App editor: Phase 9 |
| `calculationsDrawnAndEdited` | — | not ported | App editor: Phase 9 |
| `rulesDrawnAndEdited` | — | not ported | App editor: Phase 9 |
| `zoomOutKeepsEditedInView` | — | not ported | App editor: Phase 9 |
| `anotherPageOpensAtItsTop` | — | not ported | App editor: Phase 9 |
| `pointsOfLinksAndTaskBoxes` | — | not ported | App editor: Phase 9 |
| `chipAndTagMenus` | — | not ported | App editor: Phase 9 |
| `revealPastEstimatedRows` | — | not ported | App editor: Phase 9 |
| `sourcesAreNoProse` | — | not ported | App editor: Phase 9 |
| `pointsInTheEditedText` | — | not ported | App editor: Phase 9 |
| `taskBoxMenu` | — | not ported | App editor: Phase 9 |
| `taskMenuAtTheCaret` | — | not ported | App editor: Phase 9 |
| `textMenuOnARightClick` | — | not ported | App editor: Phase 9 |
| `textCommandsActOnTheSelection` | — | not ported | App editor: Phase 9 |

### tst_atrament_editor.cpp

`tests/atrament/editor/tst_atrament_editor.cpp` — 22 functions: 0 ported, 0 covered by, 22 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `spansOfRenderedText` | — | not ported | App editor: Phase 9 |
| `cssColours` | — | not ported | App editor: Phase 9 |
| `bundledFaces` | — | not ported | App editor: Phase 9 |
| `boldAndItalicDrawn` | — | not ported | App editor: Phase 9 |
| `drawnAndForeignRows` | — | not ported | App editor: Phase 9 |
| `headingsAndLists` | — | not ported | App editor: Phase 9 |
| `taskForScreenReaders` | — | not ported | App editor: Phase 9 |
| `linksAndTaskBoxesClick` | — | not ported | App editor: Phase 9 |
| `linkHovered` | — | not ported | App editor: Phase 9 |
| `linkClickAndMenuAtTheirPlace` | — | not ported | App editor: Phase 9 |
| `longPageLaysOutWhatIsShown` | — | not ported | App editor: Phase 9 |
| `foldAboveKeepsTheScreen` | — | not ported | App editor: Phase 9 |
| `narrowerWindowReflows` | — | not ported | App editor: Phase 9 |
| `spansCarryShapes` | — | not ported | App editor: Phase 9 |
| `chipsAndCodeDrawnAsShapes` | — | not ported | App editor: Phase 9 |
| `pageIconAsInlineObject` | — | not ported | App editor: Phase 9 |
| `foreignRowsReportTheirFrames` | — | not ported | App editor: Phase 9 |
| `foreignHeightsAreTheDelegates` | — | not ported | App editor: Phase 9 |
| `foreignHeightAboveKeepsTheScreen` | — | not ported | App editor: Phase 9 |
| `headerAndFooterAreTheListsEdges` | — | not ported | App editor: Phase 9 |
| `foreignRowsNearTheView` | — | not ported | App editor: Phase 9 |
| `foreignRowsLeftToQtAccessibility` | — | not ported | App editor: Phase 9 |

### tst_atrament_editor_hosting.cpp

`tests/atrament/editor/tst_atrament_editor_hosting.cpp` — 8 functions: 0 ported, 0 covered by, 8 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `hostsCodeAndTable` | — | not ported | App editor: Phase 9 |
| `followsTheScroll` | — | not ported | App editor: Phase 9 |
| `touchDragOnHostedRowScrolls` | — | not ported | App editor: Phase 9 |
| `tapStaysTheDelegates` | — | not ported | App editor: Phase 9 |
| `wheelOverHostedRowScrolls` | — | not ported | App editor: Phase 9 |
| `hostedItemsAreAccessibleChildren` | — | not ported | App editor: Phase 9 |
| `keyboardComesBackFromHostedRow` | — | not ported | App editor: Phase 9 |
| `headerComesAndGoes` | — | not ported | App editor: Phase 9 |

### tst_atrament_editor_margin.cpp

`tests/atrament/editor/tst_atrament_editor_margin.cpp` — 13 functions: 0 ported, 0 covered by, 13 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `noRuleOnAPage` | — | not ported | App editor: Phase 9 |
| `ticksInTheirColours` | — | not ported | App editor: Phase 9 |
| `ticksOfEveryKindHaveTheirColour` | — | not ported | App editor: Phase 9 |
| `headingTickLevelWithItsLine` | — | not ported | App editor: Phase 9 |
| `editedBlockShowsItsDot` | — | not ported | App editor: Phase 9 |
| `labelOnTheDesktopNoneOnThePhone` | — | not ported | App editor: Phase 9 |
| `clickAndHoldTellTheTick` | — | not ported | App editor: Phase 9 |
| `offDrawsNothingAndMovesNothing` | — | not ported | App editor: Phase 9 |
| `linieRingsStationsAndLines` | — | not ported | App editor: Phase 9 |
| `aTickLands` | — | not ported | App editor: Phase 9 |
| `reducedMotionLandsAtOnce` | — | not ported | App editor: Phase 9 |
| `rowsLeavingTheModelAreForgotten` | — | not ported | App editor: Phase 9 |
| `noRuleThroughTheStream` | — | not ported | App editor: Phase 9 |

### tst_atrament_journal.cpp

`tests/atrament/editor/tst_atrament_journal.cpp` — 43 functions: 0 ported, 0 covered by, 43 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `restoredPlaceWaitsForItsDay` | — | not ported | App editor: Phase 9 |
| `oldPlaceRestoresByOffset` | — | not ported | App editor: Phase 9 |
| `oldPlaceWaitsForItsDay` | — | not ported | App editor: Phase 9 |
| `blockKeptAtTheListsEnd` | — | not ported | App editor: Phase 9 |
| `blockBelowAShortDaysLast` | — | not ported | App editor: Phase 9 |
| `restoredIntoTheBlockNotItsTop` | — | not ported | App editor: Phase 9 |
| `placeAtABlocksTop` | — | not ported | App editor: Phase 9 |
| `landedRestoreAsksNoMoreFrames` | — | not ported | App editor: Phase 9 |
| `jumpEndsTheWait` | — | not ported | App editor: Phase 9 |
| `blockGoneFallsBackToOffset` | — | not ported | App editor: Phase 9 |
| `promptForTheDevice` | — | not ported | App editor: Phase 9 |
| `textColumnOfAWidth` | — | not ported | App editor: Phase 9 |
| `columnFollowsTheWindowsWidth` | — | not ported | App editor: Phase 9 |
| `daysLaidOutInOrder` | — | not ported | App editor: Phase 9 |
| `headingAndOpenAsPage` | — | not ported | App editor: Phase 9 |
| `dayAboveMeasuredLaterMovesNothing` | — | not ported | App editor: Phase 9 |
| `arrowsCrossIntoTheNextDay` | — | not ported | App editor: Phase 9 |
| `enterAndBackspaceStayInTheDay` | — | not ported | App editor: Phase 9 |
| `newDayFileMadeByTheFirstEdit` | — | not ported | App editor: Phase 9 |
| `selectionAcrossDays` | — | not ported | App editor: Phase 9 |
| `findInEveryDay` | — | not ported | App editor: Phase 9 |
| `onlyDaysNearTheViewAreMade` | — | not ported | App editor: Phase 9 |
| `viewStateRoundTrip` | — | not ported | App editor: Phase 9 |
| `dateScrolledTo` | — | not ported | App editor: Phase 9 |
| `newDayAtMidnightMovesNothing` | — | not ported | App editor: Phase 9 |
| `anotherDayEditedStopsTheFirst` | — | not ported | App editor: Phase 9 |
| `enterAtTheBottomKeepsTheBlockInView` | — | not ported | App editor: Phase 9 |
| `tapUnderTheBlocksAddsOne` | — | not ported | App editor: Phase 9 |
| `composedWordKeptWhenAnotherDayIsActivated` | — | not ported | App editor: Phase 9 |
| `mouseDragAcrossDaysScrollsTheStream` | — | not ported | App editor: Phase 9 |
| `fingerSelectionAcrossDaysScrolls` | — | not ported | App editor: Phase 9 |
| `zoomShowsTheDaysTop` | — | not ported | App editor: Phase 9 |
| `blockMovedIntoAnotherDay` | — | not ported | App editor: Phase 9 |
| `blockDraggedPastTheEdgeLandsInADayScrolledIn` | — | not ported | App editor: Phase 9 |
| `longDayLaidOutWhereItShows` | — | not ported | App editor: Phase 9 |
| `longDayRowsMeasuredLateMoveNothing` | — | not ported | App editor: Phase 9 |
| `longDayRevealsADeepBlock` | — | not ported | App editor: Phase 9 |
| `activatingADayKeepsAnothersSelection` | — | not ported | App editor: Phase 9 |
| `shiftArrowsBackAcrossADaysEdge` | — | not ported | App editor: Phase 9 |
| `spanDaysScrolledAwayGoAndComeBack` | — | not ported | App editor: Phase 9 |
| `spanDayWrittenInGoesFarAway` | — | not ported | App editor: Phase 9 |
| `sourceModeOpensTheDayAsAPage` | — | not ported | App editor: Phase 9 |
| `undoAndRedoInADay` | — | not ported | App editor: Phase 9 |

### tst_atrament_media.cpp

`tests/atrament/editor/tst_atrament_media.cpp` — 35 functions: 0 ported, 0 covered by, 35 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `audioCardDrawnAndPlayed` | — | not ported | App editor: Phase 9 |
| `videoCardPosterAndScreen` | — | not ported | App editor: Phase 9 |
| `nothingPlaysHere` | — | not ported | App editor: Phase 9 |
| `cardFollowsThePlayer` | — | not ported | App editor: Phase 9 |
| `lengthsAndSeeking` | — | not ported | App editor: Phase 9 |
| `cardsToldOncePerFile` | — | not ported | App editor: Phase 9 |
| `longNameOnOneLine` | — | not ported | App editor: Phase 9 |
| `databaseTableDrawn` | — | not ported | App editor: Phase 9 |
| `databaseListDrawn` | — | not ported | App editor: Phase 9 |
| `databaseGalleryDrawn` | — | not ported | App editor: Phase 9 |
| `databaseBoardDrawn` | — | not ported | App editor: Phase 9 |
| `databaseCalendarDrawn` | — | not ported | App editor: Phase 9 |
| `baseBlockDrawn` | — | not ported | App editor: Phase 9 |
| `pictureKeepsItsSizeAndIsDrawn` | — | not ported | App editor: Phase 9 |
| `pictureNamedForScreenReaders` | — | not ported | App editor: Phase 9 |
| `pictureClickOpensBesideEdits` | — | not ported | App editor: Phase 9 |
| `widePictureFitsTheColumn` | — | not ported | App editor: Phase 9 |
| `heldWhileShown` | — | not ported | App editor: Phase 9 |
| `undecodablePictureNamesItsFormat` | — | not ported | App editor: Phase 9 |
| `foreignKindsStayTheDelegates` | — | not ported | App editor: Phase 9 |
| `fileChipsAndPdfThumbnails` | — | not ported | App editor: Phase 9 |
| `pdfBeingDrawnOrFailed` | — | not ported | App editor: Phase 9 |
| `pdfTileShapes` | — | not ported | App editor: Phase 9 |
| `pdfCaption` | — | not ported | App editor: Phase 9 |
| `editedRowKeepsItsPictures` | — | not ported | App editor: Phase 9 |
| `transclusionDrawnWithLinksAndTasks` | — | not ported | App editor: Phase 9 |
| `queryResultsDrawn` | — | not ported | App editor: Phase 9 |
| `queryEditedIsTheDelegates` | — | not ported | App editor: Phase 9 |
| `queryResultEndsWithAnEllipsis` | — | not ported | App editor: Phase 9 |
| `selectedBandIsOnePiece` | — | not ported | App editor: Phase 9 |
| `linkMenusInEmbedsAndResults` | — | not ported | App editor: Phase 9 |
| `animatedPictureAnimatesOnScreen` | — | not ported | App editor: Phase 9 |
| `spinnerWhileAPictureLoads` | — | not ported | App editor: Phase 9 |
| `webPictureNotShownYet` | — | not ported | App editor: Phase 9 |
| `drawingFromItsProvider` | — | not ported | App editor: Phase 9 |

### tst_atrament_picturecache.cpp

`tests/atrament/editor/tst_atrament_picturecache.cpp` — 19 functions: 0 ported, 0 covered by, 19 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `sidesInSteps` | — | not ported | App editor: Phase 9 |
| `decodesForTheSide` | — | not ported | App editor: Phase 9 |
| `dataUrlsAndNames` | — | not ported | App editor: Phase 9 |
| `budgetEvictsTheLeastRecent` | — | not ported | App editor: Phase 9 |
| `refusesHugeHeaders` | — | not ported | App editor: Phase 9 |
| `failureRemembered` | — | not ported | App editor: Phase 9 |
| `animatedGifFrames` | — | not ported | App editor: Phase 9 |
| `largeAnimationDecodedSmaller` | — | not ported | App editor: Phase 9 |
| `imageProviderPictures` | — | not ported | App editor: Phase 9 |
| `photosTurnedByTheirOrientation` | — | not ported | App editor: Phase 9 |
| `platformDecodesStillPictures` | — | not ported | App editor: Phase 9 |
| `animationsStayWithTheReader` | — | not ported | App editor: Phase 9 |
| `readerWhenThePlatformHasNone` | — | not ported | App editor: Phase 9 |
| `browserDecodesLater` | — | not ported | App editor: Phase 9 |
| `hugePicturesNeverReachThePlatform` | — | not ported | App editor: Phase 9 |
| `wrongAnswersAreNone` | — | not ported | App editor: Phase 9 |
| `svgDrawnByAtrament` | — | not ported | App editor: Phase 9 |
| `svgBeyondTheSubsetIsNotDrawn` | — | not ported | App editor: Phase 9 |
| `svgInTheCache` | — | not ported | App editor: Phase 9 |

### tst_atrament_selection.cpp

`tests/atrament/editor/tst_atrament_selection.cpp` — 25 functions: 0 ported, 0 covered by, 25 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `escapeThenSelectionKeys` | — | not ported | App editor: Phase 9 |
| `arrowsMoveTheSelection` | — | not ported | App editor: Phase 9 |
| `enterEditsAndFoldKey` | — | not ported | App editor: Phase 9 |
| `deleteAndUndoByteForByte` | — | not ported | App editor: Phase 9 |
| `rangeMovedAndIndented` | — | not ported | App editor: Phase 9 |
| `pasteOverTheSelection` | — | not ported | App editor: Phase 9 |
| `pickedBlocksWithGaps` | — | not ported | App editor: Phase 9 |
| `insertAndDeleteKeys` | — | not ported | App editor: Phase 9 |
| `hostTakesItsCommands` | — | not ported | App editor: Phase 9 |
| `pageEdgesAskTheHost` | — | not ported | App editor: Phase 9 |
| `keysWhileEditingAreTheFields` | — | not ported | App editor: Phase 9 |
| `bandGeometry` | — | not ported | App editor: Phase 9 |
| `bandUnderAForeignRow` | — | not ported | App editor: Phase 9 |
| `gripOverAHostedRow` | — | not ported | App editor: Phase 9 |
| `longPressDraggedExtends` | — | not ported | App editor: Phase 9 |
| `gripsDragTheEnds` | — | not ported | App editor: Phase 9 |
| `pickingLongPressDoesNotDrag` | — | not ported | App editor: Phase 9 |
| `fingerAtTheEdgeScrolls` | — | not ported | App editor: Phase 9 |
| `mouseDragAtTheEdgeScrolls` | — | not ported | App editor: Phase 9 |
| `bulletDragMovesBlocks` | — | not ported | App editor: Phase 9 |
| `bulletClickStillZooms` | — | not ported | App editor: Phase 9 |
| `longPressOnSelectionMoves` | — | not ported | App editor: Phase 9 |
| `bulletDragDeeperAndShallower` | — | not ported | App editor: Phase 9 |
| `dropIntoAFoldedBlockOpensIt` | — | not ported | App editor: Phase 9 |
| `moveAcrossParents` | — | not ported | App editor: Phase 9 |

### tst_atrament_spell.cpp

`tests/atrament/editor/tst_atrament_spell.cpp` — 9 functions: 0 ported, 0 covered by, 9 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `editedTextMarked` | — | not ported | App editor: Phase 9 |
| `wordBeingTypedWaits` | — | not ported | App editor: Phase 9 |
| `drawnRowsMarkedWhereShownAsWritten` | — | not ported | App editor: Phase 9 |
| `wholePageOffMarksOnlyTheEditedText` | — | not ported | App editor: Phase 9 |
| `codeIsNotChecked` | — | not ported | App editor: Phase 9 |
| `rightClickOpensTheSpellingMenu` | — | not ported | App editor: Phase 9 |
| `tapOnTouchOpensTheSpellingMenu` | — | not ported | App editor: Phase 9 |
| `correctionAndDictionary` | — | not ported | App editor: Phase 9 |
| `textMenuCarriesTheMisspelledWord` | — | not ported | App editor: Phase 9 |

### tst_atrament_tables.cpp

`tests/atrament/editor/tst_atrament_tables.cpp` — 32 functions: 0 ported, 0 covered by, 32 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `tableDrawnByAtrament` | — | not ported | App editor: Phase 9 |
| `gridGeometry` | — | not ported | App editor: Phase 9 |
| `gridLook` | — | not ported | App editor: Phase 9 |
| `columnAlignment` | — | not ported | App editor: Phase 9 |
| `wideTableScrollsSideways` | — | not ported | App editor: Phase 9 |
| `linkInACellClicked` | — | not ported | App editor: Phase 9 |
| `cellToolTips` | — | not ported | App editor: Phase 9 |
| `linkInACellHovered` | — | not ported | App editor: Phase 9 |
| `cellLinkMenuOrTheRowsSelection` | — | not ported | App editor: Phase 9 |
| `clickEditsTheCellAtTheCharacter` | — | not ported | App editor: Phase 9 |
| `typingWritesTheFile` | — | not ported | App editor: Phase 9 |
| `tabAndEnterBetweenCells` | — | not ported | App editor: Phase 9 |
| `arrowsAcrossRowsAndOutOfTheTable` | — | not ported | App editor: Phase 9 |
| `arrowsFromTableToTable` | — | not ported | App editor: Phase 9 |
| `tableEditedByTheController` | — | not ported | App editor: Phase 9 |
| `blocksSelectedEndTheCell` | — | not ported | App editor: Phase 9 |
| `upIntoAWrappedLastRow` | — | not ported | App editor: Phase 9 |
| `farCellScrolledTo` | — | not ported | App editor: Phase 9 |
| `escapeCancelsTheCell` | — | not ported | App editor: Phase 9 |
| `undoKeepsTheCellEdited` | — | not ported | App editor: Phase 9 |
| `rowsAndColumnsByKeys` | — | not ported | App editor: Phase 9 |
| `addButtons` | — | not ported | App editor: Phase 9 |
| `tablesForScreenReaders` | — | not ported | App editor: Phase 9 |
| `readOnlyTableIsNotEdited` | — | not ported | App editor: Phase 9 |
| `foreignWhenNotDrawn` | — | not ported | App editor: Phase 9 |
| `cellSelectionByKeys` | — | not ported | App editor: Phase 9 |
| `cellSelectionByShiftClick` | — | not ported | App editor: Phase 9 |
| `copyCutDeleteAndPasteCells` | — | not ported | App editor: Phase 9 |
| `typingOverASelectedCell` | — | not ported | App editor: Phase 9 |
| `cellSelectionDrawnAndRead` | — | not ported | App editor: Phase 9 |
| `filterRow` | — | not ported | App editor: Phase 9 |
| `cellToolsAndMenus` | — | not ported | App editor: Phase 9 |

### tst_atrament_vim.cpp

`tests/atrament/editor/tst_atrament_vim.cpp` — 11 functions: 0 ported, 0 covered by, 11 not ported.

The app's block editor drawn by Atrament (`src/app/editor/atrament/`), not the framework: it is written in Rust with the app, in Phase 9 of docs/RUST.md (the interface on atrament-rs, Qt out). Rust has no editor yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `blocks` | — | not ported | App editor: Phase 9 |
| `fieldFollowsVim` | — | not ported | App editor: Phase 9 |
| `modesShapeTheCaret` | — | not ported | App editor: Phase 9 |
| `nothingTypedInCommandModes` | — | not ported | App editor: Phase 9 |
| `visualSelectionIsTheFields` | — | not ported | App editor: Phase 9 |
| `visualOverBlocksDrawsTheBand` | — | not ported | App editor: Phase 9 |
| `mouseSelectionBecomesVisual` | — | not ported | App editor: Phase 9 |
| `idleEscapeGoesToTheEditor` | — | not ported | App editor: Phase 9 |
| `editorShortcutsPass` | — | not ported | App editor: Phase 9 |
| `scrollAndViewRows` | — | not ported | App editor: Phase 9 |
| `offChangesNothing` | — | not ported | App editor: Phase 9 |

## views

The app's views on Atrament: Phase 9 of docs/RUST.md.

### tst_atrament_agenda.cpp

`tests/atrament/views/tst_atrament_agenda.cpp` — 18 functions: 0 ported, 0 covered by, 18 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `daysDrawn` | — | not ported | App view: Phase 9 |
| `discs` | — | not ported | App view: Phase 9 |
| `headerAndJournalClicks` | — | not ported | App view: Phase 9 |
| `entryClicksAndMenus` | — | not ported | App view: Phase 9 |
| `keysMoveAndPick` | — | not ported | App view: Phase 9 |
| `tabThroughEntries` | — | not ported | App view: Phase 9 |
| `kindLabels` | — | not ported | App view: Phase 9 |
| `subtitles` | — | not ported | App view: Phase 9 |
| `narrowRowsHaveNoChips` | — | not ported | App view: Phase 9 |
| `dayShownAtTheTop` | — | not ported | App view: Phase 9 |
| `laidOutAsTheQmlList` | — | not ported | App view: Phase 9 |
| `daysFollowTheModel` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |
| `partsByName` | — | not ported | App view: Phase 9 |
| `newLookOverdueFirstAndCrimson` | — | not ported | App view: Phase 9 |
| `newLookChipsNeverCut` | — | not ported | App view: Phase 9 |
| `newLookTimesAndAlarms` | — | not ported | App view: Phase 9 |
| `newLookChipsAndFields` | — | not ported | App view: Phase 9 |

### tst_atrament_bottomnav.cpp

`tests/atrament/views/tst_atrament_bottomnav.cpp` — 18 functions: 0 ported, 0 covered by, 18 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `capsuleAndItems` | — | not ported | App view: Phase 9 |
| `currentPillWithItsName` | — | not ported | App view: Phase 9 |
| `tapsAsk` | — | not ported | App view: Phase 9 |
| `extensionsButtons` | — | not ported | App view: Phase 9 |
| `accessibility` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |
| `capsuleRoundedWithItsEdge` | — | not ported | App view: Phase 9 |
| `itemsShareTheRest` | — | not ported | App view: Phase 9 |
| `staleItemsForgotten` | — | not ported | App view: Phase 9 |
| `hoverAndPressTint` | — | not ported | App view: Phase 9 |
| `badgeAtTheIconsCorner` | — | not ported | App view: Phase 9 |
| `longNameElidedInItsPill` | — | not ported | App view: Phase 9 |
| `uiFontFromTheTokens` | — | not ported | App view: Phase 9 |
| `partsByName` | — | not ported | App view: Phase 9 |
| `namedPillAsNavPill` | — | not ported | App view: Phase 9 |
| `namedLookFromItsMap` | — | not ported | App view: Phase 9 |
| `captureAtThePillsEnd` | — | not ported | App view: Phase 9 |
| `captureLookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_canvasboard.cpp

`tests/atrament/views/tst_atrament_canvasboard.cpp` — 9 functions: 0 ported, 0 covered by, 9 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `widths` | — | not ported | App view: Phase 9 |
| `snappedFrames` | — | not ported | App view: Phase 9 |
| `groupAndEdgeOnTheCamera` | — | not ported | App view: Phase 9 |
| `edgeSelectedInTheAccent` | — | not ported | App view: Phase 9 |
| `followsTheCamera` | — | not ported | App view: Phase 9 |
| `groupWithoutColour` | — | not ported | App view: Phase 9 |
| `groupBackgroundPicture` | — | not ported | App view: Phase 9 |
| `newLookGroupOnLayerTwo` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_chatblocks.cpp

`tests/atrament/views/tst_atrament_chatblocks.cpp` — 6 functions: 0 ported, 0 covered by, 6 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `paragraphsAndHeadings` | — | not ported | App view: Phase 9 |
| `listItems` | — | not ported | App view: Phase 9 |
| `codeRuleTableQuote` | — | not ported | App view: Phase 9 |
| `inlineRuns` | — | not ported | App view: Phase 9 |
| `tableCells` | — | not ported | App view: Phase 9 |
| `emptyAndMalformed` | — | not ported | App view: Phase 9 |

### tst_atrament_chattranscript.cpp

`tests/atrament/views/tst_atrament_chattranscript.cpp` — 47 functions: 0 ported, 0 covered by, 47 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `messagesDrawn` | — | not ported | App view: Phase 9 |
| `bubblesOnTheirSides` | — | not ported | App view: Phase 9 |
| `bubbleAsWideAsItsText` | — | not ported | App view: Phase 9 |
| `blocksOfAMessage` | — | not ported | App view: Phase 9 |
| `headingsBySize` | — | not ported | App view: Phase 9 |
| `tableGrid` | — | not ported | App view: Phase 9 |
| `listNesting` | — | not ported | App view: Phase 9 |
| `ruleDrawn` | — | not ported | App view: Phase 9 |
| `quoteAndTask` | — | not ported | App view: Phase 9 |
| `linkFollowed` | — | not ported | App view: Phase 9 |
| `menuAtThePointer` | — | not ported | App view: Phase 9 |
| `menuOnALongPress` | — | not ported | App view: Phase 9 |
| `notSentFadedAndRuled` | — | not ported | App view: Phase 9 |
| `reportedAnswerFolded` | — | not ported | App view: Phase 9 |
| `subConversationOpens` | — | not ported | App view: Phase 9 |
| `parsedOncePerMessage` | — | not ported | App view: Phase 9 |
| `shownFromItsEnd` | — | not ported | App view: Phase 9 |
| `messageShownInTheMiddle` | — | not ported | App view: Phase 9 |
| `foundMessageFramed` | — | not ported | App view: Phase 9 |
| `timeOnItsSide` | — | not ported | App view: Phase 9 |
| `dayAboveALaterMessage` | — | not ported | App view: Phase 9 |
| `longMessageOpensAtItsEnd` | — | not ported | App view: Phase 9 |
| `revealAndParts` | — | not ported | App view: Phase 9 |
| `rowsAfterTheViewOpened` | — | not ported | App view: Phase 9 |
| `bubblePaddingAndSpacing` | — | not ported | App view: Phase 9 |
| `tableInANarrowBubble` | — | not ported | App view: Phase 9 |
| `emptyMessageBubble` | — | not ported | App view: Phase 9 |
| `firstLinkOfMany` | — | not ported | App view: Phase 9 |
| `footerReserved` | — | not ported | App view: Phase 9 |
| `picturesAboveTheText` | — | not ported | App view: Phase 9 |
| `picturesCroppedAndNarrow` | — | not ported | App view: Phase 9 |
| `selectionRange` | — | not ported | App view: Phase 9 |
| `selectedTextOfBlocks` | — | not ported | App view: Phase 9 |
| `dragSelectsAndCopies` | — | not ported | App view: Phase 9 |
| `dragBeyondTheText` | — | not ported | App view: Phase 9 |
| `slopAndPlainClick` | — | not ported | App view: Phase 9 |
| `selectionForgottenWithItsMessage` | — | not ported | App view: Phase 9 |
| `tableCellsNotSelectable` | — | not ported | App view: Phase 9 |
| `keysWithAndWithoutASelection` | — | not ported | App view: Phase 9 |
| `dragFromOutsideMovesNothing` | — | not ported | App view: Phase 9 |
| `selectionAcrossBlocks` | — | not ported | App view: Phase 9 |
| `clickClearsTheSelection` | — | not ported | App view: Phase 9 |
| `menuOnTheSelection` | — | not ported | App view: Phase 9 |
| `workLogHostedAboveTheBubble` | — | not ported | App view: Phase 9 |
| `drawingsHostedInTheBubble` | — | not ported | App view: Phase 9 |
| `hostedPartsOfRowsShownOnly` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_codefile.cpp

`tests/atrament/views/tst_atrament_codefile.cpp` — 20 functions: 0 ported, 0 covered by, 20 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `linesDrawnWithNumbersAndColours` | — | not ported | App view: Phase 9 |
| `gutterStaysWhileScrolledSideways` | — | not ported | App view: Phase 9 |
| `clickAndShiftClickSelect` | — | not ported | App view: Phase 9 |
| `dragOverTheNumbersSelects` | — | not ported | App view: Phase 9 |
| `rightClickAsksForTheMenu` | — | not ported | App view: Phase 9 |
| `keys` | — | not ported | App view: Phase 9 |
| `lineShownAndTopLineKept` | — | not ported | App view: Phase 9 |
| `modelChangesAreDrawn` | — | not ported | App view: Phase 9 |
| `lookFromAMap` | — | not ported | App view: Phase 9 |
| `partsByName` | — | not ported | App view: Phase 9 |
| `noModel` | — | not ported | App view: Phase 9 |
| `scrollingAfterAShownLine` | — | not ported | App view: Phase 9 |
| `sidewaysBarFollowsAndDrives` | — | not ported | App view: Phase 9 |
| `sidewaysScrollAlone` | — | not ported | App view: Phase 9 |
| `dragEdges` | — | not ported | App view: Phase 9 |
| `matchesAndTheMarkedNumber` | — | not ported | App view: Phase 9 |
| `fingerTapSelects` | — | not ported | App view: Phase 9 |
| `fingerOnTheNumbersSelectsWithoutScrolling` | — | not ported | App view: Phase 9 |
| `fingerUpScrolls` | — | not ported | App view: Phase 9 |
| `fingerAcrossMovesTheLinesSideways` | — | not ported | App view: Phase 9 |

### tst_atrament_daypanel.cpp

`tests/atrament/views/tst_atrament_daypanel.cpp` — 8 functions: 0 ported, 0 covered by, 8 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `todayDrawn` | — | not ported | App view: Phase 9 |
| `anotherDay` | — | not ported | App view: Phase 9 |
| `clicks` | — | not ported | App view: Phase 9 |
| `overdueFolds` | — | not ported | App view: Phase 9 |
| `partsByName` | — | not ported | App view: Phase 9 |
| `edgesAndLook` | — | not ported | App view: Phase 9 |
| `newLookToday` | — | not ported | App view: Phase 9 |
| `newLookClicksAndAnotherDay` | — | not ported | App view: Phase 9 |

### tst_atrament_diff.cpp

`tests/atrament/views/tst_atrament_diff.cpp` — 21 functions: 0 ported, 0 covered by, 21 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rowsParsed` | — | not ported | App view: Phase 9 |
| `rowsParsedOnlyWhenAnotherList` | — | not ported | App view: Phase 9 |
| `lineSpans` | — | not ported | App view: Phase 9 |
| `unifiedRows` | — | not ported | App view: Phase 9 |
| `splitRows` | — | not ported | App view: Phase 9 |
| `hunkButtonsAsk` | — | not ported | App view: Phase 9 |
| `skipRowExpands` | — | not ported | App view: Phase 9 |
| `clickSelects` | — | not ported | App view: Phase 9 |
| `selectedRowsTinted` | — | not ported | App view: Phase 9 |
| `currentMatchMarkedAndShown` | — | not ported | App view: Phase 9 |
| `wrappedLinesAreTaller` | — | not ported | App view: Phase 9 |
| `keysAsk` | — | not ported | App view: Phase 9 |
| `revealRowScrollsTheLeast` | — | not ported | App view: Phase 9 |
| `numbersAndSigns` | — | not ported | App view: Phase 9 |
| `longPressExtendsAndPartsByName` | — | not ported | App view: Phase 9 |
| `sidewaysScroll` | — | not ported | App view: Phase 9 |
| `noSidewaysScrollWrappedOrSplit` | — | not ported | App view: Phase 9 |
| `fingerAcrossMovesTheLines` | — | not ported | App view: Phase 9 |
| `fingerDragsPressNothing` | — | not ported | App view: Phase 9 |
| `wordsInTheUiFamily` | — | not ported | App view: Phase 9 |
| `tabThroughHunkButtons` | — | not ported | App view: Phase 9 |

### tst_atrament_drawingpaper.cpp

`tests/atrament/views/tst_atrament_drawingpaper.cpp` — 11 functions: 0 ported, 0 covered by, 11 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `vectorPaths` | — | not ported | App view: Phase 9 |
| `rulesAndPixelBoxes` | — | not ported | App view: Phase 9 |
| `excalidrawShapesOnAGrid` | — | not ported | App view: Phase 9 |
| `darkBackdrop` | — | not ported | App view: Phase 9 |
| `noRulesFarOut` | — | not ported | App view: Phase 9 |
| `samePictureAsTheCanvas` | — | not ported | App view: Phase 9 |
| `canvasTransparentOverTheLayer` | — | not ported | App view: Phase 9 |
| `followsTheCamera` | — | not ported | App view: Phase 9 |
| `hiddenWhileEdited` | — | not ported | App view: Phase 9 |
| `newLookPaperOnTheGround` | — | not ported | App view: Phase 9 |
| `newLookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_graph.cpp

`tests/atrament/views/tst_atrament_graph.cpp` — 12 functions: 0 ported, 0 covered by, 12 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `fittedAndDrawn` | — | not ported | App view: Phase 9 |
| `hoverAndClickOpen` | — | not ported | App view: Phase 9 |
| `fingerSelectsThenOpens` | — | not ported | App view: Phase 9 |
| `nodeDraggedAndBackgroundPanned` | — | not ported | App view: Phase 9 |
| `wheelZoomsAtThePointer` | — | not ported | App view: Phase 9 |
| `pinchZoomsAtItsCentre` | — | not ported | App view: Phase 9 |
| `commands` | — | not ported | App view: Phase 9 |
| `keys` | — | not ported | App view: Phase 9 |
| `newLookLabelsInsideTheView` | — | not ported | App view: Phase 9 |
| `newLookDotsTodayAndLit` | — | not ported | App view: Phase 9 |
| `oldLookUnchanged` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_lookmap.cpp

`tests/atrament/views/tst_atrament_lookmap.cpp` — 4 functions: 0 ported, 0 covered by, 4 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `defaultsAreTodaysDesktop` | — | not ported | App view: Phase 9 |
| `tokensFromTheMap` | — | not ported | App view: Phase 9 |
| `malformedValuesKeepTheDefaults` | — | not ported | App view: Phase 9 |
| `fieldsOfATableFromTheMap` | — | not ported | App view: Phase 9 |

### tst_atrament_mediascreen.cpp

`tests/atrament/views/tst_atrament_mediascreen.cpp` — 8 functions: 0 ported, 0 covered by, 8 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `soundIconAndPlaying` | — | not ported | App view: Phase 9 |
| `soundThatCannotPlay` | — | not ported | App view: Phase 9 |
| `clickPlaysFromTheFragment` | — | not ported | App view: Phase 9 |
| `videoPosterThenFrames` | — | not ported | App view: Phase 9 |
| `iconRaisedOverTheWords` | — | not ported | App view: Phase 9 |
| `nothingPlaysHere` | — | not ported | App view: Phase 9 |
| `anotherFileLetsTheVideoGo` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_month.cpp

`tests/atrament/views/tst_atrament_month.cpp` — 16 functions: 0 ported, 0 covered by, 16 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `gridDrawn` | — | not ported | App view: Phase 9 |
| `pillsAndMore` | — | not ported | App view: Phase 9 |
| `narrowCellsShowIcons` | — | not ported | App view: Phase 9 |
| `clicks` | — | not ported | App view: Phase 9 |
| `keys` | — | not ported | App view: Phase 9 |
| `pillsFitting` | — | not ported | App view: Phase 9 |
| `laidOutAsTheQmlGrid` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |
| `partsByName` | — | not ported | App view: Phase 9 |
| `swipeTurnsTheMonth` | — | not ported | App view: Phase 9 |
| `gridFollowsTheFinger` | — | not ported | App view: Phase 9 |
| `newLookChipsWrapWhole` | — | not ported | App view: Phase 9 |
| `newLookDiscsWeeksAndJournal` | — | not ported | App view: Phase 9 |
| `newLookNarrowCellsShowDots` | — | not ported | App view: Phase 9 |
| `newLookChipIcons` | — | not ported | App view: Phase 9 |
| `newLookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_pages.cpp

`tests/atrament/views/tst_atrament_pages.cpp` — 14 functions: 0 ported, 0 covered by, 14 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `wideRowsDrawn` | — | not ported | App view: Phase 9 |
| `narrowRowsDrawn` | — | not ported | App view: Phase 9 |
| `clicksOpenAndMenus` | — | not ported | App view: Phase 9 |
| `keysMoveAndOpen` | — | not ported | App view: Phase 9 |
| `foldersAbovePages` | — | not ported | App view: Phase 9 |
| `shownFolders` | — | not ported | App view: Phase 9 |
| `systemFoldersNamedInTheNewLook` | — | not ported | App view: Phase 9 |
| `systemFolderNamesFromTheLook` | — | not ported | App view: Phase 9 |
| `rowsFollowTheModel` | — | not ported | App view: Phase 9 |
| `newLookWideRows` | — | not ported | App view: Phase 9 |
| `newLookNarrowRows` | — | not ported | App view: Phase 9 |
| `newLookFolders` | — | not ported | App view: Phase 9 |
| `oldLookUnchanged` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_pagetree.cpp

`tests/atrament/views/tst_atrament_pagetree.cpp` — 15 functions: 0 ported, 0 covered by, 15 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `indentAsTheSidebar` | — | not ported | App view: Phase 9 |
| `rowsAsBListItems` | — | not ported | App view: Phase 9 |
| `titlesAndIcons` | — | not ported | App view: Phase 9 |
| `guidesUnderTheAncestors` | — | not ported | App view: Phase 9 |
| `emptyFolderSaysSo` | — | not ported | App view: Phase 9 |
| `currentPageSelectedAndShown` | — | not ported | App view: Phase 9 |
| `clicksAsk` | — | not ported | App view: Phase 9 |
| `keysWalkAndAsk` | — | not ported | App view: Phase 9 |
| `rowsFollowTheModel` | — | not ported | App view: Phase 9 |
| `accessibility` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |
| `longTitleOnOneLine` | — | not ported | App view: Phase 9 |
| `keysTakenOrLeft` | — | not ported | App view: Phase 9 |
| `noModelNoRows` | — | not ported | App view: Phase 9 |
| `partsByName` | — | not ported | App view: Phase 9 |

### tst_atrament_palette.cpp

`tests/atrament/views/tst_atrament_palette.cpp` — 17 functions: 0 ported, 0 covered by, 17 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rowsForAScreenReader` | — | not ported | App view: Phase 9 |
| `typingTellsTheQueryAndTheMatchesAreMarked` | — | not ported | App view: Phase 9 |
| `keysMoveTheCurrentRowAndEnterActivates` | — | not ported | App view: Phase 9 |
| `theFieldAndTheHostsQuery` | — | not ported | App view: Phase 9 |
| `theHeightToldOncePerChange` | — | not ported | App view: Phase 9 |
| `oneRowAtLeastAndFullScreenPages` | — | not ported | App view: Phase 9 |
| `aRowsWordsInPlace` | — | not ported | App view: Phase 9 |
| `theNewLooksExtrasOnlyWhereTheyBelong` | — | not ported | App view: Phase 9 |
| `pagesOfManyRows` | — | not ported | App view: Phase 9 |
| `thePointer` | — | not ported | App view: Phase 9 |
| `nothingFound` | — | not ported | App view: Phase 9 |
| `itsHeightTold` | — | not ported | App view: Phase 9 |
| `fullScreen` | — | not ported | App view: Phase 9 |
| `theNewLook` | — | not ported | App view: Phase 9 |
| `aRowWithoutItsGroupIsInTheCallers` | — | not ported | App view: Phase 9 |
| `noEnterCapOnATouchScreen` | — | not ported | App view: Phase 9 |
| `theNewLooksFooterAndCurrentIcon` | — | not ported | App view: Phase 9 |

### tst_atrament_pdfpages.cpp

`tests/atrament/views/tst_atrament_pdfpages.cpp` — 9 functions: 0 ported, 0 covered by, 9 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `geometryToView` | — | not ported | App view: Phase 9 |
| `geometryOnPage` | — | not ported | App view: Phase 9 |
| `geometrySnapped` | — | not ported | App view: Phase 9 |
| `pagesDrawnOnTheBackground` | — | not ported | App view: Phase 9 |
| `scrolledAndPreviewed` | — | not ported | App view: Phase 9 |
| `detailWhenZoomedIn` | — | not ported | App view: Phase 9 |
| `hitsAndSelection` | — | not ported | App view: Phase 9 |
| `newLookPagesUnframed` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_picture.cpp

`tests/atrament/views/tst_atrament_picture.cpp` — 15 functions: 0 ported, 0 covered by, 15 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `decodeSide` | — | not ported | App view: Phase 9 |
| `actualLayout` | — | not ported | App view: Phase 9 |
| `placeIn` | — | not ported | App view: Phase 9 |
| `matchFrame` | — | not ported | App view: Phase 9 |
| `fittedFillsItsBox` | — | not ported | App view: Phase 9 |
| `actualSizeCentredAndScrolled` | — | not ported | App view: Phase 9 |
| `mouseDragPansAndClickToggles` | — | not ported | App view: Phase 9 |
| `fingerScrollsAndTapToggles` | — | not ported | App view: Phase 9 |
| `placesFoundAndBacking` | — | not ported | App view: Phase 9 |
| `failedAndUnknownSize` | — | not ported | App view: Phase 9 |
| `anotherFileAndNoUrl` | — | not ported | App view: Phase 9 |
| `centredOnEnteringOnly` | — | not ported | App view: Phase 9 |
| `smallMouseMoveStillClicks` | — | not ported | App view: Phase 9 |
| `statusFromTheCacheToldOnce` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_search.cpp

`tests/atrament/views/tst_atrament_search.cpp` — 20 functions: 0 ported, 0 covered by, 20 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `resultsDrawn` | — | not ported | App view: Phase 9 |
| `clicksOpen` | — | not ported | App view: Phase 9 |
| `currentResult` | — | not ported | App view: Phase 9 |
| `rowsFollowTheModel` | — | not ported | App view: Phase 9 |
| `pageInfo` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |
| `kindIcons` | — | not ported | App view: Phase 9 |
| `laidOutAsTheDelegate` | — | not ported | App view: Phase 9 |
| `matchesWhereTheModelSays` | — | not ported | App view: Phase 9 |
| `hoverAndCaptionIcons` | — | not ported | App view: Phase 9 |
| `farResultRevealedAndRestyled` | — | not ported | App view: Phase 9 |
| `recentSearchesWhileIdle` | — | not ported | App view: Phase 9 |
| `recentSearchesInTheLooksInk` | — | not ported | App view: Phase 9 |
| `pressedRowShown` | — | not ported | App view: Phase 9 |
| `newLookExcerptRenderedLikeTheNote` | — | not ported | App view: Phase 9 |
| `newLookMatchesBoldOutsideChipsInTheAccent` | — | not ported | App view: Phase 9 |
| `newLookKindIconAndFolderMeta` | — | not ported | App view: Phase 9 |
| `newLookFromItsMap` | — | not ported | App view: Phase 9 |
| `oldLookUnchanged` | — | not ported | App view: Phase 9 |
| `newLookCaptionsClampAndMetaFont` | — | not ported | App view: Phase 9 |

### tst_atrament_searchfield.cpp

`tests/atrament/views/tst_atrament_searchfield.cpp` — 9 functions: 0 ported, 0 covered by, 9 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `typedTextTold` | — | not ported | App view: Phase 9 |
| `composedWordToldOnceCommitted` | — | not ported | App view: Phase 9 |
| `lookTextSetNotEchoed` | — | not ported | App view: Phase 9 |
| `keysAskTheView` | — | not ported | App view: Phase 9 |
| `keysAreNotTheFieldsToo` | — | not ported | App view: Phase 9 |
| `escapeClearsThenAsks` | — | not ported | App view: Phase 9 |
| `clearButton` | — | not ported | App view: Phase 9 |
| `newLookMeaningToggle` | — | not ported | App view: Phase 9 |
| `newLookCapsuleOldLookAsItWas` | — | not ported | App view: Phase 9 |

### tst_atrament_settings.cpp

`tests/atrament/views/tst_atrament_settings.cpp` — 53 functions: 0 ported, 0 covered by, 53 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rowsParsed` | — | not ported | App view: Phase 9 |
| `choiceValueAmongNone` | — | not ported | App view: Phase 9 |
| `unknownKindIsAHeading` | — | not ported | App view: Phase 9 |
| `drawnForScreenReaders` | — | not ported | App view: Phase 9 |
| `choiceAsksTheOptionsValue` | — | not ported | App view: Phase 9 |
| `switchRowToggles` | — | not ported | App view: Phase 9 |
| `buttonAsks` | — | not ported | App view: Phase 9 |
| `controlBesideTheTextWhenItFits` | — | not ported | App view: Phase 9 |
| `controlBelowTheTextWhenNarrow` | — | not ported | App view: Phase 9 |
| `compactKeepsFortyPercentForTheText` | — | not ported | App view: Phase 9 |
| `hairlinesBetweenRows` | — | not ported | App view: Phase 9 |
| `tabMovesBetweenTheControls` | — | not ported | App view: Phase 9 |
| `revealRowFocusesItsControl` | — | not ported | App view: Phase 9 |
| `heightTold` | — | not ported | App view: Phase 9 |
| `tabSkipsHeadingsAndOtherKeysAreNotTheGroups` | — | not ported | App view: Phase 9 |
| `partsOfTheLastFrame` | — | not ported | App view: Phase 9 |
| `noteAndHeading` | — | not ported | App view: Phase 9 |
| `ghostButtonKeepsItsWidth` | — | not ported | App view: Phase 9 |
| `choiceIcons` | — | not ported | App view: Phase 9 |
| `swatchesPerLine` | — | not ported | App view: Phase 9 |
| `swatchesRow` | — | not ported | App view: Phase 9 |
| `swatchesWrapEvenly` | — | not ported | App view: Phase 9 |
| `buttonRowWithoutTitle` | — | not ported | App view: Phase 9 |
| `swatchesSelectionAndMarks` | — | not ported | App view: Phase 9 |
| `extraIconButton` | — | not ported | App view: Phase 9 |
| `tabAsksToRevealItsRow` | — | not ported | App view: Phase 9 |
| `checksRow` | — | not ported | App view: Phase 9 |
| `aDeviceRowWithItsDangerButton` | — | not ported | App view: Phase 9 |
| `orderRow` | — | not ported | App view: Phase 9 |
| `slotsRow` | — | not ported | App view: Phase 9 |
| `optionsAsParts` | — | not ported | App view: Phase 9 |
| `fieldEditedAndTold` | — | not ported | App view: Phase 9 |
| `fieldFollowsTheHostWhileNotEdited` | — | not ported | App view: Phase 9 |
| `fieldError` | — | not ported | App view: Phase 9 |
| `clickMovesBetweenFields` | — | not ported | App view: Phase 9 |
| `extrasAfterTheControl` | — | not ported | App view: Phase 9 |
| `badgeRow` | — | not ported | App view: Phase 9 |
| `switchWithAnIcon` | — | not ported | App view: Phase 9 |
| `disabledChoiceAsksNothing` | — | not ported | App view: Phase 9 |
| `buttonVariants` | — | not ported | App view: Phase 9 |
| `extraVariants` | — | not ported | App view: Phase 9 |
| `disabledSwitchAsksNothing` | — | not ported | App view: Phase 9 |
| `disabledButtonAsksNothing` | — | not ported | App view: Phase 9 |
| `wordsRowsHaveHairlines` | — | not ported | App view: Phase 9 |
| `progressBelowTheRow` | — | not ported | App view: Phase 9 |
| `busyRowSpins` | — | not ported | App view: Phase 9 |
| `wordsRowWithExtras` | — | not ported | App view: Phase 9 |
| `dangerWords` | — | not ported | App view: Phase 9 |
| `keyCaps` | — | not ported | App view: Phase 9 |
| `multilineField` | — | not ported | App view: Phase 9 |
| `passwordField` | — | not ported | App view: Phase 9 |
| `bandAsTallAsTheTheme` | — | not ported | App view: Phase 9 |
| `tappedRowLeavesNoRingNorShade` | — | not ported | App view: Phase 9 |

### tst_atrament_statusbar.cpp

`tests/atrament/views/tst_atrament_statusbar.cpp` — 14 functions: 0 ported, 0 covered by, 14 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `itemsOnTheirSides` | — | not ported | App view: Phase 9 |
| `emptyItemsLeaveNoGap` | — | not ported | App view: Phase 9 |
| `cappedAtTheirShare` | — | not ported | App view: Phase 9 |
| `syncDot` | — | not ported | App view: Phase 9 |
| `activeItemsAsk` | — | not ported | App view: Phase 9 |
| `accessibility` | — | not ported | App view: Phase 9 |
| `paletteKeysAsCaps` | — | not ported | App view: Phase 9 |
| `keyCapsAsBKbd` | — | not ported | App view: Phase 9 |
| `lineOnTop` | — | not ported | App view: Phase 9 |
| `partsOfItemsGone` | — | not ported | App view: Phase 9 |
| `iconAtItsSize` | — | not ported | App view: Phase 9 |
| `elidedWithinItsShare` | — | not ported | App view: Phase 9 |
| `monoAndBold` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_tags.cpp

`tests/atrament/views/tst_atrament_tags.cpp` — 9 functions: 0 ported, 0 covered by, 9 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `rowsDrawn` | — | not ported | App view: Phase 9 |
| `nestedByTheirLastPart` | — | not ported | App view: Phase 9 |
| `clicksAndKeys` | — | not ported | App view: Phase 9 |
| `subtitles` | — | not ported | App view: Phase 9 |
| `rowsFollowTheModel` | — | not ported | App view: Phase 9 |
| `newLookRows` | — | not ported | App view: Phase 9 |
| `newLookSubTagsGuided` | — | not ported | App view: Phase 9 |
| `oldLookUnchanged` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_tasks.cpp

`tests/atrament/views/tst_atrament_tasks.cpp` — 26 functions: 0 ported, 0 covered by, 26 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `sectionsAndTasksDrawn` | — | not ported | App view: Phase 9 |
| `clicksAskTheView` | — | not ported | App view: Phase 9 |
| `menusAtTheirPoint` | — | not ported | App view: Phase 9 |
| `keysMoveToggleAndOpen` | — | not ported | App view: Phase 9 |
| `rowsFollowTheModel` | — | not ported | App view: Phase 9 |
| `subtasksFold` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |
| `currentTaskAtTheEnd` | — | not ported | App view: Phase 9 |
| `chipsOfEveryKind` | — | not ported | App view: Phase 9 |
| `doneTasksAndLinkMenus` | — | not ported | App view: Phase 9 |
| `keysTheListLeavesAlone` | — | not ported | App view: Phase 9 |
| `modelRowsFollowTheirModel` | — | not ported | App view: Phase 9 |
| `headersCurrentAndLook` | — | not ported | App view: Phase 9 |
| `nearestTasks` | — | not ported | App view: Phase 9 |
| `addDateChip` | — | not ported | App view: Phase 9 |
| `dependencyChips` | — | not ported | App view: Phase 9 |
| `cancelledTextStruckThrough` | — | not ported | App view: Phase 9 |
| `ctrlClickOnATagOpensItsPage` | — | not ported | App view: Phase 9 |
| `longPressOpensTheMenus` | — | not ported | App view: Phase 9 |
| `newLookChipsOnTheTextsLine` | — | not ported | App view: Phase 9 |
| `newLookWrapsWithoutCuttingAChip` | — | not ported | App view: Phase 9 |
| `newLookColoursHaveOneJobEach` | — | not ported | App view: Phase 9 |
| `newLookSwipeActions` | — | not ported | App view: Phase 9 |
| `newLookFromItsMap` | — | not ported | App view: Phase 9 |
| `newLookRowsAct` | — | not ported | App view: Phase 9 |
| `newLookIconsAndTomorrow` | — | not ported | App view: Phase 9 |

### tst_atrament_toasts.cpp

`tests/atrament/views/tst_atrament_toasts.cpp` — 13 functions: 0 ported, 0 covered by, 13 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `stackedUpFromTheBottom` | — | not ported | App view: Phase 9 |
| `oneAtTheTop` | — | not ported | App view: Phase 9 |
| `pillsAsBToast` | — | not ported | App view: Phase 9 |
| `longWordsWrapToFourLines` | — | not ported | App view: Phase 9 |
| `buttonsAsk` | — | not ported | App view: Phase 9 |
| `pressOnAPillGoesThrough` | — | not ported | App view: Phase 9 |
| `hoverTold` | — | not ported | App view: Phase 9 |
| `accessibility` | — | not ported | App view: Phase 9 |
| `kindsIconsAndColours` | — | not ported | App view: Phase 9 |
| `heightToldOnceChanged` | — | not ported | App view: Phase 9 |
| `partsOfToastsGone` | — | not ported | App view: Phase 9 |
| `pillAsWideAsItsParts` | — | not ported | App view: Phase 9 |
| `lookFromItsMap` | — | not ported | App view: Phase 9 |

### tst_atrament_week.cpp

`tests/atrament/views/tst_atrament_week.cpp` — 13 functions: 0 ported, 0 covered by, 13 not ported.

The app's views drawn by Atrament (`src/app/views/atrament/`), not the framework: they are written in Rust with the app, in Phase 9 of docs/RUST.md. Rust has no views yet, so none of these tests has a counterpart.

| C++ test | Rust counterpart | Status | Reason / note |
|---|---|---|---|
| `headsAndColumns` | — | not ported | App view: Phase 9 |
| `hoursScrolledToTheFirstEntry` | — | not ported | App view: Phase 9 |
| `timedEntriesAtTheirTime` | — | not ported | App view: Phase 9 |
| `narrowColumnsCascade` | — | not ported | App view: Phase 9 |
| `clicksAndMenus` | — | not ported | App view: Phase 9 |
| `keys` | — | not ported | App view: Phase 9 |
| `lookAndParts` | — | not ported | App view: Phase 9 |
| `laidOutAsTheQmlGrid` | — | not ported | App view: Phase 9 |
| `swipeTurnsTheWeek` | — | not ported | App view: Phase 9 |
| `headsAsTheQmlGrid` | — | not ported | App view: Phase 9 |
| `newLookEventsAtTrueLength` | — | not ported | App view: Phase 9 |
| `newLookRemindersAmberAlarmsBell` | — | not ported | App view: Phase 9 |
| `newLookHeads` | — | not ported | App view: Phase 9 |
