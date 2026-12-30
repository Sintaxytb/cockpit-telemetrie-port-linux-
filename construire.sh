#!/usr/bin/env bash
# Construit STARPIT télémétrie sur ton PC Linux.
# N'installe rien : s'il manque un outil, le script donne la commande à lancer pour ta distribution.
set -euo pipefail
cd "$(dirname "$0")"

manque=()
for cmd in cc cargo npm protoc pkg-config; do
  command -v "$cmd" >/dev/null || manque+=("$cmd")
done
if command -v pkg-config >/dev/null; then
  for lib in webkit2gtk-4.1 openssl; do
    pkg-config --exists "$lib" || manque+=("$lib")
  done
fi
if [ ${#manque[@]} -gt 0 ]; then
  echo "Il manque : ${manque[*]}"
  echo "À installer :"
  if command -v apt-get >/dev/null; then
    echo "  sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libssl-dev protobuf-compiler nodejs npm"
  elif command -v dnf >/dev/null; then
    echo "  sudo dnf install gcc pkgconf-pkg-config webkit2gtk4.1-devel openssl-devel protobuf-compiler protobuf-devel nodejs npm"
  elif command -v pacman >/dev/null; then
    echo "  sudo pacman -S --needed base-devel webkit2gtk-4.1 openssl protobuf nodejs npm"
  else
    echo "  un compilateur C, pkg-config, WebKitGTK 4.1 et OpenSSL (avec leurs fichiers de développement), protoc, Node.js 22 et npm"
  fi
  echo "  Rust récent : https://rustup.rs"
  exit 1
fi

echo "=== Interface (npm) ==="
(cd app && npm ci && npm run build)

echo "=== Programme (Rust) : quelques minutes la première fois ==="
(cd app/src-tauri && cargo build --release)

version=$(node -p 'require("./app/src-tauri/tauri.conf.json").version')
dest="STARPIT-telemetrie-v$version-linux-$(uname -m)"
# À côté puis renommé : remplace le fichier même si l'app est ouverte.
cp "${CARGO_TARGET_DIR:-app/src-tauri/target}/release/cockpit-telemetrie" "$dest.nouveau"
mv -f "$dest.nouveau" "$dest"
echo "L'app est prête : $PWD/$dest"
