#!/usr/bin/env bash
# Builds a tiny synthetic Debian package shaped like the upstream Tauri .deb so the
# Arch package contract (render, makepkg, namcap, verify, startup smoke) runs with no download.
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "Usage: $0 <version> <output-directory>" >&2
  exit 2
fi
version="$1"
out="$2"
[[ "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Version must be X.Y.Z: ${version}" >&2; exit 1; }

export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1700000000}"
work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
root="${work}/root"
mkdir -p "${root}/DEBIAN" "${root}/usr/bin" "${root}/usr/share/applications" "${out}"

# Stays alive past the workflow's 15s startup smoke timeout, like a GUI app would.
cat > "${work}/app.c" <<'C'
#include <unistd.h>
int main(void) { for (;;) sleep(60); }
C
cc -O2 -o "${root}/usr/bin/app" "${work}/app.c"
chmod 755 "${root}/usr/bin/app"

printf '[Desktop Entry]\nType=Application\nName=Telegram Drive\nExec=app\nIcon=app\n' \
  > "${root}/usr/share/applications/Telegram Drive.desktop"

for size in 32x32 128x128; do
  mkdir -p "${root}/usr/share/icons/hicolor/${size}/apps"
  python3 - "${size%%x*}" "${root}/usr/share/icons/hicolor/${size}/apps/app.png" <<'PY'
import struct, sys, zlib
n, path = int(sys.argv[1]), sys.argv[2]
def chunk(t, d):
    c = struct.pack('>I', len(d)) + t + d
    return c + struct.pack('>I', zlib.crc32(t + d))
raw = b''.join(b'\0' + b'\x22\xaa\xee\xff' * n for _ in range(n))
open(path, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', n, n, 8, 6, 0, 0, 0))
                       + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))
PY
done

cat > "${root}/DEBIAN/control" <<CTL
Package: telegram-drive
Version: ${version}
Architecture: amd64
Maintainer: Synthetic Fixture <fixture@example.invalid>
Description: Synthetic packaging fixture
CTL

find "${root}" -exec touch -h -d "@${SOURCE_DATE_EPOCH}" {} +
dpkg-deb --root-owner-group -Zxz --build "${root}" "${out}/Telegram.Drive_${version}_amd64.deb"
