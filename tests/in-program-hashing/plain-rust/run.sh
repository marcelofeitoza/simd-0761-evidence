#!/bin/sh
exec cargo +1.98.1 run --release --manifest-path "$(dirname "$0")/Cargo.toml" -p xtask -- "$@"
