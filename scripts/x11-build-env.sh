export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/headless-build}"
lib_dir=/usr/lib/x86_64-linux-gnu
if [ ! -e "$lib_dir/libxkbcommon-x11.so" ] && [ -e "$lib_dir/libxkbcommon-x11.so.0" ]; then
  mkdir -p "$root/target/headless/xkb"
  ln -sf "$lib_dir/libxkbcommon-x11.so.0" "$root/target/headless/xkb/libxkbcommon-x11.so"
  export RUSTFLAGS="${RUSTFLAGS:-} -L $root/target/headless/xkb"
fi
