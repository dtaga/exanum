#!/bin/sh
# Packs a finished release build for one system into target/dist/.
# Usage: tools/package/package.sh <mac|windows|linux>
set -eu
cd "$(dirname "$0")/../.."
system=$1
rm -rf "target/dist/$system"
mkdir -p "target/dist/$system"
case $system in
mac)
    app="target/dist/mac/Gothic Arena.app/Contents"
    mkdir -p "$app/MacOS" "$app/Resources"
    cp tools/package/Info.plist "$app/"
    # Both kinds of Mac in one program, if both were built.
    lipo -create -output "$app/MacOS/gothic-arena" target/*-apple-darwin/release/qf-client
    cp -R crates/client/assets "$app/Resources/assets"
    cp LICENSE "$app/Resources/"
    # Signed by nobody in particular: Apple silicon refuses programs with no signature.
    codesign --force --sign - "target/dist/mac/Gothic Arena.app"
    ditto -c -k --keepParent "target/dist/mac/Gothic Arena.app" target/dist/gothic-arena-mac.zip
    ;;
windows | linux)
    folder="target/dist/$system/gothic-arena"
    mkdir -p "$folder"
    end=""
    [ "$system" = windows ] && end=".exe"
    cp "target/release/qf-client$end" "$folder/gothic-arena$end"
    cp "target/release/qf-server$end" "$folder/gothic-arena-server$end"
    cp -R crates/client/assets "$folder/assets"
    cp LICENSE README.md "$folder/"
    if [ "$system" = windows ]; then
        (cd target/dist/windows && 7z a -bso0 ../gothic-arena-windows.zip gothic-arena)
    else
        tar -C target/dist/linux -czf target/dist/gothic-arena-linux.tar.gz gothic-arena
    fi
    ;;
esac
ls -l target/dist
