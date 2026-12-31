#!/usr/bin/env bash
# Headless codec checks adapted from wakewon's clintcan/macrdp#379.
# See docs/video.md for prerequisites and platform coverage.
set -euo pipefail
cd "$(dirname "$0")/.."
fixtures=$(mktemp -d)
trap 'rm -rf "$fixtures"' EXIT

if pkg-config --exists freerdp3; then
    major=3
elif pkg-config --exists freerdp2; then
    major=2
else
    echo "Install FreeRDP development headers and pkg-config" >&2
    exit 1
fi
echo "FreeRDP $(pkg-config --modversion "freerdp$major")"
tests=(progressive::tests::synthetic_ui_payload_sizes
       progressive::tests::synthetic_scroll_and_sparse_updates)
pkg_flags=$(pkg-config --cflags --libs "freerdp$major")
read -r -a flags <<< "$pkg_flags"
# The server's ClearCodec batch builder lives in the macOS video module.
if [[ $(uname -s) == Darwin && $major == 3 ]]; then
    flags+=(-DCHECK_CLEAR)
    tests+=(h264::progressive_output::body::tests::sparse_overlay_round_trips_the_entire_screen_across_sequence_wrap)
else
    echo "Skipping ClearCodec overlays (requires macOS and FreeRDP 3)"
fi
cc -std=gnu11 -Wall -Wextra -DFREERDP_MAJOR="$major" scripts/test-progressive-freerdp.c \
    -o "$fixtures/decode" "${flags[@]}"

MACRDP_PROGRESSIVE_FIXTURES="$fixtures" cargo test --locked --bin macrdp \
    -- --exact --nocapture "${tests[@]}"
(cd "$fixtures" && ./decode)
