# Universal macOS disk image

On Linux, set `UI_VERSION` to the three-part UI version and put LLVM 18
on PATH. Install CMake, GCC, G++, unzip and development headers for
zlib, bzip2 and liblzma. From `packaging/`, run

```sh
bash macos/package-cross.sh dist/hexu-ui-macos.dmg hexu-ui-macos-aarch64 hexu-ui-macos-x86_64
```

Use verified slices from the same UI release. The script combines the
architectures, signs the app ad hoc and compares the executable extracted
from the disk image with the signed executable.
