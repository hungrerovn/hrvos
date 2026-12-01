#!/bin/sh
set -e
cd "$(dirname "$0")"
gcc -static -nostdlib -ffreestanding -fno-pie -no-pie -fno-stack-protector -O1 \
    -mcmodel=large -Wl,-Ttext-segment=0x555500000000 -Wl,--build-id=none \
    -o hello.elf hello.c
musl-gcc -static -fno-pie -no-pie -nostartfiles -O1 -fno-stack-protector \
    -Wl,--no-relax -Wl,--build-id=none \
    -o printf.elf /usr/lib/x86_64-linux-musl/crt1.o /usr/lib/x86_64-linux-musl/crti.o \
    printf.c /usr/lib/x86_64-linux-musl/crtn.o
echo "built hello.elf printf.elf"
