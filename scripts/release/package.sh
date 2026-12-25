#!/bin/bash
# Puts a finished build into the files of a release.
#
#   scripts/release/package.sh windows-x64|linux-x64    after cargo build --release
#
# The result is in dist/: an archive for people, the program alone for the updater, and on Windows an
# installer, which needs Inno Setup 6.
set -euo pipefail
cd "$(dirname "$0")/../.."
platform=${1:?windows-x64 or linux-x64}
version=$(sed -n '/^\[package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml)
name=stretchedx-$version-$platform

rm -rf dist
mkdir -p "dist/$name"
cp LICENSE THIRD-PARTY-LICENCES.md README.md "dist/$name/"
case $platform in
windows-x64)
    cp target/release/stretchedx.exe "dist/$name/"
    cp target/release/stretchedx.exe "dist/$name.update"
    (cd dist && 7z a -bso0 "$name.zip" "$name")
    # Git Bash would take the option for a path.
    MSYS2_ARG_CONV_EXCL='*' "${ISCC:-/c/Program Files (x86)/Inno Setup 6/ISCC.exe}" \
        /Qp "/DVersion=$version" 'scripts\release\installer.iss'
    ;;
linux-x64)
    install -m 755 target/release/stretchedx "dist/$name/"
    cp target/release/stretchedx "dist/$name.update"
    tar -C dist --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
    ;;
*)
    echo "unknown platform: $platform" >&2
    exit 1
    ;;
esac
rm -r "dist/${name:?}"
ls -l dist
