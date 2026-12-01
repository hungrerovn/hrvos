#!/bin/sh
set -e
cd "$(dirname "$0")"
gcc -static -nostdlib -ffreestanding -fno-pie -no-pie -fno-stack-protector -O1 -mcmodel=large \
    -Wl,-Ttext-segment=0x555500000000 -Wl,--build-id=none \
    -o hello.elf hello.c
echo "built hello.elf"
