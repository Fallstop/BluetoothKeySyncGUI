#!/usr/bin/env bash
# Read the actual release binary so a cross-build cannot be labeled for the
# build host by accident. Other platforms can still make a native tar archive.
binary_arch() {
    local machine
    machine=$(LC_ALL=C readelf -h "$1" | awk -F: '/Machine:/ {print $2}')
    case "$machine" in
        *X86-64*) echo x86_64 ;;
        *AArch64*) echo aarch64 ;;
        *) uname -m ;;
    esac
}

binary_version() {
    local arch
    arch=$(binary_arch "$1")
    if [[ $arch == "$(uname -m)" ]]; then
        "$1" --version
    else
        "qemu-$arch" "$1" --version
    fi
}
