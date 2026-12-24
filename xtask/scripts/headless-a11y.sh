#!/usr/bin/env bash
# Accessibility check of the real app under Xvfb (Linux): dumps the AT-SPI tree that a
# screen reader (Orca) would see for every main screen, checks that every interactive
# control has a non-empty accessible name, and records the keyboard focus order (Tab).
#
# Usage: headless-a11y.sh <kinora binary (release)> <media folder> <output dir> [extra kinora args…]
# The media folder should hold photos (one named beach*), one broken file sorted just
# before a video, and the video last (same folder as headless-ui-shots.sh). The files are
# copied into a sandbox first: the Delete check never touches the originals.
#
# Needs: Xvfb, xdotool, dbus-run-session, at-spi2-core (at-spi-bus-launcher,
# at-spi2-registryd) and the pyatspi bindings (python3-pyatspi; set KINORA_A11Y_PYTHON when
# `python3` lacks them, e.g. python3.12). Runs itself inside a private session D-Bus, starts
# the AT-SPI bus there and switches `org.a11y.Status.IsEnabled` on before Kinora starts:
# AccessKit (Slint's accessibility layer) only publishes its tree once an assistive
# technology is "enabled".
#
# Output: <out>/tree-<screen>.txt (role, name, description, states, value per node),
# <out>/focus-order.txt, <out>/summary.txt. Prints PASS/FAIL per check; exits non-zero
# when an interactive control that is shown has no name, or the app crashes.
set -euo pipefail
if [ -z "${KINORA_A11Y_INNER:-}" ]; then
  export KINORA_A11Y_INNER=1
  exec dbus-run-session -- "$0" "$@"
