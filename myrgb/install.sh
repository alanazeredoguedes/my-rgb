#!/usr/bin/env bash
# Instala o MyRGB para o usuario atual (sem sudo).
#   ./install.sh            compila, instala e (re)inicia o servico
#   ./install.sh --remove   remove tudo (mantem ~/.config/myrgb/state.json)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
BIN="$HOME/.local/bin/myrgb"
SHARE="$HOME/.local/share/myrgb"
MENU="$HOME/.local/share/applications/myrgb.desktop"
UNIT="$HOME/.config/systemd/user/myrgb.service"
OLD_AUTOSTART="$HOME/.config/autostart/myrgb-apply.desktop" # versao antiga (sem servico)
APPIMAGE_SRC="$ROOT/../openrgb/OpenRGB_1.1_x86_64.AppImage"

if [[ "${1:-}" == "--remove" ]]; then
    systemctl --user disable --now myrgb.service 2>/dev/null || true
    rm -f "$BIN" "$MENU" "$UNIT" "$OLD_AUTOSTART"
    rm -rf "$SHARE"
    systemctl --user daemon-reload
    echo "MyRGB removido."
    exit 0
fi

echo "Compilando..."
(cd "$ROOT/src-tauri" && "$HOME/.cargo/bin/cargo" build --release 2>&1 | tail -1)

systemctl --user stop myrgb.service 2>/dev/null || true

mkdir -p "$(dirname "$BIN")" "$SHARE" "$(dirname "$MENU")" "$(dirname "$UNIT")"
install -m 755 "$ROOT/src-tauri/target/release/myrgb" "$BIN"
install -m 755 "$APPIMAGE_SRC" "$SHARE/OpenRGB.AppImage"
install -m 644 "$ROOT/src-tauri/icons/icon.png" "$SHARE/icon.png"
rm -f "$OLD_AUTOSTART"

cat > "$MENU" <<EOF
[Desktop Entry]
Type=Application
Name=MyRGB
Comment=Controle de RGB do PC (RAM, gabinete e placa de video)
Exec=$BIN
Icon=$SHARE/icon.png
Terminal=false
Categories=Utility;
Keywords=rgb;led;openrgb;cor;efeito;
EOF

# Servico: sobe com a sessao grafica (precisa do DISPLAY e do acesso ao USB/I2C
# que o udev da ao usuario logado) e para no logout, levando o OpenRGB junto.
cat > "$UNIT" <<EOF
[Unit]
Description=MyRGB - RGB do PC (OpenRGB + efeitos sincronizados)
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=$BIN --daemon
Restart=on-failure
RestartSec=3

[Install]
WantedBy=graphical-session.target
EOF

systemctl --user daemon-reload
systemctl --user enable --now myrgb.service
update-desktop-database "$(dirname "$MENU")" 2>/dev/null || true

echo "MyRGB instalado:"
echo "  app:      $BIN"
echo "  menu:     $MENU"
echo "  servico:  $UNIT ($(systemctl --user is-active myrgb.service))"
