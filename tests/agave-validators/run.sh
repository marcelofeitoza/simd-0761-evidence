#!/bin/sh
exec cargo +1.98.1 run --release --locked --manifest-path "$(dirname "$0")/Cargo.toml" --target-dir "${VT_WORK:?set VT_WORK to a folder with 25 GB free}/target-client" -- "$@"
