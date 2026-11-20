#!/bin/sh
# Build and install tracex-linux for the current user (~/.local), or remove it with --uninstall.
set -e
cd "$(dirname "$0")"
BIN="$HOME/.local/bin/tracex-linux"
DESK="$HOME/.local/share/applications/tracex-linux.desktop"
ICON="$HOME/.local/share/icons/hicolor/256x256/apps/tracex-linux.png"

if [ "$1" = "--uninstall" ]; then
    rm -f "$BIN" "$DESK" "$ICON"
    echo "removed tracex-linux"
    exit 0
fi

cargo build --release
install -Dm755 target/release/tracex-linux "$BIN"
install -Dm644 assets/tracex-linux.png "$ICON"
mkdir -p "$(dirname "$DESK")"
cat > "$DESK" <<EOF
[Desktop Entry]
Type=Application
Name=TraceX for Linux
Comment=View ThreadX TraceX trace files
Exec=$BIN %f
Icon=tracex-linux
Terminal=false
Categories=Development;Debugger;
MimeType=application/x-tracex-trace;
StartupWMClass=tracex-linux
EOF
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" || true
echo "installed $BIN"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "note: add ~/.local/bin to PATH (fish: fish_add_path ~/.local/bin)";; esac
