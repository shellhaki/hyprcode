#!/bin/sh
# Install or update HyprCode:
#   curl -fsSL https://raw.githubusercontent.com/shellhaki/hyprcode/main/install.sh | sh
#
# It downloads the newest release from GitHub, checks it against the published
# SHA-256 sums and puts it in place. It never uses sudo and never touches your chats.
#
# HYPRCODE_VERSION=v0.1.0   install that version instead of the newest
# HYPRCODE_DIR=/some/folder install into that folder
# HYPRCODE_BASE_URL=...     take the files from another address
set -eu

repo="https://github.com/shellhaki/hyprcode"

fail() {
  echo "HyprCode: $1" >&2
  exit 1
}

# Everything runs from main, so a download that stops halfway runs nothing.
main() {
  case "$(uname -s) $(uname -m)" in
    "Darwin arm64") name=HyprCode-macOS-arm64 ;;
    "Darwin x86_64")
      # A terminal running under Rosetta also says x86_64.
      if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ]; then
        name=HyprCode-macOS-arm64
      else
        fail "there is no build for Intel Macs yet. You can build it yourself: $repo#build-it-yourself"
      fi ;;
    "Linux x86_64") name=HyprCode-Linux-x64 ;;
    *) fail "there is no build for this system yet. You can build it yourself: $repo#build-it-yourself" ;;
  esac

  if [ -n "${HYPRCODE_BASE_URL:-}" ]; then
    base=$HYPRCODE_BASE_URL
  elif [ -n "${HYPRCODE_VERSION:-}" ]; then
    base=$repo/releases/download/$HYPRCODE_VERSION
  else
    base=$repo/releases/latest/download
  fi

  work=$(mktemp -d)
  staged=
  trap 'rm -rf "$work" ${staged:+"$staged"}' EXIT
  trap 'exit 1' HUP INT TERM

  echo "Downloading HyprCode..."
  curl -fL --retry 3 --progress-bar -o "$work/$name.tar.gz" "$base/$name.tar.gz" ||
    fail "the download failed. Check your connection and try again."
  curl -fsSL --retry 3 -o "$work/SHA256SUMS" "$base/SHA256SUMS" ||
    fail "the checksum file could not be downloaded. Nothing was installed."

  want=$(awk -v file="$name.tar.gz" '$2 == file { print $1 }' "$work/SHA256SUMS")
  if command -v sha256sum >/dev/null 2>&1; then
    got=$(sha256sum "$work/$name.tar.gz" | cut -d ' ' -f 1)
  else
    got=$(shasum -a 256 "$work/$name.tar.gz" | cut -d ' ' -f 1)
  fi
  if [ -z "$want" ] || [ "$want" != "$got" ]; then
    fail "the download does not match its published checksum. Nothing was installed."
  fi
  tar -xzf "$work/$name.tar.gz" -C "$work"

  if [ "$name" = HyprCode-macOS-arm64 ]; then
    install_mac
  else
    install_linux
  fi
}

install_mac() {
  dir=${HYPRCODE_DIR:-/Applications}
  if [ -z "${HYPRCODE_DIR:-}" ] && [ ! -w "$dir" ]; then
    dir=$HOME/Applications
  fi
  mkdir -p "$dir"
  app=$dir/HyprCode.app
  if pgrep -f "^$app/Contents/MacOS/" >/dev/null 2>&1; then
    fail "HyprCode is open. Quit it, then run this command again."
  fi
  codesign --verify --deep --strict "$work/$name/HyprCode.app" ||
    fail "the app is damaged. Nothing was installed."

  # Copy next to the old app first, so a full disk cannot leave you without one.
  staged=$dir/.HyprCode.$$
  mkdir "$staged"
  cp -R "$work/$name/HyprCode.app" "$staged/new.app"
  if [ -e "$app" ]; then
    mv "$app" "$staged/old.app"
  fi
  if ! mv "$staged/new.app" "$app"; then
    if [ -e "$staged/old.app" ]; then
      mv "$staged/old.app" "$app"
    fi
    fail "the app could not be put in $dir."
  fi

  echo "HyprCode is in $dir. Open it from there, or run:"
  echo "  open \"$app\""
}

install_linux() {
  dir=${HYPRCODE_DIR:-$HOME/.local/bin}
  mkdir -p "$dir"
  cp "$work/$name/hyprcode" "$dir/.hyprcode.$$"
  chmod 755 "$dir/.hyprcode.$$"
  mv "$dir/.hyprcode.$$" "$dir/hyprcode"

  echo "HyprCode is in $dir. The Linux build is untested, so please report what breaks: $repo/issues"
  case ":$PATH:" in
    *":$dir:"*) echo "Start it with: hyprcode" ;;
    *) echo "Start it with: $dir/hyprcode" ;;
  esac
}

main
