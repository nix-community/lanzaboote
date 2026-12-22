{
  lib,
  buildRustApp,
  stdenv,
  writeText,
  writers,
  python3Packages,
}:
let
  freePeSections =
    writers.writePython3Bin "free-pe-sections"
      {
        libraries = [ python3Packages.pefile ];
      }
      ''
        import sys

        import pefile

        HEADER_SIZE = 40

        path = sys.argv[1]
        minimum = int(sys.argv[2])

        pe = pefile.PE(path, fast_load=True)
        table_end = pe.sections[-1].get_file_offset() + HEADER_SIZE
        free = (pe.OPTIONAL_HEADER.SizeOfHeaders - table_end) // HEADER_SIZE

        print(f"{path} contains {free} section headers")
        if free < minimum:
            sys.exit(f"{path}: contains {free} free section headers, needs {minimum}")
      '';
in
buildRustApp {
  pname = "lanzaboote-stub";
  src = lib.sourceFilesBySuffices ../../rust/uefi [
    ".rs"
    ".toml"
    ".lock"
  ];
  args = {
    CARGO_BUILD_TARGET = "${stdenv.hostPlatform.qemuArch}-unknown-uefi";
    doCheck = false;

    # Workaround for https://github.com/ipetkov/crane/issues/262.
    dummyrs = writeText "dummy.rs" ''
      #![allow(unused)]

      #![cfg_attr(
        any(target_os = "none", target_os = "uefi"),
        no_std,
        no_main,
      )]

      #[cfg_attr(any(target_os = "none", target_os = "uefi"), panic_handler)]
      fn panic(_info: &::core::panic::PanicInfo<'_>) -> ! {
          loop {}
      }

      #[cfg_attr(any(target_os = "none", target_os = "uefi"), unsafe(export_name = "efi_main"))]
      fn main() {}
    '';

  };
  # Check that the binary we produce here has enough empty sections in which we
  # can put the required data (kernel, initrd, cmdline, etc.).
  packageArgs.postInstall = ''
    ${freePeSections}/bin/free-pe-sections $out/bin/lanzaboote_stub.efi 6
  '';
}
