start_atspi_bus() {
  local dir="$1"
  dbus-daemon --session --nofork --print-address=1 >"$dir/bus" 2>"$dir/bus.log" &
  pids+=("$!")
  for _ in $(seq 1 50); do
    [ -s "$dir/bus" ] && break
    sleep 0.2
  done
  DBUS_SESSION_BUS_ADDRESS="$(head -n 1 "$dir/bus")"
  export DBUS_SESSION_BUS_ADDRESS

  /usr/libexec/at-spi-bus-launcher --launch-immediately >"$dir/atspi.log" 2>&1 &
  pids+=("$!")
  sleep 1
  /usr/libexec/at-spi2-registryd >>"$dir/atspi.log" 2>&1 &
  pids+=("$!")
  sleep 1
  timeout 20 gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
    --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' >/dev/null || exit 1
}
