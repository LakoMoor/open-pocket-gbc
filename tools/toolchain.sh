# Sourced by the build and programming scripts from the repository root.
if [ -z "${TOOLS:-}" ]; then
    for toolchain_dir in "$PWD/build/toolchain/oss-cad-suite" "$HOME/oss-cad-suite" /opt/oss-cad-suite /e/tools/oss-cad-suite; do
        if [ -d "$toolchain_dir/bin" ]; then
            TOOLS=$toolchain_dir
            break
        fi
    done
fi
if [ -n "${TOOLS:-}" ]; then export PATH="$TOOLS/bin:$TOOLS/lib:$PATH"; fi

if [ -n "${RVGCC:-}" ]; then
    export PATH="$RVGCC/bin:$PATH"
elif ! command -v riscv-none-elf-gcc >/dev/null; then
    for toolchain_dir in "$PWD"/build/toolchain/xpack-riscv-none-elf-gcc-* /e/tools/rvgcc/xpack-riscv-none-elf-gcc-*; do
        if [ -d "$toolchain_dir/bin" ]; then
            export PATH="$toolchain_dir/bin:$PATH"
            break
        fi
    done
fi
unset toolchain_dir

require_tool() {
    if ! command -v "$1" >/dev/null; then
        printf '%s is required. Install it or configure the toolchain path in docs/build.md.\n' "$1" >&2
        exit 1
    fi
}
