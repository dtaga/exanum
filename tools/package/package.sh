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
    app="target/dist/mac/Exanum.app/Contents"
    mkdir -p "$app/MacOS" "$app/Resources"
    cp tools/package/Info.plist "$app/"
    # Both kinds of Mac in one program, if both were built.
    lipo -create -output "$app/MacOS/exanum" target/*-apple-darwin/release/qf-client
    cp -R crates/client/assets "$app/Resources/assets"
    cp LICENSE "$app/Resources/"
    # Signed by nobody in particular: Apple silicon refuses programs with no signature.
    codesign --force --sign - "target/dist/mac/Exanum.app"
    ditto -c -k --keepParent "target/dist/mac/Exanum.app" target/dist/exanum-mac.zip
    ;;
windows | linux)
    folder="target/dist/$system/exanum"
    mkdir -p "$folder"
    end=""
    [ "$system" = windows ] && end=".exe"
    cp "target/release/qf-client$end" "$folder/exanum$end"
    cp "target/release/qf-server$end" "$folder/exanum-server$end"
    cp -R crates/client/assets "$folder/assets"
    cp LICENSE README.md "$folder/"
    if [ "$system" = windows ]; then
        (cd target/dist/windows && 7z a -bso0 ../exanum-windows.zip exanum)
    else
        tar -C target/dist/linux -czf target/dist/exanum-linux.tar.gz exanum
    fi
    ;;
esac
ls -l target/dist