fi
BIN=$(realpath "$1"); MEDIA=$(realpath "$2"); OUT=$(realpath -m "$3"); shift 3
PY=${KINORA_A11Y_PYTHON:-python3}
rm -rf "$OUT"; mkdir -p "$OUT/photos" "$OUT/config" "$OUT/data"
cp "$MEDIA"/* "$OUT/photos/"
export XDG_DATA_HOME="$OUT/data"   # Delete → Trash goes to the sandbox
export KINORA_CONFIG_DIR="$OUT/config"
printf 'theme = "dark"\n' > "$OUT/config/settings.toml"

DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-97}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp 2>/dev/null &
XVFB=$!
export DISPLAY=$DISPLAY_NUM
unset NO_AT_BRIDGE
/usr/libexec/at-spi-bus-launcher --launch-immediately 2>/dev/null &
BUS=$!
trap 'kill $XVFB $BUS 2>/dev/null || true' EXIT
sleep 2
for prop in IsEnabled ScreenReaderEnabled; do
  dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus \
    org.freedesktop.DBus.Properties.Set string:org.a11y.Status "string:$prop" variant:boolean:true > /dev/null
done

# The AT-SPI helper: `tree <file>` dumps the app's tree and lists unnamed interactive
# nodes; `focus` prints the focused node.
HELPER="$OUT/atspi_helper.py"
cat > "$HELPER" <<'EOF'
import sys, pyatspi
INTERACTIVE = {"push button", "toggle button", "check box", "radio button", "slider",
               "page tab", "list item", "entry", "text", "menu item", "combo box",
               "spin button", "switch"}
WANTED = [pyatspi.STATE_FOCUSABLE, pyatspi.STATE_FOCUSED, pyatspi.STATE_CHECKABLE,
          pyatspi.STATE_CHECKED, pyatspi.STATE_SELECTED, pyatspi.STATE_EXPANDABLE,
          pyatspi.STATE_EXPANDED, pyatspi.STATE_SENSITIVE, pyatspi.STATE_SHOWING]

def app():
    desk = pyatspi.Registry.getDesktop(0)
    for i in range(desk.childCount):
        a = desk.getChildAtIndex(i)
        if a is not None and "kinora" in (a.name or "").lower():
            return a
    return None

def info(acc):
    role = acc.getRoleName()
    states = acc.getState()
    st = ",".join(pyatspi.stateToString(s) for s in WANTED if states.contains(s))
    val = ""
    try:
        v = acc.queryValue()
        val = f" value={v.currentValue:g} [{v.minimumValue:g}..{v.maximumValue:g}]"
    except Exception:
        pass
    return role, acc.name or "", acc.description or "", st, val, states

def walk(acc, depth, lines, unnamed):
    role, name, desc, st, val, states = info(acc)
    lines.append(f"{'  ' * depth}[{role}] {name!r} desc={desc!r} {{{st}}}{val}")
    # An interactive control needs a name; a text field may take it from its label.
    focusable = states.contains(pyatspi.STATE_FOCUSABLE) or role in INTERACTIVE - {"text"}
    if focusable and role not in ("frame", "application", "text") and name.strip() == "":
        shown = states.contains(pyatspi.STATE_SHOWING)
        unnamed.append(("SHOWN" if shown else "hidden", f"[{role}] at depth {depth}"))
    for i in range(acc.childCount):
        c = acc.getChildAtIndex(i)
        if c is not None:
            walk(c, depth + 1, lines, unnamed)

def find_focused(acc):
    if acc.getState().contains(pyatspi.STATE_FOCUSED) and acc.getRoleName() != "frame":
        return acc
    for i in range(acc.childCount):
        c = acc.getChildAtIndex(i)
        if c is not None:
            f = find_focused(c)
            if f is not None:
                return f
    return None

a = app()
if a is None:
    print("NO-APP")
    sys.exit(2)
if sys.argv[1] == "tree":
    lines, unnamed = [], []
    walk(a, 0, lines, unnamed)
    with open(sys.argv[2], "w") as f:
        f.write("\n".join(lines) + "\n")
    n = sum(1 for l in lines if "{" in l and "focusable" in l.split("{")[-1])
    print(f"nodes={len(lines)} focusable={n}")
    for shown, what in unnamed:
        print(f"UNNAMED {shown} {what}")
elif sys.argv[1] == "focus":
    f = find_focused(a)
    if f is None:
        print("(nothing focused below the window)")
    else:
        role, name, desc, st, val, _ = info(f)
        print(f"[{role}] {name!r} desc={desc!r}{val}")
EOF

FAILS=0
SUMMARY="$OUT/summary.txt"; : > "$SUMMARY"
say() { echo "$*" | tee -a "$SUMMARY"; }
helper() { "$PY" "$HELPER" "$@" 2>/dev/null; }
dump() {
  local res; res=$(helper tree "$OUT/tree-$1.txt") || { say "FAIL $1: app not on the AT-SPI bus ($res)"; FAILS=$((FAILS + 1)); return; }
  if echo "$res" | grep -q '^UNNAMED SHOWN'; then
    say "FAIL $1: $(echo "$res" | head -1); unnamed shown controls:"; echo "$res" | grep '^UNNAMED SHOWN' | tee -a "$SUMMARY"
    FAILS=$((FAILS + 1))
  else
    say "PASS $1: $(echo "$res" | head -1), every shown interactive control has a name"
  fi
  echo "$res" | grep '^UNNAMED hidden' >> "$SUMMARY" || true
}
start() {
  "$BIN" --new-window "$@" > "$OUT/kinora-$RUN.log" 2>&1 &
  APP=$!
  sleep 4
  WIN=$(xdotool search --sync --name Kinora | head -1)
  xdotool windowsize "$WIN" 1366 740 || true
  xdotool windowmove "$WIN" 0 0 || true
  sleep 1
  xdotool windowfocus --sync "$WIN" 2>/dev/null || true
  sleep 1
}
alive() { kill -0 $APP 2>/dev/null || { say "FAIL kinora exited early ($RUN)"; cat "$OUT/kinora-$RUN.log"; exit 1; }; }
quit() { xdotool key ctrl+q; sleep 1; kill $APP 2>/dev/null || true; wait $APP 2>/dev/null || true; }
tab_order() {  # <name> <count>: Tab <count> times, one focused node per line
  local f="$OUT/focus-order.txt"
  echo "== $1" >> "$f"
  for i in $(seq 1 "$2"); do
    xdotool key Tab; sleep 0.35
    echo "$i $(helper focus)" >> "$f"
  done
  alive
}

# 1. Empty start screen.
RUN=empty; start "$@"
dump empty
tab_order empty 4
quit

FIRST=$(find "$OUT/photos" -maxdepth 1 -type f -name 'beach*' | head -1)
[ -n "$FIRST" ] || FIRST=$(find "$OUT/photos" -maxdepth 1 -type f | sort | head -1)
RUN=viewer; start "$@" "$FIRST"
xdotool mousemove 683 300; sleep 0.6
dump viewer
tab_order viewer 24
xdotool key Escape; sleep 0.3
xdotool key f; sleep 2.5; dump filmstrip; alive
xdotool key i; sleep 1.5; dump info; alive
xdotool key i f; sleep 1
xdotool mousemove 1300 24 click 1; sleep 0.8; dump more-menu; alive
xdotool key Escape; sleep 0.3
xdotool key question; sleep 0.8; dump shortcuts; alive
xdotool key Escape; sleep 0.3
xdotool key ctrl+comma; sleep 0.8; dump settings-0; alive
tab_order settings 14
for i in 1 2 3 4; do
  xdotool mousemove 110 $((48 + 12 + 40 * i + 18)) click 1; sleep 0.6
  dump "settings-$i"; alive
done
xdotool key Escape; sleep 0.5
# Delete → confirmation dialog (or straight to the sandbox Trash with an Undo toast).
xdotool mousemove 683 300; xdotool key Delete; sleep 1; dump delete; alive
tab_order dialog 4
xdotool key Escape; sleep 0.5
xdotool key ctrl+z; sleep 1
# Edit mode (Crop, then Adjust).
xdotool key e; sleep 3; dump edit-crop; alive
tab_order edit 20
xdotool key Escape; sleep 1
xdotool key Escape; sleep 1
# Broken file, then the video with its transport bar.
xdotool key End; sleep 0.5; xdotool key Left; sleep 1.5; dump error; alive
xdotool key End; sleep 3; xdotool mousemove 683 600; sleep 0.6; dump video; alive
tab_order video 24
quit

COUNT=$(find "$OUT" -name 'tree-*.txt' | wc -l)
say "Trees: $COUNT screens in $OUT; focus order in $OUT/focus-order.txt"
if [ "$FAILS" -gt 0 ]; then say "$FAILS check(s) failed"; exit 1; fi
say "All accessibility checks passed"
