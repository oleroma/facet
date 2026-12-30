# Finds the programs that build Facet, for the hooks in .agents/hooks. To be sourced.
# rustup reads the version it needs from rust-toolchain.toml, and gets it by itself.
command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "Rust is missing: install rustup from https://rustup.rs, with Microsoft's C++ build tools." >&2; exit 1; }
