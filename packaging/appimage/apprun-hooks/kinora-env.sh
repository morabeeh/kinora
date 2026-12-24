# Sourced by the AppRun script that linuxdeploy generates, just before Kinora starts
# (it runs every `apprun-hooks/*.sh` with $APPDIR set to the mounted bundle).
#
# Points libheif at the bundled HEVC decoder plugin. Every variable changed here is saved
# first, so Kinora can give the programs it starts ("Open with", "Show in folder", wallpaper
# tools) the environment the desktop gave it: KINORA_APPIMAGE_SAVED lists the names,
# KINORA_ORIG_<NAME> holds an original value (absent when it was unset). The Rust side is
# crates/kinora_platform/src/open_with/child_env.rs; keep the two in step.
kinora_save() {
  # Started again from inside the AppImage (e.g. a restart): keep the first originals.
  case " ${KINORA_APPIMAGE_SAVED:-} " in *" $1 "*) return 0 ;; esac
  if eval "[ -n \"\${$1+set}\" ]"; then
    eval "export KINORA_ORIG_$1=\"\${$1}\""
  fi
  export KINORA_APPIMAGE_SAVED="${KINORA_APPIMAGE_SAVED:+$KINORA_APPIMAGE_SAVED }$1"
}
kinora_save LIBHEIF_PLUGIN_PATH
export LIBHEIF_PLUGIN_PATH="$APPDIR/usr/lib/libheif/plugins"
unset -f kinora_save
