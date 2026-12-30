#!/usr/bin/env bash
# Packs a built Facet.exe into its installer. On Windows it fetches the program that makes installers once, into build/tools.
# Usage: installer.sh <Facet.exe> <version> <installer to make>
set -euo pipefail
app="$(realpath "$1")" version="$2"
mkdir -p "$(dirname "$3")"
out="$(realpath -m "$3")"
cd "$(dirname "$0")"

NSIS=3.11.0
SUM=b0297bb539facd4d68665cfe58ddaf064881db98f71b841ec321cbcc8e132aa7

# Prints the path of the program that makes installers, fetched on the first call.
fetched() {
  local tools part
  tools="$(realpath -m ../build/tools)/nsis-$NSIS"
  if [ ! -d "$tools" ]; then
    part="$tools.part"
    mkdir -p "$part"
    curl -sSfL --retry 3 -o "$part.zip" "https://api.nuget.org/v3-flatcontainer/nsis-tool/$NSIS/nsis-tool.$NSIS.nupkg"
    echo "$SUM  $part.zip" | sha256sum --check --quiet
    # Windows' own tar reads zips. Git Bash has no unzip, and its own tar doesn't know them.
    "$(cygpath -u "$SYSTEMROOT")/System32/tar.exe" -xf "$(cygpath -w "$part.zip")" -C "$(cygpath -w "$part")"
    mv "$part" "$tools"
  fi
  echo "$tools/tools/Bin/makensis.exe"
}

# On Linux it has to be installed. Windows' own programs want Windows' paths.
makensis=makensis
if command -v cygpath >/dev/null; then
  makensis="$(fetched)"
  app="$(cygpath -w "$app")" out="$(cygpath -w "$out")"
fi
"$makensis" -V2 "-DVERSION=$version" "-DAPP=$app" "-DOUT=$out" facet.nsi
