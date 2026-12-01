#!/bin/sh
set -e
cd "$(dirname "$0")"
gcc -static -nostdlib -ffreestanding -fno-pie -no-pie -fno-stack-protector -O1 \
    -mcmodel=large -Wl,-Ttext-segment=0x555500000000 -Wl,--build-id=none \
    -o hello.elf hello.c
M=/usr/lib/x86_64-linux-musl
for p in printf mem fork cat args execer readline lsdir bbls; do
    musl-gcc -static -fno-pie -no-pie -nostartfiles -O1 -fno-stack-protector \
        -Wl,--no-relax -Wl,--build-id=none \
        -o $p.elf $M/crt1.o $M/crti.o $p.c $M/crtn.o
done
cp args.elf initrd/args.elf
mkdir -p initrd/bin
cp ../busybox-1.36.1/busybox initrd/bin/busybox
tar --format=ustar -cf initrd.tar -C initrd hello.txt args.elf bin
echo "built hello.elf printf.elf mem.elf fork.elf cat.elf args.elf execer.elf readline.elf lsdir.elf bbls.elf initrd.tar"
