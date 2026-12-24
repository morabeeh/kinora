#!/usr/bin/env bash
# Runs fuzz targets one after another (or a given subset), each for SECONDS.
#   fuzz/run.sh 60                 # every target, 60 s each (what CI does)
#   fuzz/run.sh 600 decode exif    # just these two, 10 min each
# Needs: rustup nightly + cargo-fuzz (fuzz/README.md). Exits non-zero on the first crash;
# the input is then in fuzz/artifacts/<target>/.
set -euo pipefail
cd "$(dirname "$0")/.."
seconds="${1:-60}"
shift || true
targets=("$@")
if [ ${#targets[@]} -eq 0 ]; then
  mapfile -t targets < <(cargo +nightly fuzz list)
fi
# Known upstream leak (rav1d); everything else is still leak-checked.
export LSAN_OPTIONS="suppressions=$PWD/fuzz/lsan.supp:print_suppressions=0"
for t in "${targets[@]}"; do
  echo "=== $t (${seconds}s)"
  # -rss_limit_mb: decode targets cap images at 64 MB (kinora_fuzz::MAX_BYTES), so
  # 2 GB of RSS (libFuzzer's default) only trips on a real runaway allocation.
  cargo +nightly fuzz run "$t" -- -max_total_time="$seconds" -timeout=10 \
    -rss_limit_mb=2048 -print_final_stats=1
done
